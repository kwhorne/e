//! The PATH a GUI launch gets, versus the one the shell has.
//!
//! An app started from the Dock, Finder or `open` inherits launchd's
//! environment, whose PATH is `/usr/bin:/bin:/usr/sbin:/sbin`. php (Grove puts
//! it in `~/.grove/bin`), node, intelephense (`~/.npm-global/bin`), Composer's
//! `vendor/bin` — none of it is there, so every tool reads as "not installed"
//! and Artisan has no commands, while the same app started from a terminal
//! finds them all. Ask the user's login shell for its PATH once at startup and
//! adopt it, the way VS Code and the JetBrains IDEs do.

use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// Whether this process has the login shell's PATH: adopted at startup, or
/// inherited from a terminal (`E_NO_SHELL_PATH` says the caller has it).
static HAS_LOGIN_PATH: AtomicBool = AtomicBool::new(false);

/// Whether a command can run through a plain `$SHELL -c` and still find
/// what the user's shell finds. When the login shell couldn't be asked at
/// startup (a slow rc file, say), commands need `-ilc` to set it up again.
pub fn has_login_path() -> bool {
    HAS_LOGIN_PATH.load(Ordering::Relaxed)
}

/// The flags to run a command through `$SHELL` with: plain `-c` once the
/// login PATH is in place — no rc files read, no job control, a few
/// milliseconds — else the interactive login shell.
pub fn command_flags() -> &'static str {
    if has_login_path() {
        "-c"
    } else {
        "-ilc"
    }
}

const MARKER: &str = "__E_PATH__";

/// What separates `PATH`'s entries: `;` on Windows, where `:` is in the
/// drive letters.
const SEP: char = if cfg!(windows) { ';' } else { ':' };

/// Set this process's PATH to the login shell's, merged with what it already
/// had. Call first thing in `main`, before any thread exists. `E_NO_SHELL_PATH`
/// skips it.
pub fn adopt_login_path() {
    if std::env::var_os("E_NO_SHELL_PATH").is_some() {
        HAS_LOGIN_PATH.store(true, Ordering::Relaxed);
        return;
    }
    let current = std::env::var("PATH").unwrap_or_default();
    let mut merged = current.clone();
    if let Some(login) = login_shell_path(Duration::from_secs(4)) {
        HAS_LOGIN_PATH.store(true, Ordering::Relaxed);
        merged = merge_paths(&login, &current);
    }
    // Last, so it never shadows what the shell put first.
    let extra: Vec<String> = composer_bin_dirs()
        .into_iter()
        .filter(|d| d.is_dir())
        .map(|d| d.to_string_lossy().into_owned())
        .collect();
    merged = merge_paths(&merged, &extra.join(&SEP.to_string()));
    if merged != current {
        std::env::set_var("PATH", &merged);
    }
}

/// Where Composer puts what `composer global require` installs —
/// `laravel-lsp`, which `e` installs that way, among them. Composer asks to
/// have it on `PATH` but doesn't put it there, and many shells don't, so a
/// server it installed looked missing.
pub fn composer_bin_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("COMPOSER_HOME") {
        dirs.push(std::path::PathBuf::from(home).join("vendor/bin"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = std::path::PathBuf::from(home);
        dirs.push(home.join(".composer/vendor/bin"));
        dirs.push(home.join(".config/composer/vendor/bin"));
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        dirs.push(std::path::PathBuf::from(xdg).join("composer/vendor/bin"));
    }
    // Windows: `%APPDATA%\Composer\vendor\bin`.
    if let Some(appdata) = std::env::var_os("APPDATA") {
        dirs.push(
            std::path::PathBuf::from(appdata)
                .join("Composer")
                .join("vendor")
                .join("bin"),
        );
    }
    dirs
}

/// Have `cmd` run in a session — and so a process group — of its own, without
/// a controlling terminal.
///
/// Not just a group of its own: `e` started from a terminal is often in the
/// background of it, and an interactive shell (`-ilc`) there wants the
/// terminal for job control. zsh takes it, from under the user's own shell;
/// others are stopped asking for it. And a command that reads a password from
/// `/dev/tty` would wait for one nobody can type. Without a terminal the
/// shell still reads its rc files, and such a command fails and says why —
/// as when `e` is started from the Dock.
#[cfg(unix)]
pub(crate) fn own_session(cmd: &mut Command) -> &mut Command {
    use std::os::unix::process::CommandExt;
    // SAFETY: setsid(2) is async-signal-safe and touches no memory. The
    // forked child isn't a group leader, so it doesn't fail with EPERM.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        })
    }
}

