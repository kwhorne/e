//! Bidirectional AI agent workspace sync.
//!
//! The editor exposes a local Unix-domain socket that a CLI agent (Elyra,
//! Claude Code, Codex …) — or any tool — can talk to with line-delimited JSON.
//! It lets the agent both *read* what the developer is doing (current file,
//! cursor, selection, diagnostics) and *drive* the editor (open a file at a
//! line, focus a panel, post a notification).
//!
//! Protocol (one JSON object per line, one JSON response per line):
//! - `{"method":"context"}` → current file, cursor, selection, open files,
//!   diagnostics and workspace root.
//! - `{"method":"open","path":"…","line":45,"col":1}` → open + jump.
//! - `{"method":"edit","path":"…"}` then `{"method":"wait_closed","path":"…",
//!   "timeout_ms":240000}` → open a file for the person and answer once its
//!   tab is closed: what `e --wait` (`GIT_EDITOR` in e's terminal) does.
//! - `{"method":"diagnostics"}` → all problems.
//! - `{"method":"wait_diagnostics","path":"…","timeout_ms":5000}` → the file's
//!   problems once the language servers have re-read what you just wrote.
//! - `{"method":"laravel_map","include":["routes","models"],"filter":"order"}`
//!   → routes, models with live columns, Livewire components, Inertia pages.
//! - `{"method":"rules","check":true}` → the project's own rules from
//!   `.e/rules.toml`, and with `check` every place the project breaks them.
//! - `{"method":"verify_route","uri":"/orders"}` → status, time, queries and
//!   N+1, compared with the first measurement of that URL.
//! - `{"method":"request_test","uri":"/orders/{order}","http_method":"PUT"}`
//!   → a feature test made from the newest captured request to that path or
//!   route (or the Runtime panel's `id`): the test file's path and content
//!   with the test added, and notes. Writes nothing.
//! - Driving the UI as a person would, for testing it (see `agent_drive`; the
//!   ones marked † need `E_UI_AUTOMATION=1`):
//!   `{"method":"commands"}`, `{"method":"command","id":"session-review"}` †,
//!   `{"method":"code_actions"}` then `{"method":"apply_code_action","index":0}` †,
//!   `{"method":"dialog","action":"confirm|cancel"}` † (`session` too, on the
//!   card for an agent's `run` / `tinker`),
//!   `{"method":"cascade","action":"send","text":"…"}` † (and steer, next, stop,
//!   new_session, new_worktree, take_down, review_turn, undo_turn, answer…),
//!   `{"method":"wait_idle","timeout_ms":120000}` and `{"method":"ui_state"}`.
//! - `{"method":"key","keys":["cmd+p","down","enter"]}` or
//!   `{"method":"key","text":"orders"}` → presses keys in the editor's window
//!   as the keyboard would (macOS; see `synthetic_keys`) †.
//! - `{"method":"click","x":40,"y":120,"modifiers":"alt"}` → clicks at a point
//!   in the window, in points from the top left of its content (macOS) †.
//! - `{"method":"focus","target":"terminal|editor|agent"}`.
//! - `{"method":"notify","message":"…"}`.
//!
//! The socket path is handed to agents and the integrated terminal (and to
//! nothing else the editor spawns) as `$E_EDITOR_SOCK`, so an agent can e.g.
//! `printf '{"method":"context"}\n' | nc -U "$E_EDITOR_SOCK"`. The methods that
//! act for the person at the keyboard — `key`, `click`, `dialog`, `command`,
//! `apply_code_action` and `cascade` — are refused unless `e` was started with
//! `E_UI_AUTOMATION=1`. `propose_edit` only edits files inside the workspace.
//! The project's `.e/rules.toml` isn't handed out (`rules`, `laravel_map`)
//! until the project is trusted.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use floem::ext_event::create_signal_from_channel;
use floem::reactive::{create_effect, SignalGet, SignalUpdate, SignalWith};
use floem::views::editor::text::Document;
use serde_json::{json, Value};

use crate::state::AppState;

type Pending = Arc<Mutex<VecDeque<(Value, Sender<Value>)>>>;

/// Directory holding the per-process editor sockets.
///
/// Tightened to `0700`: it holds the sockets *and* `databases.json`, and the
/// socket names are unguessable only for as long as nobody else can list them.
fn socket_dir() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME")?;
    let dir = std::path::PathBuf::from(home).join(".config").join("e");
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(&dir) {
            if meta.permissions().mode() & 0o077 != 0 {
                let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
            }
        }
    }
    Some(dir)
}

/// 96 bits of randomness for the socket name, base32-encoded to 20 characters.
///
/// `/dev/urandom` is the whole point — a predictable name would make the
/// capability guessable. If it can't be read we say so and fall back to
/// something merely unique, because a working editor with a weak socket name is
/// still better than no agent sync at all.
///
/// Base32 rather than hex, and 96 bits rather than 128, because the *entire*
/// socket path has to fit in `sun_path` — 104 bytes on macOS, 108 on Linux.
/// Hex-encoded 128 bits costs 32 characters and left too little room for a long
/// `$HOME`; this costs 20 and is still far past guessing.
fn socket_nonce() -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut buf = [0u8; 12];
    if let Err(e) = std::fs::File::open("/dev/urandom").and_then(|mut f| {
        use std::io::Read;
        f.read_exact(&mut buf)
    }) {
        eprintln!("e: could not read /dev/urandom ({e}); agent socket name is not secret");
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        buf.copy_from_slice(&nanos.to_le_bytes()[..12]);
    }
    // 96 bits, five at a time.
    let bits = buf.iter().fold(0u128, |acc, &b| (acc << 8) | b as u128);
    (0..20)
        .map(|i| ALPHABET[((bits >> (5 * (19 - i))) & 0x1f) as usize] as char)
        .collect()
}

/// Path of the per-process editor socket.
///
/// The random component is the access control: knowing the path is what lets a
/// caller drive the editor, and the path is handed only to processes the editor
/// spawns, via `$E_EDITOR_SOCK`. Before this, the name was `agent-<pid>.sock` in
/// a world-listable directory, so any local process could find it by globbing
/// and had `run` (arbitrary shell) and `tinker` (arbitrary PHP) for the taking.
fn socket_path() -> Option<std::path::PathBuf> {
    let dir = socket_dir()?;
    let nonce = socket_nonce();
    let full = dir.join(format!("agent-{}-{nonce}.sock", std::process::id()));
    // `sun_path` is 104 bytes on macOS and 108 on Linux, and binding past it
    // fails outright. Under a long `$HOME` the pid is the part worth dropping:
    // nothing reads it back (the sweep tests for a listener, not a pid), it is
    // only there to make the file legible to a human.
    if full.as_os_str().len() < SUN_PATH_BUDGET {
        return Some(full);
    }
    let short = dir.join(format!("agent-{nonce}.sock"));
    if short.as_os_str().len() >= SUN_PATH_BUDGET {
        eprintln!(
            "e: {} is too long for a Unix socket path; agent sync is off",
            dir.display()
        );
        return None;
    }
    Some(short)
}

