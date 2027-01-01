//! The few things done differently per OS: opening a URL, revealing a file,
//! moving one to the trash, and showing a notification.
//!
//! Paths and messages go to helper programs as arguments, never spliced into
//! a script, so quotes and backslashes (every PHP namespace has one) arrive
//! intact. Spawned helpers are waited on from a thread, so they don't linger
//! as zombies.

use std::path::Path;
use std::process::Command;

/// This program's executable, with symlinks followed. `e` is usually started
/// through the `/usr/local/bin/e` link, and `std::env::current_exe` reports
/// that path — outside `e.app`, so nothing looking for the bundle found it.
pub fn current_exe() -> std::io::Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(exe.canonicalize().unwrap_or(exe))
}

/// Start `cmd` and reap it in the background.
fn spawn_detached(mut cmd: Command) {
    if let Ok(mut child) = cmd.spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

/// Open a URL in the default browser (or mail client, for `mailto:`).
pub fn open_url(url: &str) {
    #[cfg(target_os = "macos")]
    let cmd = {
        let mut c = Command::new("open");
        c.arg(url);
        c
    };
    #[cfg(target_os = "windows")]
    let cmd = {
        // Not `cmd /C start`: cmd reads `&`, `|`, `^` and `%` in the URL as
        // its own, so a link with `&b=` ran `b=` as a command.
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler").arg(url);
        c
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    spawn_detached(cmd);
}

/// Show `path` in the file manager, selected where the platform can.
pub fn reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    let cmd = {
        let mut c = Command::new("open");
        c.arg("-R").arg(path);
        c
    };
    #[cfg(target_os = "windows")]
    let cmd = {
        let mut c = Command::new("explorer");
        c.arg(format!("/select,{}", path.display()));
        c
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(path.parent().unwrap_or(path));
        c
    };
    spawn_detached(cmd);
}

/// Move `path` to the trash. Blocking — call it off the UI thread.
pub fn trash(path: &Path) -> Result<(), String> {
    // AppleScript's aliases lead through a link to what it points at, and
    // Laravel's `public/storage` points at the app's uploads.
    #[cfg(target_os = "macos")]
    if path.symlink_metadata().is_ok_and(|m| m.is_symlink()) {
        return trash_link(path).map(|_| ());
    }
    #[cfg(target_os = "macos")]
    let output = Command::new("osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            // Coerced outside the `tell`: Finder can't resolve `POSIX file`.
            "set f to (POSIX file (item 1 of argv)) as alias",
            "-e",
            "tell application \"Finder\" to delete f",
            "-e",
            "end run",
        ])
        .arg(path)
        .output();
    #[cfg(not(target_os = "macos"))]
    let output = Command::new("gio").arg("trash").arg(path).output();
    match output {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// Move the link at `path` itself to the trash; returns where it is there.
#[cfg(target_os = "macos")]
fn trash_link(path: &Path) -> Result<std::path::PathBuf, String> {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::NSString;
    let text = path.to_str().ok_or("its name isn't text")?;
    objc2::rc::autoreleasepool(|_| unsafe {
        let urls = AnyClass::get(c"NSURL").ok_or("no NSURL")?;
        let managers = AnyClass::get(c"NSFileManager").ok_or("no NSFileManager")?;
        let url: *mut AnyObject = msg_send![urls,
            fileURLWithPath: &*NSString::from_str(text),
            isDirectory: Bool::NO];
        let manager: *mut AnyObject = msg_send![managers, defaultManager];
        let mut landed: *mut AnyObject = std::ptr::null_mut();
        let mut error: *mut AnyObject = std::ptr::null_mut();
        let ok: Bool = msg_send![manager,
            trashItemAtURL: url,
            resultingItemURL: &mut landed,
            error: &mut error];
        let said = |from: *mut AnyObject, what: Option<objc2::rc::Retained<NSString>>| {
            (!from.is_null())
                .then_some(what)
                .flatten()
                .map(|s| s.to_string())
        };
        if ok.as_bool() {
            let at = if landed.is_null() {
                None
            } else {
                msg_send![landed, path]
            };
            Ok(said(landed, at).unwrap_or_default().into())
        } else {
            let why = if error.is_null() {
                None
            } else {
                msg_send![error, localizedDescription]
            };
            Err(said(error, why).unwrap_or_else(|| "macOS refused".into()))
        }
    })
}

/// Show a desktop notification: macOS through `osascript`, elsewhere through
/// `notify-send`.
pub fn notify(message: &str) {
    #[cfg(target_os = "macos")]
    {
        let mut c = Command::new("osascript");
        c.args([
            "-e",
            "on run argv",
            "-e",
            "display notification (item 1 of argv) with title \"e\"",
            "-e",
            "end run",
        ])
        .arg(message);
        spawn_detached(c);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let mut c = Command::new("notify-send");
        c.arg("e").arg(message);
        spawn_detached(c);
    }
}

#[cfg(test)]
mod tests {
    /// What a link points at stays where it is.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_link_goes_to_the_trash_without_its_target() {
        let dir = std::env::temp_dir().join(format!("e-trash-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("uploads")).unwrap();
        std::fs::write(dir.join("uploads/photo.jpg"), "x").unwrap();
        let link = dir.join(format!("e-test-link-{}", std::process::id()));
        std::os::unix::fs::symlink(dir.join("uploads"), &link).unwrap();
        let landed = super::trash_link(&link).unwrap();
        assert!(link.symlink_metadata().is_err());
        assert!(dir.join("uploads/photo.jpg").exists());
        // Only the link made here, out of the trash again.
        assert!(landed.symlink_metadata().unwrap().is_symlink());
        std::fs::remove_file(&landed).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
