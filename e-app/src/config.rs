//! Global (cross-workspace) editor configuration in `~/.config/e/config.json`.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// User settings, loaded once at startup.
#[derive(Clone)]
pub struct Settings {
    pub dark: bool,
    /// The colour theme's id (`dark`, `light`, `tokyo-night`, `darcula`,
    /// `material`, `nord`, `palenight`). Older configs only have `dark`.
    pub theme: String,
    pub font_size: usize,
    /// The code font's family name; empty means the system monospace. Absent
    /// from the file means the bundled default (JetBrains Mono).
    pub font_family: String,
    pub tab_width: usize,
    pub format_on_save: bool,
    pub trim_on_save: bool,
    pub autosave: bool,
    pub indent_guides: bool,
    pub auto_close: bool,
    pub inlay_hints: bool,
    /// Runtime lenses: the running app's latest request at the end of the
    /// controller method that served it.
    pub runtime_lenses: bool,
    /// Run the tests a saved PHP file touches, in the background.
    pub test_on_save: bool,
    /// Ask before an agent's `run` / `tinker` over the editor socket.
    pub ask_before_agent_commands: bool,
    pub sticky_scroll: bool,
    /// Inline AI completion ("ghost text") via a local Ollama code model.
    pub ai_completion: bool,
    /// Elyra Cascade (off by default): render Elyra as a chat panel driving
    /// `elyra --mode rpc` instead of the terminal. Other agents always use the
    /// terminal. Read from `cascade`, falling back to the older `native_agent`.
    pub cascade: bool,
    /// The model Cascade starts Elyra on, as `provider/model-id`; empty for
    /// Elyra's own default.
    pub cascade_model: String,
    /// The thinking level Cascade starts Elyra on (`off` … `xhigh`); empty for
    /// Elyra's default.
    pub cascade_thinking: String,
    /// `code` (tools on) or `ask` (answer and plan only).
    pub cascade_mode: String,
    /// Make `e --wait` the editor of what runs in e's terminal
    /// (`GIT_EDITOR`, `EDITOR`, `VISUAL`).
    pub terminal_editor: bool,
    /// The model (and thinking level) last chosen for each ACP agent, as
    /// `agent/option` → value, set again when its next session opens.
    pub cascade_acp_choices: std::collections::BTreeMap<String, String>,
    /// The agent Cascade runs: `elyra`, or an ACP agent's id (`claude`,
    /// `codex`, … — see `agent_acp::PROVIDERS`).
    pub cascade_agent: String,
    /// File-level editor integration for the agent/terminal: click file paths in
    /// output to open them, and “Send selection to agent”. On by default.
    pub editor_integration: bool,
    /// Laravel-aware completion, hover and navigation (auto-enabled in Laravel
    /// projects; set to false to turn off).
    pub laravel: bool,
    /// Run the official Laravel language server (`composer global require
    /// laravel/lsp`) alongside intelephense in Laravel projects. When it's
    /// running it owns route/view/config/env contexts; turn it off to use `e`'s
    /// built-in Laravel intelligence instead.
    pub laravel_lsp: bool,
    /// Enable Xdebug step-debugging via Grove (`grove debug on`) when toggled.
    pub xdebug: bool,
    /// Base URL for request-replay (empty = derive https://<folder>.test, Grove).
    pub app_url: String,
    /// Explorer/Git sidebar on the right instead of the left.
    pub sidebar_right: bool,
    /// Agent panel on the left instead of the right.
    pub agent_left: bool,
    /// Database panel on the left instead of the right (default right).
    pub database_left: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dark: true,
            theme: "dark".to_string(),
            font_size: 14,
            font_family: crate::fonts::DEFAULT_FONT.to_string(),
            tab_width: 4,
            format_on_save: true,
            trim_on_save: true,
            autosave: true,
            indent_guides: true,
            auto_close: true,
            inlay_hints: true,
            runtime_lenses: true,
            test_on_save: false,
            ask_before_agent_commands: true,
            sticky_scroll: true,
            ai_completion: false,
            cascade: false,
            cascade_model: String::new(),
            cascade_thinking: String::new(),
            cascade_mode: "code".to_string(),
            terminal_editor: true,
            cascade_acp_choices: Default::default(),
            cascade_agent: "elyra".to_string(),
            editor_integration: true,
            laravel: true,
            laravel_lsp: true,
            xdebug: false,
            app_url: String::new(),
            sidebar_right: false,
            agent_left: false,
            database_left: false,
        }
    }
}