/// This editor's socket, once [`start`] has bound it.
static SOCKET: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// `E_EDITOR_SOCK=<path>` for a process that is meant to drive the editor: an
/// agent (Cascade's, or one launched in the agent panel) and the integrated
/// terminal, where CLI agents are run. Nothing else the editor spawns gets it.
pub fn socket_env() -> Vec<(String, String)> {
    SOCKET
        .get()
        .map(|p| {
            vec![(
                "E_EDITOR_SOCK".to_string(),
                p.to_string_lossy().into_owned(),
            )]
        })
        .unwrap_or_default()
}

/// Whether the socket may drive the UI as a person would — press keys, click,
/// confirm dialogs, run commands and code actions, work Cascade. Those can
/// approve what the person is being asked to approve, trust the project, or
/// run its tests and tasks without the card `run` asks on, so an agent must
/// not have them: they are on only when `e` is started with
/// `E_UI_AUTOMATION=1`, as the end-to-end tests (`tests/ui_flows.rs`) start it.
fn ui_automation() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("E_UI_AUTOMATION").is_ok_and(|v| v == "1" || v == "true"))
}

/// Is `method` one that acts for the person in the UI, and so is refused
/// unless [`ui_automation`] is on?
///
/// A command is anything on the palette — Trust Project, Run Test, a task —
/// and a code action can run the project's code too (a failed job's retry,
/// an evaluation). Every Cascade action drives the person's own session:
/// prompting it, answering its cards, undoing its turns, taking down its
/// worktrees.
fn drives_ui_as_person(method: &str) -> bool {
    matches!(
        method,
        "key" | "click" | "dialog" | "command" | "apply_code_action" | "cascade"
    )
}

/// Send `answer` once the keys or the click `ticket` is for have been handled,
/// and no sooner than `ms` from now, so what is asked next (a `ui_state`, a
/// `command`) finds what they did. Something that holds them up for good, such
/// as a window being resized, doesn't hold up the answer.
fn answer_when_handled(ticket: u64, ms: u64, reply: Sender<Value>, answer: Value) {
    fn check(ticket: u64, ms: u64, left: u32, reply: Sender<Value>, answer: Value) {
        floem::action::exec_after(Duration::from_millis(ms), move |_| {
            if left == 0 || crate::synthetic_keys::handled(ticket) {
                let _ = reply.send(answer);
            } else {
                check(ticket, 20, left - 1, reply, answer);
            }
        });
    }
    check(ticket, ms, 250, reply, answer);
}

/// Resolve the path a `propose_edit` names against the workspace, and refuse
/// one outside it.
///
/// A relative path is taken from the first root (where the agent works). The
/// check is made on the canonical form of the deepest part of the path that
/// exists, so neither `..` nor a symlink inside the project can point a write
/// at `~/.zshrc` or e's own config. The path handed back is the lexical one,
/// so it still matches an open buffer's path.
fn resolve_in_workspace(
    roots: &[std::path::PathBuf],
    path: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    use std::path::{Component, PathBuf};
    let first = roots.first().ok_or("no workspace is open")?;
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        first.join(path)
    };
    // Lexically normalised: `.` dropped, `..` applied.
    let mut lexical = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                lexical.pop();
            }
            other => lexical.push(other),
        }
    }
    let canonical = |p: &std::path::Path| -> PathBuf {
        // The deepest existing ancestor, canonicalised, plus the rest.
        let mut existing = p.to_path_buf();
        let mut rest = Vec::new();
        loop {
            if let Ok(c) = existing.canonicalize() {
                return rest.into_iter().rev().fold(c, |acc, part| acc.join(part));
            }
            match (
                existing.file_name().map(|f| f.to_os_string()),
                existing.parent(),
            ) {
                (Some(name), Some(parent)) => {
                    rest.push(name);
                    existing = parent.to_path_buf();
                }
                _ => return p.to_path_buf(),
            }
        }
    };
    let target = canonical(&lexical);
    let inside = roots
        .iter()
        .any(|r| target.starts_with(canonical(r)) && target != canonical(r));
    if inside {
        Ok(lexical)
    } else {
        Err(format!(
            "{} is outside the workspace; propose_edit only edits files in the project",
            lexical.display()
        ))
    }
}

/// Stay clear of the smaller of the two `sun_path` limits.
const SUN_PATH_BUDGET: usize = 100;

/// Sockets younger than this are left alone, so we can't delete one belonging to
/// an editor that is starting up right now.
#[cfg(unix)]
const SOCKET_GRACE: Duration = Duration::from_secs(30);

/// Delete `agent-*.sock` files left behind by editors that are no longer running.
///
/// Every process created one at startup and nothing ever removed anyone else's,
/// so `~/.config/e` accumulated one file per editor launch, indefinitely.
///
/// The liveness test is "does anything answer on this socket", not "is this pid
/// alive": pids are recycled, so a pid check can point at an unrelated process,
/// whereas a refused connection means nothing is serving the socket and the file
/// is litter. This also subsumes clearing our own stale socket before binding.
#[cfg(unix)]
fn sweep_stale_sockets(dir: &std::path::Path) {
    sweep_stale_sockets_with_grace(dir, SOCKET_GRACE)
}

/// [`sweep_stale_sockets`] with the grace window injected, so tests can drive
/// both sides of it without backdating a socket's mtime (which can't be opened
/// for writing anyway).
#[cfg(unix)]
fn sweep_stale_sockets_with_grace(dir: &std::path::Path, grace: Duration) {
    use std::os::unix::net::UnixStream;

    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut removed = 0usize;
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !name.starts_with("agent-") || !name.ends_with(".sock") {
            continue;
        }
        let path = entry.path();
        // A time just ahead of the clock (a file made a moment ago) counts as
        // fresh — except with no grace at all, when nothing is.
        let fresh = entry
            .metadata()
            .and_then(|m| m.modified())
            .map(|t| t.elapsed().map(|e| e < grace).unwrap_or(!grace.is_zero()))
            .unwrap_or(false);
        if fresh {
            continue;
        }
        if UnixStream::connect(&path).is_ok() {
            continue; // a live editor is serving this one
        }
        if std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    if removed > 0 {
        eprintln!("e: cleaned up {removed} stale agent socket(s)");
    }
}

