//! A PTY-backed terminal.
//!
//! The screen model is [`vt100`]: the alternate screen (`less`, `vim`,
//! `htop`, `git log` leave the scrollback as it was), scroll regions,
//! inserting and deleting lines and characters, application cursor keys,
//! wide characters, and a resize that pushes the top into the scrollback
//! instead of cutting off the bottom. What the program asks of the terminal
//! (where the cursor is, what kind of terminal it is) is answered here, since
//! some programs wait for the answer.

use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Context, Result};
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

/// An RGB colour.
pub type Rgb = (u8, u8, u8);

/// A coloured run of text within a line: `(text, fg, bg)`.
pub type Run = (String, Option<Rgb>, Option<Rgb>);

/// Maximum number of scrolled-off lines kept for scrollback.
const SCROLLBACK_MAX: usize = 5000;

/// The colours an inverse-video cell swaps when it has none of its own
/// (`less`'s status line, `vim`'s): light text on the dark panel.
const DEFAULT_COLORS: (Rgb, Rgb) = ((0xab, 0xb2, 0xbf), (0x1e, 0x22, 0x27));

/// What is to be written to the program, in order. A thread of its own writes
/// it: the kernel takes only so much for a program that isn't reading, and
/// neither the UI nor the reader (which holds the screen) can wait for that.
type Input = std::sync::mpsc::Sender<Vec<u8>>;

/// Answers the program's questions about the terminal, through the PTY.
struct Replies {
    input: Input,
}

impl vt100::Callbacks for Replies {
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        i1: Option<u8>,
        _i2: Option<u8>,
        params: &[&[u16]],
        c: char,
    ) {
        if let Some(reply) = reply_to(screen.cursor_position(), i1, params, c) {
            let _ = self.input.send(reply);
        }
    }
}

/// The answer to a query: the cursor position (`CSI 6 n`), "all is well"
/// (`CSI 5 n`), and what terminal this is (`CSI c`, `CSI > c`). Shells and
/// editors ask at start-up — fish waits for an answer — and lay out by it.
pub fn reply_to(cursor: (u16, u16), i1: Option<u8>, params: &[&[u16]], c: char) -> Option<Vec<u8>> {
    let first = params.first().and_then(|p| p.first()).copied().unwrap_or(0);
    match (i1, c, first) {
        (None, 'n', 6) => Some(format!("\x1b[{};{}R", cursor.0 + 1, cursor.1 + 1).into_bytes()),
        (None, 'n', 5) => Some(b"\x1b[0n".to_vec()),
        // A VT220 with colour: what most terminals say about themselves.
        (None, 'c', 0) => Some(b"\x1b[?62;22c".to_vec()),
        (Some(b'>'), 'c', 0) => Some(b"\x1b[>1;10;0c".to_vec()),
        _ => None,
    }
}

fn color(c: vt100::Color) -> Option<Rgb> {
    match c {
        vt100::Color::Default => None,
        vt100::Color::Idx(n) => Some(xterm256(n)),
        vt100::Color::Rgb(r, g, b) => Some((r, g, b)),
    }
}

/// The visible lines (respecting the scrollback position), each as coloured
/// runs. Trailing blank cells are dropped unless they carry a background
/// colour. An inverse cell swaps its colours, taking `defaults` (fg, bg) for
/// the ones it doesn't have.
fn screen_runs(screen: &vt100::Screen, defaults: (Rgb, Rgb)) -> Vec<Vec<Run>> {
    let (rows, cols) = screen.size();
    (0..rows.get())
        .map(|r| {
            let mut cells: Vec<(&str, Option<Rgb>, Option<Rgb>)> = Vec::new();
            for c in 0..cols.get() {
                let Some(cell) = screen.cell(r, c) else {
                    break;
                };
                if cell.is_wide_continuation() {
                    continue;
                }
                let text = if cell.has_contents() {
                    cell.contents()
                } else {
                    " "
                };
                let (mut fg, mut bg) = (color(cell.fgcolor()), color(cell.bgcolor()));
                if cell.inverse() {
                    let (f, b) = (fg.unwrap_or(defaults.0), bg.unwrap_or(defaults.1));
                    fg = Some(b);
                    bg = Some(f);
                }
                cells.push((text, fg, bg));
            }
            let last = cells
                .iter()
                .rposition(|(t, _, bg)| *t != " " || bg.is_some())
                .map_or(0, |i| i + 1);
            let mut runs: Vec<Run> = Vec::new();
            for (text, fg, bg) in &cells[..last] {
                match runs.last_mut() {
                    Some((s, f, b)) if f == fg && b == bg => s.push_str(text),
                    _ => runs.push((text.to_string(), *fg, *bg)),
                }
            }
            runs
        })
        .collect()
}