fn config_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join(".config")
            .join("e")
            .join("config.json"),
    )
}

/// The settings, or none at all when the file can't be read: for looking
/// something up. Never write what this returns back; see [`update`].
pub(crate) fn read() -> Value {
    config_path()
        .and_then(|p| read_file(&p).ok())
        .unwrap_or_else(|| json!({}))
}

/// The JSON object in the settings file at `path`, an empty one when there is
/// no file yet, and what is wrong when there is one that can't be read as such.
fn read_file(path: &Path) -> Result<Value, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.to_string()),
    };
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    match serde_json::from_str(&text) {
        Ok(v @ Value::Object(_)) => Ok(v),
        Ok(_) => Err("it should be one { … } object".to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// Change the settings file at `path`, keeping everything else in it. People
/// edit it by hand, so a slip there must cost them nothing: a file that can't
/// be read is left as it is, and the change isn't saved.
fn update_file(path: &Path, change: impl FnOnce(&mut Value)) -> Result<(), String> {
    let mut v = read_file(path)?;
    change(&mut v);
    let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    e_core::buffer::write(path, &text).map_err(|e| format!("{e:#}"))
}

/// [`update_file`] on `config.json`, telling the user when it didn't work.
fn update(change: impl FnOnce(&mut Value)) {
    let Some(path) = config_path() else {
        return;
    };
    if let Err(problem) = update_file(&path, change) {
        report(&problem);
    }
}

/// Say what is wrong with `config.json`. Opening a project saves several
/// things in a row, so the same problem is told once in a while, not each time.
fn report(problem: &str) {
    use std::time::{Duration, Instant};
    static LAST: std::sync::Mutex<Option<(String, Instant)>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((told, at)) = &*last {
        if told == problem && at.elapsed() < Duration::from_secs(10) {
            return;
        }
    }
    *last = Some((problem.to_string(), Instant::now()));
    crate::state::AppState::notify(&format!(
        "Settings can't be read or saved: config.json: {problem}. \
         Your file is left as it is; fix it and restart e."
    ));
}

pub fn load_settings() -> Settings {
    if let Some(Err(problem)) = config_path().map(|p| read_file(&p)) {
        report(&problem);
    }
    let v = read();
    let d = Settings::default();
    let bool_of = |k: &str, def: bool| v.get(k).and_then(|x| x.as_bool()).unwrap_or(def);
    let str_of = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let usize_of = |k: &str, def: usize| {
        v.get(k)
            .and_then(|x| x.as_u64())
            .map(|n| n as usize)
            .unwrap_or(def)
    };
    Settings {
        dark: bool_of("dark", d.dark),
        theme: match v.get("theme").and_then(|x| x.as_str()) {
            Some(t) if !t.trim().is_empty() => t.trim().to_string(),
            _ => {
                if bool_of("dark", d.dark) {
                    "dark".to_string()
                } else {
                    "light".to_string()
                }
            }
        },
        font_size: usize_of("font_size", d.font_size).clamp(8, 40),
        font_family: v
            .get("font_family")
            .and_then(|x| x.as_str())
            .map(|s| s.trim().to_string())
            .unwrap_or(d.font_family),
        tab_width: usize_of("tab_width", d.tab_width).clamp(1, 16),
        format_on_save: bool_of("format_on_save", d.format_on_save),
        trim_on_save: bool_of("trim_on_save", d.trim_on_save),
        autosave: bool_of("autosave", d.autosave),
        indent_guides: bool_of("indent_guides", d.indent_guides),
        auto_close: bool_of("auto_close", d.auto_close),
        inlay_hints: bool_of("inlay_hints", d.inlay_hints),
        runtime_lenses: bool_of("runtime_lenses", d.runtime_lenses),
        test_on_save: bool_of("test_on_save", d.test_on_save),
        ask_before_agent_commands: bool_of(
            "ask_before_agent_commands",
            d.ask_before_agent_commands,
        ),
        sticky_scroll: bool_of("sticky_scroll", d.sticky_scroll),
        terminal_editor: bool_of("terminal_editor", d.terminal_editor),
        ai_completion: bool_of("ai_completion", d.ai_completion),
        cascade: v
            .get("cascade")
            .and_then(|x| x.as_bool())
            .unwrap_or_else(|| bool_of("native_agent", d.cascade)),
        cascade_model: str_of("cascade_model"),
        cascade_thinking: str_of("cascade_thinking"),
        cascade_acp_choices: v
            .get("cascade_acp_choices")
            .and_then(|x| x.as_object())
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                    .collect()
            })
            .unwrap_or_default(),
        cascade_mode: {
            let m = str_of("cascade_mode");
            if m == "ask" {
                m
            } else {
                "code".to_string()
            }
        },
        cascade_agent: {
            let a = str_of("cascade_agent");
            if a.is_empty() {
                d.cascade_agent.clone()
            } else {
                a
            }
        },
        editor_integration: bool_of("editor_integration", d.editor_integration),
        laravel: bool_of("laravel", d.laravel),
        laravel_lsp: bool_of("laravel_lsp", d.laravel_lsp),
        xdebug: bool_of("xdebug", d.xdebug),
        app_url: v
            .get("app_url")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        sidebar_right: v.get("sidebar_side").and_then(|x| x.as_str()) == Some("right"),
        agent_left: v.get("agent_side").and_then(|x| x.as_str()) == Some("left"),
        database_left: v.get("database_side").and_then(|x| x.as_str()) == Some("left"),
    }
}