/// Start the agent-sync server. Safe to call once at startup; a no-op on
/// platforms without Unix sockets.
#[cfg(unix)]
pub fn start(state: AppState) {
    use std::os::unix::net::UnixListener;

    let Some(path) = socket_path() else {
        return;
    };
    if let Some(dir) = socket_dir() {
        sweep_stale_sockets(&dir);
    }
    let _ = std::fs::remove_file(&path); // our own, if the sweep's grace window kept it
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("e: agent sync socket failed: {e}");
            return;
        }
    };
    // Owner-only. macOS honours socket permissions; several Linux filesystems
    // do too, and where they don't the 0700 directory is what carries it. Both
    // are belt and braces over the unguessable name.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)) {
            eprintln!("e: could not restrict agent socket permissions: {e}");
        }
    }
    // Hand the socket to the processes meant to drive the editor (see
    // [`socket_env`]). This path *is* the capability — anything holding it can
    // drive the editor, including `run` — so it is not put in the editor's own
    // environment, where every child (composer, npm, test runners, language
    // servers) would inherit it. (`set_var` with threads running is unsound
    // besides.)
    let _ = SOCKET.set(path.clone());

    let pending: Pending = Arc::new(Mutex::new(VecDeque::new()));
    let (wake_tx, wake_rx) = mpsc::channel::<u64>();
    let counter = Arc::new(AtomicU64::new(0));

    // Accept loop: one reader thread per connection.
    {
        let pending = pending.clone();
        let counter = counter.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let pending = pending.clone();
                let wake_tx = wake_tx.clone();
                let counter = counter.clone();
                std::thread::spawn(move || {
                    handle_conn(stream, pending, wake_tx, counter);
                });
            }
        });
    }

    // UI-thread bridge: drain pending requests and reply.
    let notif = create_signal_from_channel(wake_rx);
    create_effect(move |_| {
        if notif.get().is_none() {
            return;
        }
        loop {
            let item = pending.lock().ok().and_then(|mut q| q.pop_front());
            let Some((req, reply)) = item else { break };
            // In the app's scope, untracked: whatever a request creates (a
            // buffer it opens, a review overlay) must outlive this effect's
            // next run, and what it reads must not make the effect re-run.
            floem::reactive::with_scope(state.cx, || {
                floem::reactive::untrack(|| dispatch(state, &req, reply))
            });
        }
    });
}

#[cfg(not(unix))]
pub fn start(_state: AppState) {}

/// How long to wait for the answer to `method`: without end for what the user
/// has to allow first.
#[cfg(unix)]
fn patience(method: &str) -> Option<Duration> {
    let asks = matches!(method, "propose_edit" | "db_query" | "run" | "tinker");
    (!asks).then_some(Duration::from_secs(300))
}

#[cfg(unix)]
fn handle_conn(
    stream: std::os::unix::net::UnixStream,
    pending: Pending,
    wake_tx: Sender<u64>,
    counter: Arc<AtomicU64>,
) {
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let mut writer = stream;
    let reader = BufReader::new(read_half);
    for line in reader.lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let value: Value = serde_json::from_str(&line)
            .unwrap_or_else(|_| json!({"method": "", "error": "bad json"}));
        let method = value["method"].as_str().unwrap_or("").to_string();
        let (tx, rx) = mpsc::channel();
        if let Ok(mut q) = pending.lock() {
            q.push_back((value, tx));
        }
        let _ = wake_tx.send(counter.fetch_add(1, Ordering::Relaxed));
        // Generous timeout: some methods (running tests, LSP, DB schema) take a
        // while. Interactive queries reply near-instantly.
        // One that asks the user waits for as long as they take: told that
        // nothing came of it, an agent asks again, and both are still run.
        let resp = match patience(&method) {
            Some(limit) => rx.recv_timeout(limit).ok(),
            None => rx.recv().ok(),
        }
        .unwrap_or_else(|| json!({"ok": false, "error": "editor did not respond"}));
        if writeln!(writer, "{resp}").is_err() {
            break;
        }
    }
}

/// Every method `dispatch` answers, for an agent that asks for one it doesn't.
const METHODS: &[&str] = &[
    "context",
    "diagnostics",
    "wait_diagnostics",
    "review_summary",
    "open",
    "edit",
    "wait_closed",
    "mark",
    "propose_edit",
    "focus",
    "notify",
    "lsp_definition",
    "lsp_references",
    "lsp_hover",
    "lsp_symbols",
    "laravel_map",
    "rules",
    "verify_route",
    "request_test",
    "commands",
    "command",
    "code_actions",
    "apply_code_action",
    "dialog",
    "cascade",
    "wait_idle",
    "ui_state",
    "key",
    "click",
    "db_schema",
    "db_query",
    "db_snapshot",
    "tinker",
    "run",
];