/// Windows has no controlling terminals to keep away from.
#[cfg(not(unix))]
pub(crate) fn own_session(cmd: &mut Command) -> &mut Command {
    cmd
}

/// `$PATH` as the login shell sets it up. `-ilc`: login *and* interactive, so
/// both the profile (where Homebrew writes) and the rc file (where nvm and
/// friends write) run. `None` when the shell fails or takes longer than
/// `timeout` — a slow rc file must not hold the window back.
pub fn login_shell_path(timeout: Duration) -> Option<String> {
    // No login shell to ask; a Windows app gets the user's PATH as it is.
    if cfg!(windows) {
        return None;
    }
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    // `printenv` prints PATH as it is exported, `:`-separated, whatever the
    // shell: in fish `"$PATH"` is a list joined with spaces, which read as
    // one long, missing directory and left every tool "not installed".
    let script = format!("printf %s {MARKER}; printenv PATH; printf %s {MARKER}");
    let mut child = own_session(&mut Command::new(&shell))
        .args(["-ilc", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut stdout, &mut s);
        let _ = tx.send(s);
    });
    let out = match rx.recv_timeout(timeout) {
        Ok(s) => s,
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
    };
    let _ = child.wait();
    extract(&out)
}

/// The PATH between the markers, whatever else the rc files printed.
pub fn extract(out: &str) -> Option<String> {
    let start = out.find(MARKER)? + MARKER.len();
    let end = out[start..].find(MARKER)? + start;
    let path = out[start..end].trim();
    (!path.is_empty()).then(|| path.to_string())
}