/// One configurable coding agent that can run in the right-hand panel.
#[derive(Clone, Debug)]
pub struct AgentConfig {
    /// Stable identifier used as the default-agent key.
    pub id: String,
    /// Display name shown in the panel header / settings.
    pub name: String,
    /// Command line, run through the login shell (`$SHELL -lc "<command>"`).
    pub command: String,
    /// Working directory. Empty → the current workspace root.
    pub cwd: String,
}

/// Built-in agents, used when `config.json` has no `agents` section.
pub fn default_agents() -> Vec<AgentConfig> {
    vec![
        AgentConfig {
            id: "elyra".into(),
            name: "Elyra".into(),
            command: "elyra".into(),
            cwd: String::new(),
        },
        AgentConfig {
            id: "claude".into(),
            name: "Claude Code".into(),
            command: "claude".into(),
            cwd: String::new(),
        },
        AgentConfig {
            id: "codex".into(),
            name: "Codex".into(),
            command: "codex".into(),
            cwd: String::new(),
        },
    ]
}

/// The configured agents (built-ins overridable via `agents.list`).
pub fn load_agents() -> Vec<AgentConfig> {
    let v = read();
    let Some(list) = v
        .get("agents")
        .and_then(|a| a.get("list"))
        .and_then(|l| l.as_array())
    else {
        return default_agents();
    };
    let agents: Vec<AgentConfig> = list
        .iter()
        .filter_map(|item| {
            let id = item.get("id")?.as_str()?.to_string();
            let command = item.get("command")?.as_str()?.to_string();
            let name = item
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or(&id)
                .to_string();
            let cwd = item
                .get("cwd")
                .and_then(|c| c.as_str())
                .unwrap_or("")
                .to_string();
            Some(AgentConfig {
                id,
                name,
                command,
                cwd,
            })
        })
        .collect();
    if agents.is_empty() {
        default_agents()
    } else {
        agents
    }
}

/// The id of the default agent (defaults to `elyra`).
pub fn load_default_agent() -> String {
    read()
        .get("agents")
        .and_then(|a| a.get("default"))
        .and_then(|d| d.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "elyra".to_string())
}

/// Persist the chosen default agent into `config.json`.
pub fn save_default_agent(id: &str) {
    update(|value| {
        if !value.get("agents").map(|a| a.is_object()).unwrap_or(false) {
            value["agents"] = json!({});
        }
        value["agents"]["default"] = json!(id);
        // Seed the list with the built-ins on first write so users can edit it.
        if value["agents"].get("list").is_none() {
            let list: Vec<Value> = default_agents()
                .into_iter()
                .map(|a| json!({ "id": a.id, "name": a.name, "command": a.command, "cwd": a.cwd }))
                .collect();
            value["agents"]["list"] = json!(list);
        }
    });
}

/// Path to the global settings file (`~/.config/e/config.json`).
pub fn settings_path() -> Option<PathBuf> {
    config_path()
}

/// Directory for database snapshots (`~/.config/e/snapshots/`), created if
/// missing. Returns the directory path.
pub fn snapshot_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let dir = PathBuf::from(home)
        .join(".config")
        .join("e")
        .join("snapshots");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir)
}