/// Execute one request against the editor (runs on the UI thread).
fn dispatch(state: AppState, req: &Value, reply: Sender<Value>) {
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let line = || req.get("line").and_then(|l| l.as_u64()).unwrap_or(1).max(1) as u32 - 1;
    let col = || req.get("col").and_then(|c| c.as_u64()).unwrap_or(1).max(1) as u32 - 1;

    // Audit everything the agent does.
    state.agent_log_push(method, log_summary(req));

    if drives_ui_as_person(method) && !ui_automation() {
        let _ = reply.send(json!({
            "ok": false,
            "error": format!(
                "{method} acts for the person at the keyboard (it could approve what they are \
                 being asked to approve), so it is only available when e is started with \
                 E_UI_AUTOMATION=1 for testing"
            ),
        }));
        return;
    }

    let sync: Value = match method {
        "context" => context(state),
        "diagnostics" => json!({ "ok": true, "diagnostics": diagnostics(state) }),
        // Hand the editor a written summary of this session's changes; it becomes
        // the description when you ship the changeset from the review panel.
        "review_summary" => {
            let Some(text) = req.get("text").and_then(|t| t.as_str()) else {
                let _ = reply.send(json!({"ok": false, "error": "missing text"}));
                return;
            };
            state.review.summary.set(Some(text.to_string()));
            json!({"ok": true})
        }
        // The agent wrote a file and wants the servers' verdict on it: answered
        // once every running server has re-published, or at the timeout.
        "wait_diagnostics" => {
            let Some(path) = req.get("path").and_then(|p| p.as_str()) else {
                let _ = reply.send(json!({"ok": false, "error": "missing path"}));
                return;
            };
            let timeout = req
                .get("timeout_ms")
                .and_then(|t| t.as_u64())
                .unwrap_or(5000)
                .clamp(200, 30_000);
            state.agent_wait_diagnostics(
                std::path::PathBuf::from(path),
                Duration::from_millis(timeout),
                reply,
            );
            return;
        }
        "open" => {
            let Some(path) = req.get("path").and_then(|p| p.as_str()) else {
                let _ = reply.send(json!({"ok": false, "error": "missing path"}));
                return;
            };
            state.jump_to(&path_to_uri(path), line() as usize, col() as usize);
            state.set_agent_mark(std::path::PathBuf::from(path), line() as usize);
            json!({"ok": true})
        }
        // `e --wait`: a file for the person to edit, and word when it's done.
        "edit" => {
            let Some(path) = req.get("path").and_then(|p| p.as_str()) else {
                let _ = reply.send(json!({"ok": false, "error": "missing path"}));
                return;
            };
            state.socket_edit(path, line() as usize + 1)
        }
        "wait_closed" => {
            let Some(path) = req.get("path").and_then(|p| p.as_str()) else {
                let _ = reply.send(json!({"ok": false, "error": "missing path"}));
                return;
            };
            let timeout = req
                .get("timeout_ms")
                .and_then(|t| t.as_u64())
                .unwrap_or(240_000)
                .clamp(200, 240_000);
            state.socket_wait_closed(path, Duration::from_millis(timeout), reply);
            return;
        }
        // Ghost marker: show where the agent is looking.
        "mark" => {
            let Some(path) = req.get("path").and_then(|p| p.as_str()) else {
                let _ = reply.send(json!({"ok": false, "error": "missing path"}));
                return;
            };
            state.set_agent_mark(std::path::PathBuf::from(path), line() as usize);
            json!({"ok": true})
        }
        // Propose replacing a file's contents; the user reviews hunks and the
        // reply is answered on apply/cancel.
        "propose_edit" => {
            let Some(path) = req.get("path").and_then(|p| p.as_str()).map(String::from) else {
                let _ = reply.send(json!({"ok": false, "error": "missing path"}));
                return;
            };
            let Some(content) = req
                .get("content")
                .and_then(|c| c.as_str())
                .map(String::from)
            else {
                let _ = reply.send(json!({"ok": false, "error": "missing content"}));
                return;
            };
            let mut roots = vec![state.agent_root()];
            let project = state.root.get_untracked();
            if !roots.contains(&project) {
                roots.push(project);
            }
            match resolve_in_workspace(&roots, std::path::Path::new(&path)) {
                Ok(path) => state.agent_propose_edit(path, content, reply),
                Err(e) => {
                    let _ = reply.send(json!({"ok": false, "error": e}));
                }
            }
            return;
        }
        "focus" => {
            match req
                .get("target")
                .and_then(|t| t.as_str())
                .unwrap_or("editor")
            {
                "terminal" if !state.term.open.get_untracked() => state.toggle_terminal(),
                "agent" if !state.agent.open.get_untracked() => state.toggle_agent(),
                "editor" => {
                    if let Some(id) = state.focused_active_id() {
                        state.focus_buffer(id);
                    }
                }
                _ => {}
            }
            json!({"ok": true})
        }
        "notify" => {
            AppState::notify(req.get("message").and_then(|m| m.as_str()).unwrap_or(""));
            json!({"ok": true})
        }

        // ---- LSP co-op (async) --------------------------------------------
        "lsp_definition" | "lsp_references" | "lsp_hover" => {
            let Some(path) = req.get("path").and_then(|p| p.as_str()) else {
                let _ = reply.send(json!({"ok": false, "error": "missing path"}));
                return;
            };
            let (client, uri) = resolve_lsp(state, path);
            let Some(client) = client else {
                let _ = reply.send(json!({"ok": false, "error": "no language server for file"}));
                return;
            };
            state.set_agent_mark(std::path::PathBuf::from(path), line() as usize);
            let (m, l, c) = (method.to_string(), line(), col());
            std::thread::spawn(move || {
                let resp = match m.as_str() {
                    "lsp_definition" => match client.definition(&uri, l, c) {
                        Ok(Some((u, ln, ch))) => {
                            json!({"ok": true, "uri": u, "line": ln + 1, "col": ch + 1})
                        }
                        Ok(None) => json!({"ok": true, "result": null}),
                        Err(e) => json!({"ok": false, "error": e.to_string()}),
                    },
                    "lsp_references" => match client.references(&uri, l, c) {
                        Ok(refs) => json!({"ok": true, "references": refs.into_iter()
                            .map(|(u, ln, ch)| json!({"uri": u, "line": ln + 1, "col": ch + 1}))
                            .collect::<Vec<_>>()}),
                        Err(e) => json!({"ok": false, "error": e.to_string()}),
                    },
                    _ => match client.hover(&uri, l, c) {
                        Ok(h) => json!({"ok": true, "hover": h}),
                        Err(e) => json!({"ok": false, "error": e.to_string()}),
                    },
                };
                let _ = reply.send(resp);
            });
            return;
        }
        "lsp_symbols" => {
            let query = req
                .get("query")
                .and_then(|q| q.as_str())
                .unwrap_or("")
                .to_string();
            let Some(client) = state.lsp_for_active() else {
                let _ = reply.send(json!({"ok": false, "error": "no active language server"}));
                return;
            };
            std::thread::spawn(move || {
                let resp = match client.workspace_symbol(&query) {
                    Ok(syms) => json!({"ok": true, "symbols": syms.into_iter()
                        .map(|(name, uri, ln, ch)| json!({"name": name, "uri": uri, "line": ln + 1, "col": ch + 1}))
                        .collect::<Vec<_>>()}),
                    Err(e) => json!({"ok": false, "error": e.to_string()}),
                };
                let _ = reply.send(resp);
            });
            return;
        }

        // ---- Laravel project map (async, read-only) -----------------------
        "laravel_map" => {
            let root = state.root.get_untracked();
            if !e_laravel::laravel::is_laravel(&root) {
                let _ = reply.send(json!({"ok": false, "error": "not a Laravel project"}));
                return;
            }
            let include: Vec<String> = req
                .get("include")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|s| s.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            if let Some(bad) = include
                .iter()
                .find(|s| !e_laravel::project_map::SECTIONS.contains(&s.as_str()))
            {
                let _ = reply.send(json!({
                    "ok": false,
                    "error": format!("unknown section {bad}; sections are {}",
                        e_laravel::project_map::SECTIONS.join(", ")),
                }));
                return;
            }
            let request = e_laravel::project_map::Request {
                include,
                filter: req
                    .get("filter")
                    .and_then(|f| f.as_str())
                    .unwrap_or("")
                    .to_string(),
            };
            let data = state.project.laravel.get_untracked();
            let schema = state.db.schema_cache.get_untracked();
            let rules = state.project.rules.get_untracked();
            // The rules are instructions to an agent, written by whoever
            // wrote the project: not handed out until it is trusted.
            let trusted = state.trusted.get_untracked();
            std::thread::spawn(move || {
                let data = data.unwrap_or_else(|| Arc::new(e_laravel::laravel::load(&root)));
                let mut map = e_laravel::project_map::build(&root, &data, &schema, &request);
                // Whatever was asked for: an agent reading the map should
                // know the rules it works under.
                if trusted && !rules.is_empty() {
                    map["rules"] = crate::project_rules::rules_json(&rules);
                }
                map["ok"] = json!(true);
                map["root"] = json!(root.to_string_lossy());
                let _ = reply.send(map);
            });
            return;
        }

        // ---- The project's own rules (async when checking) ----------------
        "rules" => {
            // Instructions to an agent, written by whoever wrote the project.
            if !state.trusted.get_untracked() {
                let _ = reply.send(json!({
                    "ok": false,
                    "error": "this project isn't trusted yet, so e doesn't hand its rules to \
                              an agent (Trust Project to allow it)",
                }));
                return;
            }
            let root = state.root.get_untracked();
            let rules = state.project.rules.get_untracked();
            let check = req.get("check").and_then(|c| c.as_bool()).unwrap_or(false);
            std::thread::spawn(move || {
                let mut resp = json!({
                    "ok": true,
                    "file": e_review::rules::FILE,
                    "rules": crate::project_rules::rules_json(&rules),
                });
                if let Err(e) = e_review::rules::load(&root) {
                    resp["error"] = json!(format!("line {}: {}", e.line + 1, e.message));
                }
                if check {
                    resp["breaches"] = crate::project_rules::check_project(&root, &rules)
                        .into_iter()
                        .map(|(path, line, col, rule)| {
                            json!({
                                "path": path,
                                "line": line + 1,
                                "col": col + 1,
                                "rule": rules.rules[rule].id,
                                "says": rules.rules[rule].says,
                            })
                        })
                        .collect();
                }
                let _ = reply.send(resp);
            });
            return;
        }

        // ---- Measure a route, against its baseline (async) ----------------
        "verify_route" => {
            state.agent_verify_route(req, reply);
            return;
        }

        // ---- Driving the UI, for testing it (see agent_drive) --------------
        "commands" => json!({
            "ok": true,
            "commands": crate::cmd_palette::COMMANDS
                .iter()
                .map(|(id, title)| json!({"id": id, "title": title}))
                .collect::<Vec<_>>(),
        }),
        "command" => {
            let id = req.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if crate::commands::dispatch(state, id) {
                json!({"ok": true})
            } else {
                json!({"ok": false, "error": format!("unknown command {id:?}: `commands` lists them")})
            }
        }
        "code_actions" => {
            state.agent_code_actions(reply);
            return;
        }
        "apply_code_action" => {
            let list = state.problems.code_actions.get_untracked();
            let by_title = req
                .get("title")
                .and_then(|v| v.as_str())
                .and_then(|t| list.iter().position(|a| a.title.contains(t)));
            let index = req
                .get("index")
                .and_then(|v| v.as_u64())
                .map(|i| i as usize)
                .or(by_title);
            match index.filter(|i| *i < list.len()) {
                Some(i) => {
                    let title = list[i].title.clone();
                    state.apply_code_action(i);
                    json!({"ok": true, "applied": title})
                }
                None => {
                    json!({"ok": false, "error": "no such code action: call code_actions first"})
                }
            }
        }
        "dialog" => {
            let action = req.get("action").and_then(|v| v.as_str()).unwrap_or("");
            let confirm = action == "confirm";
            if state.agent.run_consents.with_untracked(|q| !q.is_empty()) {
                match action {
                    "confirm" => state.run_consent_once(),
                    "session" => state.run_consent_session(),
                    _ => state.run_consent_deny(),
                }
                json!({"ok": true})
            } else if state.agent.edit.with_untracked(Option::is_some) {
                if confirm {
                    state.agent_edit_apply();
                } else {
                    state.agent_edit_cancel();
                }
                json!({"ok": true})
            } else if state.rename.plan.with_untracked(Option::is_some) {
                if confirm {
                    state.confirm_rename();
                } else {
                    state.cancel_rename();
                }
                json!({"ok": true})
            } else if state.ui.confirm.with_untracked(Option::is_some) {
                if confirm {
                    state.confirm_accept();
                } else {
                    state.confirm_cancel();
                }
                json!({"ok": true})
            } else {
                json!({"ok": false, "error": "no dialog is showing"})
            }
        }
        "cascade" => state.agent_cascade(req),
        "wait_idle" => {
            let timeout = req
                .get("timeout_ms")
                .and_then(|v| v.as_u64())
                .unwrap_or(120_000);
            state.agent_wait_idle(timeout, reply);
            return;
        }
        "ui_state" => state.ui_state(),
        "click" => {
            let (Some(x), Some(y)) = (
                req.get("x").and_then(Value::as_f64),
                req.get("y").and_then(Value::as_f64),
            ) else {
                let _ = reply.send(json!({"ok": false, "error": "give `x` and `y`"}));
                return;
            };
            let modifiers = req.get("modifiers").and_then(Value::as_str).unwrap_or("");
            match crate::synthetic_keys::click(x, y, modifiers) {
                Ok(ticket) => answer_when_handled(ticket, 80, reply, json!({"ok": true})),
                Err(e) => {
                    let _ = reply.send(json!({"ok": false, "error": e}));
                }
            }
            return;
        }
        "key" => {
            let mut strokes = Vec::new();
            let chords: Vec<&str> = match req.get("keys") {
                Some(Value::String(k)) => vec![k.as_str()],
                Some(Value::Array(ks)) => ks.iter().filter_map(Value::as_str).collect(),
                _ => Vec::new(),
            };
            for chord in chords {
                match crate::synthetic_keys::parse_chord(chord) {
                    Ok(s) => strokes.push(s),
                    Err(e) => {
                        let _ = reply.send(json!({"ok": false, "error": e}));
                        return;
                    }
                }
            }
            if let Some(text) = req.get("text").and_then(Value::as_str) {
                strokes.extend(crate::synthetic_keys::text_strokes(text));
            }
            if strokes.is_empty() {
                let _ = reply.send(
                    json!({"ok": false, "error": "give `keys` (\"cmd+p\" or a list) or `text`"}),
                );
                return;
            }
            let n = strokes.len();
            match crate::synthetic_keys::press(&strokes) {
                Ok(ticket) => answer_when_handled(
                    ticket,
                    50 + 10 * n as u64,
                    reply,
                    json!({"ok": true, "pressed": n}),
                ),
                Err(e) => {
                    let _ = reply.send(json!({"ok": false, "error": e}));
                }
            }
            return;
        }

        // ---- A feature test from a captured request (async) --------------
        "request_test" => {
            state.agent_request_test(req, reply);
            return;
        }

        // ---- Database schema (async, read-only) ---------------------------
        "db_schema" => {
            let name = req.get("connection").and_then(|c| c.as_str());
            let conn = match state.db_for_agent(name) {
                Ok(e) => e.conn.get_untracked(),
                Err(error) => {
                    let _ = reply.send(json!({"ok": false, "error": error}));
                    return;
                }
            };
            let Some(conn) = conn else {
                let _ = reply.send(json!({"ok": false, "error": "no connected database"}));
                return;
            };
            std::thread::spawn(move || {
                let _ = reply.send(db_schema(&conn));
            });
            return;
        }

        // ---- Database snapshot (async, local databases only) -------------
        // Taking one changes nothing, so it isn't asked about; restoring is
        // the user's, from the Database panel.
        "db_snapshot" => {
            let name = req.get("connection").and_then(|c| c.as_str());
            let entry = match state.db_for_agent(name) {
                Ok(e) => e,
                Err(error) => {
                    let _ = reply.send(json!({"ok": false, "error": error}));
                    return;
                }
            };
            if !entry.config.environment().is_local() {
                let _ = reply.send(json!({
                    "ok": false,
                    "error": "snapshots are taken of local databases only"
                }));
                return;
            }
            let Some(root) = crate::config::snapshot_dir() else {
                let _ = reply.send(json!({"ok": false, "error": "no snapshot folder"}));
                return;
            };
            let cfg = entry.config.clone();
            std::thread::spawn(move || {
                let _ = reply.send(match e_db::take_snapshot(&cfg, &root) {
                    Ok(path) => json!({
                        "ok": true,
                        "connection": cfg.display_name(),
                        "path": path.to_string_lossy(),
                        "bytes": std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
                    }),
                    Err(e) => json!({"ok": false, "error": e}),
                });
            });
            return;
        }

        // ---- Database query (async, user-consented) -----------------------
        "db_query" => {
            let Some(sql) = req.get("sql").and_then(|s| s.as_str()).map(String::from) else {
                let _ = reply.send(json!({"ok": false, "error": "missing sql"}));
                return;
            };
            let name = req.get("connection").and_then(|c| c.as_str());
            let entry = match state.db_for_agent(name) {
                Ok(e) => e,
                Err(error) => {
                    let _ = reply.send(json!({"ok": false, "error": error}));
                    return;
                }
            };
            let Some(conn) = entry.conn.get_untracked() else {
                let _ = reply.send(json!({"ok": false, "error": "no connected database"}));
                return;
            };
            // Ask the user before touching their database, saying which
            // environment it is.
            let asked = crate::state::DbConsent {
                sql,
                db_name: entry.config.display_name(),
                env: entry.config.environment(),
                conn,
                reply,
            };
            // After the one being looked at, never in its place.
            if state.db.consent.with_untracked(Option::is_some) {
                state.db.consents_waiting.update(|q| q.push_back(asked));
            } else {
                state.db.consent.set(Some(asked));
            }
            return;
        }

        // ---- Laravel Tinker / a shell command (async, user-consented) -----
        "tinker" => {
            let Some(code) = req.get("code").and_then(|c| c.as_str()).map(String::from) else {
                let _ = reply.send(json!({"ok": false, "error": "missing code"}));
                return;
            };
            state.agent_run(crate::run_consent::AgentRun::Tinker { code }, reply);
            return;
        }
        "run" => {
            let Some(command) = req
                .get("command")
                .and_then(|c| c.as_str())
                .map(String::from)
            else {
                let _ = reply.send(json!({"ok": false, "error": "missing command"}));
                return;
            };
            let cwd = req
                .get("cwd")
                .and_then(|c| c.as_str())
                .map(String::from)
                .unwrap_or_else(|| state.root.get_untracked().to_string_lossy().into_owned());
            state.agent_run(crate::run_consent::AgentRun::Shell { command, cwd }, reply);
            return;
        }

        other => json!({
            "ok": false,
            "error": format!("unknown method: {other}"),
            "methods": METHODS,
        }),
    };
    let _ = reply.send(sync);
}

