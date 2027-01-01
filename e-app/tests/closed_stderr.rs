//! What e says on stderr must never be what ends it: std's `eprintln!` panics
//! when nobody is left to read, and in a window callback that is an abort.
#![cfg(unix)]

use std::process::{Command, Stdio};

/// `e --wait` with nothing to edit answers on stderr and leaves with a code of
/// its own, before any window; a panic would be 101.
#[test]
fn a_closed_stderr_does_not_bring_e_down() {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let status = Command::new(env!("CARGO_BIN_EXE_e"))
        .arg("--wait")
        .env("E_EDITOR_SOCK", "/nonexistent/e.sock")
        .env("E_DETACHED", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(writer)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(2));
}