/// The cursor in visible coordinates: `None` when hidden by the program or
/// scrolled out of view.
fn visible_cursor(screen: &vt100::Screen) -> Option<(usize, usize)> {
    if screen.hide_cursor() {
        return None;
    }
    let (row, col) = screen.cursor_position();
    let (rows, _) = screen.size();
    let row = row as usize + screen.scrollback();
    (row < rows.get() as usize).then_some((row, col as usize))
}

fn size(rows: usize, cols: usize) -> (NonZeroU16, NonZeroU16) {
    let n =
        |v: usize| NonZeroU16::new(v.clamp(1, u16::MAX as usize) as u16).unwrap_or(NonZeroU16::MIN);
    (n(rows), n(cols))
}

/// What a paste of `text` sends: line breaks as `\r`, as the Enter key
/// does; with `bracketed`, the text between `ESC [200~` and `ESC [201~`,
/// with any escape character taken out so the text can't end the bracket
/// early and have the rest run.
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed {
        let inner: String = text.chars().filter(|c| *c != '\x1b').collect();
        format!("\x1b[200~{inner}\x1b[201~").into_bytes()
    } else {
        text.into_bytes()
    }
}

/// A live terminal session. Dropping it ends the program in it: the process
/// group is hung up, and reaped off the calling thread, so no zombie stays.
pub struct Terminal {
    /// Set by the reader thread when the PTY closes (the process exited).
    exited: Arc<std::sync::atomic::AtomicBool>,
    master: Box<dyn MasterPty + Send>,
    input: Input,
    child: Option<Box<dyn Child + Send + Sync>>,
    parser: Arc<Mutex<vt100::Parser<Replies>>>,
}

impl Terminal {
    /// Spawn `shell` in `cwd`, with `env` added to the inherited environment.
    /// `on_update` is called (on the reader thread) whenever output is
    /// received, so the UI can repaint.
    pub fn spawn(
        shell: &str,
        cwd: &Path,
        env: &[(String, String)],
        rows: usize,
        cols: usize,
        on_update: Box<dyn Fn() + Send>,
    ) -> Result<Self> {
        let mut cmd = CommandBuilder::new(shell);
        cmd.cwd(cwd);
        for (k, v) in env {
            cmd.env(k, v);
        }
        Self::spawn_builder(cmd, rows, cols, on_update)
    }

    /// Run a command line through the user's **interactive login** shell
    /// (`$SHELL -ilc "..."`), so PATH and the usual environment are available.
    /// The interactive flag is important: tools installed via nvm/rbenv/etc. are
    /// commonly added to PATH in `.zshrc`/`.bashrc`, which non-interactive
    /// shells skip — that's why a GUI-launched app sees "command not found".
    /// Used to launch CLI agents (Elyra, Claude Code, Codex …).
    pub fn spawn_command(
        cmdline: &str,
        cwd: &Path,
        env: &[(String, String)],
        rows: usize,
        cols: usize,
        on_update: Box<dyn Fn() + Send>,
    ) -> Result<Self> {
        let mut cmd = CommandBuilder::new(default_shell());
        cmd.arg("-ilc");
        cmd.arg(cmdline);
        cmd.cwd(cwd);
        for (k, v) in env {
            cmd.env(k, v);
        }
        Self::spawn_builder(cmd, rows, cols, on_update)
    }