/// A short human summary of a request for the audit timeline.
fn log_summary(req: &Value) -> String {
    let s = |k: &str| req.get(k).and_then(|v| v.as_str()).unwrap_or("");
    let path = s("path");
    let short = path.rsplit('/').next().unwrap_or(path);
    match req.get("method").and_then(|m| m.as_str()).unwrap_or("") {
        "edit" | "wait_closed" => short.to_string(),
        "open" | "mark" | "lsp_definition" | "lsp_references" | "lsp_hover"
        | "wait_diagnostics" => {
            let line = req.get("line").and_then(|l| l.as_u64()).unwrap_or(0);
            format!("{short}:{line}")
        }
        "propose_edit" => short.to_string(),
        "run" => s("command").chars().take(60).collect(),
        "tinker" => s("code").chars().take(60).collect(),
        "db_query" => s("sql").chars().take(60).collect(),
        "lsp_symbols" => s("query").to_string(),
        "laravel_map" => s("filter").to_string(),
        "command" => s("id").to_string(),
        "cascade" => format!(
            "{} {}",
            s("action"),
            s("text").chars().take(50).collect::<String>()
        )
        .trim()
        .to_string(),
        "request_test" => match s("id") {
            "" => format!("{} {}", s("http_method"), s("uri"))
                .trim()
                .to_string(),
            id => id.to_string(),
        },
        "verify_route" => match s("route") {
            "" => s("uri").to_string(),
            route => route.to_string(),
        },
        _ => String::new(),
    }
}