/// The login shell's entries first, in its order, then anything the current
/// PATH had that the shell didn't — a terminal's additions survive. No
/// duplicates.
pub fn merge_paths(login: &str, current: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for entry in login.split(SEP).chain(current.split(SEP)) {
        if !entry.is_empty() && !out.contains(&entry) {
            out.push(entry);
        }
    }
    out.join(&SEP.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test's `:`-separated PATH, with this platform's separator.
    fn j(path: &str) -> String {
        path.replace(':', &SEP.to_string())
    }

    #[test]
    fn extracts_the_path_from_a_chatty_shell() {
        let out = "Welcome!\nzsh: no job control\n__E_PATH__/a/bin:/b/bin__E_PATH__\nbye\n";
        assert_eq!(extract(out).as_deref(), Some("/a/bin:/b/bin"));
        assert_eq!(extract("nothing here"), None);
        assert_eq!(extract("__E_PATH____E_PATH__"), None);
    }

    /// `printenv`'s line break is not part of the PATH.
    #[test]
    fn extracts_printenvs_output() {
        let out = "__E_PATH__/a/bin:/b/bin\n__E_PATH__";
        assert_eq!(extract(out).as_deref(), Some("/a/bin:/b/bin"));
    }

    /// Whatever the shell, the PATH comes `:`-separated. fish, when it is
    /// installed, is the one that used to give it with spaces.
    #[cfg(unix)]
    #[test]
    fn every_shell_reports_a_colon_separated_path() {
        for shell in [
            "/bin/sh",
            "/bin/bash",
            "/bin/zsh",
            "/opt/homebrew/bin/fish",
            "/usr/bin/fish",
        ] {
            if !std::path::Path::new(shell).exists() {
                continue;
            }
            let out = Command::new(shell)
                .args([
                    "-c",
                    &format!("printf %s {MARKER}; printenv PATH; printf %s {MARKER}"),
                ])
                .env("PATH", "/usr/bin:/bin:/usr/sbin")
                .output()
                .expect("the shell runs");
            // The rc files may add their own; ours are there as entries.
            let path = extract(&String::from_utf8_lossy(&out.stdout)).unwrap_or_default();
            let entries: Vec<&str> = path.split(':').collect();
            assert!(
                ["/usr/bin", "/bin", "/usr/sbin"]
                    .iter()
                    .all(|e| entries.contains(e)),
                "{shell}: {path}"
            );
        }
    }

    #[test]
    fn composers_bin_goes_last() {
        // Appended after the shell's own, never ahead of it.
        assert_eq!(
            merge_paths(
                &j("/opt/homebrew/bin:/usr/bin"),
                "/Users/me/.composer/vendor/bin"
            ),
            j("/opt/homebrew/bin:/usr/bin:/Users/me/.composer/vendor/bin")
        );
        let dirs = composer_bin_dirs();
        #[cfg(unix)]
        assert!(dirs.iter().any(|d| d.ends_with(".composer/vendor/bin")));
        #[cfg(windows)]
        assert!(dirs.iter().any(|d| d.ends_with("Composer/vendor/bin")));
    }

    #[test]
    fn merge_keeps_the_shell_order_and_the_extras() {
        assert_eq!(
            merge_paths(
                &j("/opt/homebrew/bin:/usr/bin:/bin"),
                &j("/usr/bin:/bin:/extra")
            ),
            j("/opt/homebrew/bin:/usr/bin:/bin:/extra")
        );
        assert_eq!(merge_paths("", "/usr/bin"), "/usr/bin");
        assert_eq!(merge_paths(&j("/a::/b"), "/a"), j("/a:/b"));
    }

    /// Not a test of its own: the part of the one below that runs in a
    /// terminal, as `e` started with `e &` does — in the background of it.
    #[cfg(unix)]
    #[test]
    #[ignore]
    fn in_the_background_of_a_terminal() {
        let Some(answer) = std::env::var_os("E_TEST_ANSWER") else {
            return;
        };
        use std::os::fd::AsRawFd;
        let tty = std::fs::File::open("/dev/tty").expect("a terminal");
        // SAFETY: plain calls on this process and a descriptor held open.
        let owner = || unsafe { libc::tcgetpgrp(tty.as_raw_fd()) };
        unsafe { libc::setpgid(0, 0) };
        let before = owner();
        let login = login_shell_path(Duration::from_secs(10)).is_some();
        let kept = owner() == before;
        let asked = crate::agent_sync::run_command("read x </dev/tty; echo went on", "/");
        let out = asked["stdout"].as_str().unwrap_or_default().trim();
        let text = format!("{login} {kept} {} {out}", owner() == before);
        std::fs::write(&answer, text).unwrap();
    }

    /// The shells `e` starts leave the terminal `e` was started from alone:
    /// an interactive zsh took it over, from under the user's own shell, and
    /// a command that asked for a password there was never done.
    #[cfg(unix)]
    #[test]
    fn a_shell_leaves_the_terminal_it_was_started_from_alone() {
        let me = std::env::current_exe().unwrap();
        for shell in ["/bin/zsh", "/bin/bash", "/bin/sh"] {
            if !std::path::Path::new(shell).exists() {
                continue;
            }
            let answer = std::env::temp_dir().join(format!(
                "e-tty-{}-{}",
                shell.replace('/', "_"),
                std::process::id()
            ));
            let _ = std::fs::remove_file(&answer);
            let mut term = e_term::Terminal::spawn(
                "/bin/sh",
                std::path::Path::new("/"),
                &[
                    ("SHELL".into(), shell.into()),
                    (
                        "E_TEST_ANSWER".into(),
                        answer.to_string_lossy().into_owned(),
                    ),
                ],
                24,
                80,
                Box::new(|| {}),
            )
            .expect("a terminal");
            let test = "shell_env::tests::in_the_background_of_a_terminal";
            term.write(format!("'{}' --exact {test} --ignored\n", me.display()).as_bytes());
            let mut said = String::new();
            for _ in 0..200 {
                said = std::fs::read_to_string(&answer).unwrap_or_default();
                if !said.is_empty() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = std::fs::remove_file(&answer);
            // The login shell answered; the terminal was left alone by it
            // and by the command; and the command went on.
            assert_eq!(
                said,
                "true true true went on",
                "{shell}: {}",
                term.screen_text()
            );
        }
    }

    /// The login shell answers within the timeout and has a PATH.
    #[cfg(unix)]
    #[test]
    fn the_login_shell_reports_a_path() {
        let path = login_shell_path(Duration::from_secs(20)).expect("login shell answers");
        assert!(path.contains("/bin"), "{path}");
    }
}