    fn spawn_builder(
        mut cmd: CommandBuilder,
        rows: usize,
        cols: usize,
        on_update: Box<dyn Fn() + Send>,
    ) -> Result<Self> {
        let pty = native_pty_system();
        let pair = pty
            .openpty(PtySize {
                rows: rows as u16,
                cols: cols as u16,
                pixel_width: 0,
                pixel_height: 0,
            })
            .context("openpty")?;

        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        let child = pair.slave.spawn_command(cmd).context("spawn command")?;
        // The child has its own copy; ours would keep the PTY open after it
        // exits, and the reader would never see the end.
        drop(pair.slave);

        let mut reader = pair.master.try_clone_reader().context("clone reader")?;
        let mut writer = pair.master.take_writer().context("take writer")?;
        let (input, queued) = std::sync::mpsc::channel::<Vec<u8>>();
        // Ends with the terminal, or with the program.
        thread::spawn(move || {
            for bytes in queued {
                if writer.write_all(&bytes).is_err() || writer.flush().is_err() {
                    break;
                }
            }
        });
        let (r, c) = size(rows, cols);
        let parser = Arc::new(Mutex::new(vt100::Parser::new_with_callbacks(
            r,
            c,
            SCROLLBACK_MAX,
            Replies {
                input: input.clone(),
            },
        )));
        let exited = Arc::new(std::sync::atomic::AtomicBool::new(false));

        {
            let parser = parser.clone();
            let exited = exited.clone();
            thread::spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    match reader.read(&mut buf) {
                        // EOF (or EIO on macOS) once the shell has exited.
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if let Ok(mut p) = parser.lock() {
                                // New output while scrolled up keeps the view
                                // where it was; vt100 holds the offset.
                                p.process(&buf[..n]);
                            }
                            on_update();
                        }
                    }
                }
                exited.store(true, std::sync::atomic::Ordering::SeqCst);
                // One more tick, so the owner notices without waiting for input.
                on_update();
            });
        }

        Ok(Self {
            master: pair.master,
            input,
            child: Some(child),
            parser,
            exited,
        })
    }

    /// Has the shell (or command) exited? True once the PTY reached EOF; the
    /// owner should close the session rather than leave a dead prompt.
    pub fn has_exited(&self) -> bool {
        self.exited.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Send bytes to the shell (keyboard input). Returns at once.
    pub fn write(&mut self, bytes: &[u8]) {
        let _ = self.input.send(bytes.to_vec());
    }

    fn with_screen<R>(&self, f: impl FnOnce(&vt100::Screen) -> R) -> Option<R> {
        self.parser.lock().ok().map(|p| f(p.screen()))
    }

    /// Send pasted `text` to the shell: as typed text, its line breaks as
    /// Enter (`\r`), and wrapped in bracketed-paste markers when the program
    /// asked for them, so a pasted block lands at the prompt instead of
    /// running line by line.
    pub fn paste(&mut self, text: &str) {
        let bracketed = self.with_screen(|s| s.bracketed_paste()).unwrap_or(false);
        self.write(&paste_bytes(text, bracketed));
    }

    /// Whether the program asked for application cursor keys (`CSI ? 1 h`):
    /// the arrows, Home and End are then sent as `ESC O x`. `vim` and `less`
    /// do; a shell doesn't.
    pub fn application_cursor(&self) -> bool {
        self.with_screen(|s| s.application_cursor())
            .unwrap_or(false)
    }

    /// Whether a full-screen program has the alternate screen up (`less`,
    /// `vim`, `htop`): there is no scrollback to scroll, and the wheel is
    /// better sent as arrow keys.
    pub fn alternate_screen(&self) -> bool {
        self.with_screen(|s| s.alternate_screen()).unwrap_or(false)
    }

    /// The text on screen, a line each, without trailing blanks.
    pub fn screen_text(&self) -> String {
        self.snapshot_runs()
            .iter()
            .map(|line| {
                line.iter()
                    .map(|(t, _, _)| t.as_str())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
            .trim_end()
            .to_string()
    }

    /// Current screen as per-line coloured runs.
    pub fn snapshot_runs(&self) -> Vec<Vec<Run>> {
        self.snapshot_runs_with(DEFAULT_COLORS)
    }

    /// [`Self::snapshot_runs`], with the panel's own text and background
    /// colours for inverse video.
    pub fn snapshot_runs_with(&self, defaults: (Rgb, Rgb)) -> Vec<Vec<Run>> {
        self.with_screen(|s| screen_runs(s, defaults))
            .unwrap_or_default()
    }

    /// Current cursor position `(row, col)` in visible coordinates, or `None`
    /// when the program hides it or the view is scrolled away from it.
    pub fn cursor(&self) -> Option<(usize, usize)> {
        self.with_screen(visible_cursor).flatten()
    }

    /// Scroll the view into / out of the scrollback history.
    pub fn scroll_up(&self, n: usize) {
        if let Ok(mut p) = self.parser.lock() {
            let at = p.screen().scrollback();
            p.screen_mut().set_scrollback(at.saturating_add(n));
        }
    }
    pub fn scroll_down(&self, n: usize) {
        if let Ok(mut p) = self.parser.lock() {
            let at = p.screen().scrollback();
            p.screen_mut().set_scrollback(at.saturating_sub(n));
        }
    }
    pub fn scroll_to_bottom(&self) {
        if let Ok(mut p) = self.parser.lock() {
            p.screen_mut().set_scrollback(0);
        }
    }

    /// The size the screen has now, `(rows, cols)`.
    pub fn size(&self) -> (usize, usize) {
        self.with_screen(|s| {
            let (r, c) = s.size();
            (r.get() as usize, c.get() as usize)
        })
        .unwrap_or((0, 0))
    }

    /// Resize the PTY and the screen. Getting shorter pushes the lines above
    /// the cursor into the scrollback (the prompt stays in view); getting
    /// taller brings them back. A size it already has changes nothing.
    pub fn resize(&self, rows: usize, cols: usize) {
        if self.size() == (rows, cols) {
            return;
        }
        let _ = self.master.resize(PtySize {
            rows: rows as u16,
            cols: cols as u16,
            pixel_width: 0,
            pixel_height: 0,
        });
        if let Ok(mut p) = self.parser.lock() {
            let (r, c) = size(rows, cols);
            p.set_size(r, c);
        }
    }
}

impl Drop for Terminal {
    /// End the program and reap it: hang up (what closing a terminal window
    /// does), and wait for it on a thread of its own — a program that
    /// ignores the hang-up is killed after a moment.
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        #[cfg(unix)]
        if let Some(pid) = child.process_id() {
            // The whole job: the shell, and what it is running in front.
            unsafe {
                libc::kill(-(pid as i32), libc::SIGHUP);
                libc::kill(pid as i32, libc::SIGHUP);
            }
        }
        #[cfg(not(unix))]
        let _ = child.kill();
        thread::spawn(move || {
            for _ in 0..20 {
                if let Ok(Some(_)) = child.try_wait() {
                    return;
                }
                thread::sleep(std::time::Duration::from_millis(50));
            }
            let _ = child.kill();
            let _ = child.wait();
        });
    }
}

/// The user's preferred shell.
pub fn default_shell() -> String {
    std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".to_string())
}

/// The 8 standard ANSI colours (index 0..=7).
fn ansi16(i: u16) -> (u8, u8, u8) {
    match i {
        0 => (0x2b, 0x30, 0x39), // black (slightly lifted for visibility)
        1 => (0xe0, 0x6c, 0x75), // red
        2 => (0x98, 0xc3, 0x79), // green
        3 => (0xe5, 0xc0, 0x7b), // yellow
        4 => (0x61, 0xaf, 0xef), // blue
        5 => (0xc6, 0x78, 0xdd), // magenta
        6 => (0x56, 0xb6, 0xc2), // cyan
        _ => (0xab, 0xb2, 0xbf), // white
    }
}

/// The 8 bright ANSI colours (index 0..=7).
fn ansi16_bright(i: u16) -> (u8, u8, u8) {
    match i {
        0 => (0x5c, 0x63, 0x70),
        1 => (0xff, 0x8b, 0x94),
        2 => (0xb5, 0xe8, 0x90),
        3 => (0xff, 0xe2, 0x9a),
        4 => (0x8a, 0xc6, 0xff),
        5 => (0xe0, 0x9a, 0xf5),
        6 => (0x7e, 0xd6, 0xe0),
        _ => (0xff, 0xff, 0xff),
    }
}

/// xterm 256-colour palette.
fn xterm256(n: u8) -> (u8, u8, u8) {
    match n {
        0..=7 => ansi16(n as u16),
        8..=15 => ansi16_bright((n - 8) as u16),
        16..=231 => {
            let n = n - 16;
            let r = n / 36;
            let g = (n % 36) / 6;
            let b = n % 6;
            let conv = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            (conv(r), conv(g), conv(b))
        }
        _ => {
            let v = 8 + (n - 232) * 10;
            (v, v, v)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(rows: u16, cols: u16) -> vt100::Parser {
        vt100::Parser::new(
            NonZeroU16::new(rows).unwrap(),
            NonZeroU16::new(cols).unwrap(),
            100,
        )
    }

    fn text(p: &vt100::Parser) -> Vec<String> {
        screen_runs(p.screen(), DEFAULT_COLORS)
            .iter()
            .map(|l| l.iter().map(|(t, _, _)| t.as_str()).collect())
            .collect()
    }

    #[test]
    fn scrollback_and_bg() {
        let mut p = screen(3, 10);
        for i in 0..6 {
            p.process(format!("line{i}\r\n").as_bytes());
        }
        assert!(p.screen().scrollback_len() >= 3);
        p.screen_mut().set_scrollback(2);
        assert_eq!(text(&p), ["line2", "line3", "line4"]);
        let mut p2 = screen(2, 10);
        p2.process(b"\x1b[41mX\x1b[0m");
        let r = screen_runs(p2.screen(), DEFAULT_COLORS);
        assert!(r[0].iter().any(|(_, _, bg)| bg.is_some()), "{:?}", r[0]);
    }

    /// `less` and `vim` draw on the alternate screen; leaving it brings the
    /// shell's screen back as it was, and nothing they drew is in the
    /// scrollback.
    #[test]
    fn the_alternate_screen_leaves_the_shell_as_it_was() {
        let mut p = screen(3, 20);
        p.process(b"$ less file\r\n");
        p.process(b"\x1b[?1049h\x1b[H\x1b[2Jpage one\r\npage two\r\n(END)");
        assert_eq!(text(&p), ["page one", "page two", "(END)"]);
        p.process(b"\x1b[?1049l");
        assert_eq!(text(&p), ["$ less file", "", ""]);
        assert_eq!(p.screen().scrollback_len(), 0);
    }

    /// Getting shorter keeps the prompt: the top goes into the scrollback.
    #[test]
    fn shrinking_keeps_the_prompt_and_growing_brings_lines_back() {
        let mut p = screen(4, 20);
        p.process(b"one\r\ntwo\r\nthree\r\n$ ");
        let (r, c) = size(2, 20);
        p.set_size(r, c);
        assert_eq!(text(&p), ["three", "$"]);
        let (r, c) = size(4, 20);
        p.set_size(r, c);
        assert_eq!(text(&p), ["one", "two", "three", "$"]);
    }

    #[test]
    fn inverse_video_swaps_in_the_default_colours() {
        let mut p = screen(1, 10);
        p.process(b"\x1b[7m:\x1b[0m");
        let r = screen_runs(p.screen(), DEFAULT_COLORS);
        assert_eq!(
            r[0][0],
            (
                ":".to_string(),
                Some(DEFAULT_COLORS.1),
                Some(DEFAULT_COLORS.0)
            )
        );
    }

    #[test]
    fn modes_follow_the_program() {
        let mut p = screen(2, 10);
        assert!(!p.screen().bracketed_paste() && !p.screen().application_cursor());
        p.process(b"\x1b[?2004h\x1b[?1h");
        assert!(p.screen().bracketed_paste() && p.screen().application_cursor());
        p.process(b"\x1b[?25l");
        assert_eq!(visible_cursor(p.screen()), None);
    }

    #[test]
    fn queries_are_answered() {
        assert_eq!(reply_to((4, 9), None, &[&[6]], 'n').unwrap(), b"\x1b[5;10R");
        assert_eq!(reply_to((0, 0), None, &[&[5]], 'n').unwrap(), b"\x1b[0n");
        assert!(reply_to((0, 0), None, &[], 'c').is_some());
        assert!(reply_to((0, 0), Some(b'>'), &[], 'c').is_some());
        assert_eq!(reply_to((0, 0), None, &[&[3]], 'n'), None);
    }

    #[test]
    fn a_paste_is_typed_text_and_cannot_end_its_bracket() {
        assert_eq!(paste_bytes("ls\npwd\r\n", false), b"ls\rpwd\r");
        assert_eq!(
            paste_bytes("echo a\nrm x\x1b[201~; reboot", true),
            b"\x1b[200~echo a\rrm x[201~; reboot\x1b[201~"
        );
    }

    fn wait_for(f: impl Fn() -> bool) -> bool {
        for _ in 0..100 {
            if f() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    }

    #[test]
    fn has_exited_flips_when_the_shell_leaves() {
        let ticks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let t2 = ticks.clone();
        let mut term = Terminal::spawn(
            "/bin/sh",
            Path::new("/"),
            &[],
            24,
            80,
            Box::new(move || {
                t2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }),
        )
        .expect("a shell in a pty");
        assert!(!term.has_exited());
        term.write(b"exit\n");
        assert!(
            wait_for(|| term.has_exited()),
            "the pty reached EOF after `exit`"
        );
        assert!(ticks.load(std::sync::atomic::Ordering::SeqCst) >= 1);
    }

    /// Closing a terminal ends what runs in it and leaves no zombie.
    #[cfg(unix)]
    #[test]
    fn dropping_a_terminal_ends_and_reaps_its_shell() {
        let term = Terminal::spawn("/bin/sh", Path::new("/"), &[], 24, 80, Box::new(|| {}))
            .expect("a shell in a pty");
        let pid = term
            .child
            .as_ref()
            .and_then(|c| c.process_id())
            .expect("a pid") as i32;
        drop(term);
        // Gone and reaped: `kill 0` fails once the pid is no longer ours.
        assert!(
            wait_for(|| unsafe { libc::kill(pid, 0) } != 0),
            "the shell {pid} is still there after the terminal closed"
        );
    }

    /// Run `f` on a thread of its own; whether it returned within 3 seconds.
    #[cfg(unix)]
    fn returns(f: impl FnOnce() + Send + 'static) -> bool {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            f();
            let _ = tx.send(());
        });
        rx.recv_timeout(std::time::Duration::from_secs(3)).is_ok()
    }

    /// The kernel takes only so much input for a program that isn't reading;
    /// whoever pastes more (the UI thread) must not be the one to wait.
    #[cfg(unix)]
    #[test]
    fn a_large_paste_into_a_busy_program_returns_at_once() {
        let mut term = Terminal::spawn("/bin/sh", Path::new("/"), &[], 24, 80, Box::new(|| {}))
            .expect("a shell in a pty");
        // `ready` on a line of its own: a shell slow to start shows its prompt
        // only after what was typed, and would put it right there.
        term.write(b"stty raw -echo; printf '\\r\\nready'; sleep 20\n");
        assert!(wait_for(|| term.screen_text().contains("\nready")));
        assert!(
            returns(move || term.paste(&"x".repeat(200_000))),
            "the paste waited for the program to read it"
        );
    }

    /// Nor may a program that asks without reading the answers.
    #[cfg(unix)]
    #[test]
    fn unread_answers_do_not_hold_up_the_screen() {
        let mut term = Terminal::spawn("/bin/sh", Path::new("/"), &[], 24, 80, Box::new(|| {}))
            .expect("a shell in a pty");
        term.write(b"stty raw -echo; i=0; while [ $i -lt 20000 ]; do printf '\\033[6n'; i=$((i+1)); done; echo asked; sleep 20\n");
        std::thread::sleep(std::time::Duration::from_secs(2));
        assert!(
            returns(move || drop(term.screen_text())),
            "reading the screen waited for the program to read its answers"
        );
    }

    /// A shell asking where the cursor is gets an answer through the PTY.
    #[cfg(unix)]
    #[test]
    fn a_cursor_query_is_answered_through_the_pty() {
        let mut term = Terminal::spawn("/bin/sh", Path::new("/"), &[], 24, 80, Box::new(|| {}))
            .expect("a shell in a pty");
        // Ask, then read the answer back as typed input and show it.
        term.write(b"stty -echo raw; printf '\\033[6n'; dd bs=1 count=4 2>/dev/null | od -c | head -1; stty sane\n");
        // `od -c` shows the answer's start, `ESC [ <row> ;`.
        assert!(
            wait_for(|| term.screen_text().contains("033   [")),
            "no answer: {}",
            term.screen_text()
        );
    }
}