/// Resolve the language server + document URI for a path.
fn resolve_lsp(state: AppState, path: &str) -> (Option<std::sync::Arc<e_lsp::LspClient>>, String) {
    let pb = std::path::PathBuf::from(path);
    let open = state.editor.buffers.with_untracked(|bs| {
        bs.iter()
            .find(|b| b.file.path.as_deref() == Some(pb.as_path()))
            .map(|b| (b.file.language, b.uri.clone()))
    });
    let (lang, uri) = match open {
        Some((l, Some(u))) => (l, u),
        Some((l, None)) => (l, path_to_uri(path)),
        None => (
            e_core::buffer::FileInfo::for_path(pb).language,
            path_to_uri(path),
        ),
    };
    (state.lsp_for_language(lang), uri)
}

fn db_schema(conn: &e_db::Conn) -> Value {
    let tables = match e_db::tables(conn) {
        Ok(t) => t,
        Err(e) => return json!({"ok": false, "error": e}),
    };
    let mut out = Vec::new();
    for t in tables.iter().take(300) {
        let cols = e_db::columns(conn, t).unwrap_or_default();
        out.push(json!({
            "table": t,
            "columns": cols.iter().map(|c| json!({
                "name": c.name, "type": c.data_type, "nullable": c.nullable, "key": c.key
            })).collect::<Vec<_>>(),
        }));
    }
    json!({"ok": true, "tables": out})
}