/// Path to the shared query-history database (`~/.config/e/history.db`).
/// Ensures the directory exists so the SQLite file can be created.
pub fn history_db_path() -> Option<String> {
    let home = std::env::var_os("HOME")?;
    let dir = PathBuf::from(home).join(".config").join("e");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("history.db").to_string_lossy().into_owned())
}

/// Merge a single key/value into `config.json`, preserving everything else.
pub fn set_value(key: &str, value: Value) {
    update(|v| v[key] = value);
}

pub fn set_bool(key: &str, b: bool) {
    set_value(key, json!(b));
}
pub fn set_usize(key: &str, n: usize) {
    set_value(key, json!(n));
}
pub fn set_str(key: &str, s: &str) {
    set_value(key, json!(s));
}

/// Remember the last opened project so a bare launch reopens it. Also records it
/// at the front of the recent-projects list.
pub fn save_last_project(path: &Path) {
    set_str("last_project", &path.to_string_lossy());
    push_recent_project(path);
}

/// Maximum entries kept in the recent-projects list.
const MAX_RECENT_PROJECTS: usize = 12;

/// Prepend `path` to the recent-projects list (dedup, most-recent-first, capped).
pub fn push_recent_project(path: &Path) {
    let p = path.to_string_lossy().to_string();
    let mut list: Vec<String> = recent_project_strings();
    list.retain(|x| x != &p);
    list.insert(0, p);
    list.truncate(MAX_RECENT_PROJECTS);
    set_value("recent_projects", json!(list));
}

fn recent_project_strings() -> Vec<String> {
    read()
        .get("recent_projects")
        .and_then(|x| x.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// Recent project directories, most-recent-first, filtered to those that still
/// exist on disk.
pub fn recent_projects() -> Vec<PathBuf> {
    recent_project_strings()
        .into_iter()
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .collect()
}

/// Epoch-seconds of the last (successful or attempted) update check.
pub fn last_update_check() -> u64 {
    read()
        .get("last_update_check")
        .and_then(|v| v.as_u64())
        .unwrap_or(0)
}

pub fn set_last_update_check(epoch_secs: u64) {
    set_value("last_update_check", json!(epoch_secs));
}

/// The last opened project directory, if one was recorded and still exists.
pub fn load_last_project() -> Option<PathBuf> {
    let p = PathBuf::from(read().get("last_project")?.as_str()?);
    // `/` is only ever a launch from Finder or the Dock that went wrong, never
    // a project to come back to.
    (p.is_dir() && p.parent().is_some()).then_some(p)
}

/// User-defined snippets, keyed by language id, from the `snippets` section:
/// `"snippets": { "php": [ { "prefix": "dd", "body": "dd($0);" } ] }`.
pub fn load_user_keybindings() -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    let v = read();
    if let Some(obj) = v.get("keybindings").and_then(|s| s.as_object()) {
        for (k, val) in obj {
            if let Some(cmd) = val.as_str() {
                out.insert(k.clone(), cmd.to_string());
            }
        }
    }
    out
}

pub fn load_user_snippets() -> std::collections::HashMap<String, Vec<(String, String)>> {
    let mut out = std::collections::HashMap::new();
    let v = read();
    let Some(obj) = v.get("snippets").and_then(|s| s.as_object()) else {
        return out;
    };
    for (lang, arr) in obj {
        let Some(arr) = arr.as_array() else { continue };
        let mut list = Vec::new();
        for item in arr {
            let prefix = item.get("prefix").and_then(|p| p.as_str());
            let body = item.get("body").and_then(|b| b.as_str());
            if let (Some(p), Some(b)) = (prefix, body) {
                list.push((p.to_string(), b.to_string()));
            }
        }
        if !list.is_empty() {
            out.insert(lang.clone(), list);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_settings_file_with_a_slip_in_it_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("e-config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.json");
        let set = |key: &str| update_file(&path, |v| v[key] = json!(true));

        // No file yet, or an empty one: begin it.
        set("autosave").unwrap();
        std::fs::write(&path, "\n").unwrap();
        set("autosave").unwrap();
        // The rest of a file that can be read stays.
        set("laravel").unwrap();
        assert_eq!(
            read_file(&path).unwrap(),
            json!({"autosave": true, "laravel": true})
        );

        // A comma too many, half a file, and something else altogether.
        for broken in ["{\"theme\": \"nord\",}", "{\"theme\": ", "[1, 2]"] {
            std::fs::write(&path, broken).unwrap();
            assert!(set("autosave").is_err(), "{broken}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