pub(crate) fn run_command(command: &str, cwd: &str) -> Value {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    match crate::shell_env::own_session(&mut std::process::Command::new(shell))
        .arg("-ilc")
        .arg(command)
        .current_dir(cwd)
        .output()
    {
        Ok(o) => json!({
            "ok": true,
            "code": o.status.code(),
            "stdout": String::from_utf8_lossy(&o.stdout),
            "stderr": String::from_utf8_lossy(&o.stderr),
        }),
        Err(e) => json!({"ok": false, "error": e.to_string()}),
    }
}
fn context(state: AppState) -> Value {
    let root = state.root.get_untracked().to_string_lossy().into_owned();
    let open_files: Vec<String> = state.editor.buffers.with_untracked(|bs| {
        bs.iter()
            .filter_map(|b| {
                b.file
                    .path
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
            })
            .collect()
    });

    let mut file = Value::Null;
    let mut line = Value::Null;
    let mut col = Value::Null;
    let mut selection = Value::Null;
    let mut language = Value::Null;
    let mut dirty = Value::Null;
    let mut doc_len = Value::Null;

    if let Some(buf) = state.active_buffer() {
        doc_len = json!(buf.doc.text().len());
        if let Some(p) = buf.file.path.as_ref() {
            file = json!(p.to_string_lossy());
        }
        language = json!(format!("{:?}", buf.file.language));
        dirty = json!(buf.dirty.get_untracked());
        if let Some(editor) = buf.editor.get_untracked() {
            let cursor = editor.cursor.get_untracked();
            let offset = cursor.offset();
            let (l, c) = editor.offset_to_line_col(offset);
            line = json!(l + 1);
            col = json!(c + 1);
            let text = buf.doc.text().to_string();
            if let floem::views::editor::core::cursor::CursorMode::Insert(sel) = &cursor.mode {
                if let Some(region) = sel.regions().iter().find(|r| r.min() != r.max()) {
                    let s = region.min().min(text.len());
                    let e = region.max().min(text.len());
                    selection = json!(&text[s..e]);
                }
            }
        }
    }

    json!({
        "ok": true,
        "root": root,
        "file": file,
        "line": line,
        "col": col,
        "selection": selection,
        "language": language,
        "dirty": dirty,
        "doc_len": doc_len,
        "open_files": open_files,
        "diagnostics": diagnostics(state),
    })
}

fn diagnostics(state: AppState) -> Vec<Value> {
    // The language servers' files, and the open files `e` found something in.
    let mut uris: Vec<String> = state
        .problems
        .by_file
        .with_untracked(|map| map.keys().cloned().collect());
    state.editor.buffers.with_untracked(|bs| {
        for b in bs {
            if let Some(uri) = &b.uri {
                if !uris.contains(uri) {
                    uris.push(uri.clone());
                }
            }
        }
    });
    uris.iter()
        .flat_map(|uri| state.diagnostics_json_for(uri))
        .collect()
}

/// The canonical `file://` URI for a path the agent named — the same spelling
/// the buffers are keyed by, so `Økonomi/` and `%C3%98konomi/` meet.
fn path_to_uri(path: &str) -> String {
    if path.starts_with("file://") {
        e_lsp::normalize_uri(path)
    } else {
        e_lsp::path_to_uri(std::path::Path::new(path))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::sync::atomic::AtomicU32;

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn scratch_dir() -> std::path::PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        // Not `temp_dir()`: on macOS that is a ~48-character path, and the
        // whole socket path has to fit in `sun_path`.
        let dir = std::path::PathBuf::from("/tmp").join(format!("e-sk-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A socket file with nothing serving it — what a dead editor leaves behind.
    fn orphan(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
        let path = dir.join(name);
        let listener = UnixListener::bind(&path).unwrap();
        drop(listener); // the listener goes, the file stays
        path
    }

    /// `HOME` is process-global; serialise the tests that repoint it.
    static HOME_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct HomeGuard {
        previous: Option<std::ffi::OsString>,
        dir: std::path::PathBuf,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl Drop for HomeGuard {
        fn drop(&mut self) {
            match &self.previous {
                Some(v) => std::env::set_var("HOME", v),
                None => std::env::remove_var("HOME"),
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn fake_home(name: &str) -> HomeGuard {
        let lock = HOME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::path::PathBuf::from("/tmp").join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let previous = std::env::var_os("HOME");
        std::env::set_var("HOME", &dir);
        HomeGuard {
            previous,
            dir,
            _lock: lock,
        }
    }

    #[test]
    fn the_config_dir_is_made_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let home = fake_home(&format!("e-home-{}", std::process::id()));
        let inner = home.dir.join(".config").join("e");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::set_permissions(&inner, std::fs::Permissions::from_mode(0o755)).unwrap();

        let dir = socket_dir().unwrap();
        assert_eq!(dir, inner);
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o700,
            "the socket names are only secret if nobody can list them"
        );
    }

    #[test]
    fn the_socket_path_stays_within_sun_path() {
        let home = fake_home(&format!("e-home-len-{}", std::process::id()));
        let path = socket_path().unwrap();
        assert!(path.as_os_str().len() < SUN_PATH_BUDGET);
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(
            name.starts_with("agent-") && name.ends_with(".sock"),
            "{name}"
        );
        // Must still bind for real — the length arithmetic is the whole point.
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        assert!(std::os::unix::net::UnixStream::connect(&path).is_ok());
        drop(listener);
        let _ = std::fs::remove_file(&path);
        let _ = home;
    }

    #[test]
    fn a_long_home_drops_the_pid_rather_than_the_randomness() {
        // Pick a $HOME length where "agent-<pid>-<nonce>.sock" overflows the
        // budget but "agent-<nonce>.sock" still fits, computed rather than
        // guessed so it holds whatever this process's pid happens to be.
        let tail = "/.config/e/".len() + "agent-".len() + 20 + ".sock".len();
        let with_pid = tail + 1 + std::process::id().to_string().len();
        let home_len = SUN_PATH_BUDGET - with_pid + 1;
        let name_len = home_len - "/tmp/".len();
        let name = format!("e-home-{}", "d".repeat(name_len - "e-home-".len()));

        let home = fake_home(&name);
        assert_eq!(home.dir.as_os_str().len(), home_len);

        let path = socket_path().unwrap();
        let file = path.file_name().unwrap().to_str().unwrap();
        assert!(
            path.as_os_str().len() < SUN_PATH_BUDGET,
            "{}",
            path.display()
        );
        assert!(
            !file.contains(&std::process::id().to_string()),
            "the pid is the disposable part, the randomness is not: {file}"
        );
        assert_eq!(file.len(), "agent-".len() + 20 + ".sock".len());
        // And it has to actually bind.
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        drop(listener);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn an_impossibly_long_home_turns_agent_sync_off_rather_than_binding_badly() {
        let name = format!("e-home-x-{}", "d".repeat(90));
        let _home = fake_home(&name);
        assert!(socket_path().is_none());
    }

    #[test]
    fn the_socket_name_carries_unguessable_randomness() {
        let a = socket_nonce();
        let b = socket_nonce();
        assert_eq!(a.len(), 20, "96 bits, base32-encoded");
        assert!(
            a.chars()
                .all(|c| c.is_ascii_lowercase() || ('2'..='7').contains(&c)),
            "unexpected character in {a}"
        );
        assert_ne!(a, b, "a fixed name would make the capability guessable");
    }

    #[test]
    fn the_sweep_still_matches_the_randomised_name() {
        // The name gained a nonce for access control; the cleanup that keys off
        // `agent-*.sock` has to keep recognising it.
        let dir = scratch_dir();
        let name = format!("agent-{}-{}.sock", 4242, socket_nonce());
        let dead = orphan(&dir, &name);
        assert!(dead.exists());
        sweep_stale_sockets_with_grace(&dir, Duration::ZERO);
        assert!(
            !dead.exists(),
            "randomised socket names must still be swept"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn removes_orphans_and_keeps_sockets_that_answer() {
        let dir = scratch_dir();

        // A live editor: a listener still bound and accepting.
        let live = dir.join("agent-11111.sock");
        let _listener = UnixListener::bind(&live).unwrap();

        let dead = orphan(&dir, "agent-22222.sock");
        let also_dead = orphan(&dir, "agent-33333.sock");

        // Unrelated files in ~/.config/e must not be collateral.
        let config = dir.join("config.json");
        std::fs::write(&config, "{}").unwrap();
        let db = dir.join("databases.json");
        std::fs::write(&db, "{}").unwrap();

        sweep_stale_sockets_with_grace(&dir, Duration::ZERO);

        assert!(live.exists(), "a socket with a live listener must survive");
        assert!(!dead.exists(), "an unserved socket is litter and must go");
        assert!(!also_dead.exists());
        assert!(config.exists(), "non-socket files must not be touched");
        assert!(db.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_grace_window_protects_a_starting_editor() {
        // Guards the (tiny) race against another editor between its bind() and
        // its listen(), where a connect would be refused even though the
        // process is very much alive.
        let dir = scratch_dir();
        let fresh = orphan(&dir, "agent-44444.sock");
        sweep_stale_sockets_with_grace(&dir, Duration::from_secs(3600));
        assert!(
            fresh.exists(),
            "a socket younger than the grace window must be left alone"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_directory_is_not_an_error() {
        sweep_stale_sockets_with_grace(
            &std::env::temp_dir().join("e-sock-sweep-does-not-exist"),
            Duration::ZERO,
        );
    }

    #[test]
    fn propose_edit_stays_inside_the_workspace() {
        use std::path::Path;
        let base = std::env::temp_dir().join(format!("e-ws-{}", std::process::id()));
        let root = base.join("shop");
        std::fs::create_dir_all(root.join("app")).unwrap();
        std::fs::write(root.join("app/User.php"), "<?php").unwrap();
        let roots = vec![root.clone()];

        // Relative paths are taken from the project; new files are fine.
        assert_eq!(
            resolve_in_workspace(&roots, Path::new("app/User.php")).unwrap(),
            root.join("app/User.php")
        );
        assert!(resolve_in_workspace(&roots, &root.join("app/New/Thing.php")).is_ok());
        assert_eq!(
            resolve_in_workspace(&roots, Path::new("./app/../app/User.php")).unwrap(),
            root.join("app/User.php")
        );

        // Out of it, by `..`, by absolute path, or through a symlink.
        assert!(resolve_in_workspace(&roots, Path::new("../outside.txt")).is_err());
        assert!(resolve_in_workspace(&roots, Path::new("/etc/hosts")).is_err());
        assert!(resolve_in_workspace(&roots, &base.join("shop-other/x.php")).is_err());
        assert!(resolve_in_workspace(&roots, &root).is_err());
        std::os::unix::fs::symlink(&base, root.join("escape")).unwrap();
        assert!(resolve_in_workspace(&roots, Path::new("escape/secret")).is_err());

        // A second root (the project, when the agent is in a worktree) counts.
        let other = base.join("worktree");
        std::fs::create_dir_all(&other).unwrap();
        assert!(resolve_in_workspace(&[other, root.clone()], &root.join("app/User.php")).is_ok());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn only_acting_for_the_person_needs_automation() {
        // `command` reaches Trust Project and Run Test.
        for m in [
            "key",
            "click",
            "dialog",
            "command",
            "apply_code_action",
            "cascade",
        ] {
            assert!(drives_ui_as_person(m), "{m}");
        }
        // Reading, and what asks the person first (`run`, `tinker`).
        for m in [
            "context",
            "ui_state",
            "commands",
            "code_actions",
            "propose_edit",
            "run",
            "tinker",
        ] {
            assert!(!drives_ui_as_person(m), "{m}");
        }
    }
}
