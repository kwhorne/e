//! File-explorer operations: a name prompt (new file/folder, rename,
//! duplicate) and the supporting filesystem helpers.

use std::path::{Path, PathBuf};

use floem::keyboard::{Key, NamedKey};
use floem::reactive::{RwSignal, SignalGet, SignalUpdate};
use floem::views::{container, label, stack, text_input, Decorators};
use floem::IntoView;

use crate::state::AppState;
use crate::theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FileOpKind {
    NewFile,
    NewFolder,
    Rename,
    Duplicate,
}

impl FileOpKind {
    pub fn title(self) -> &'static str {
        match self {
            FileOpKind::NewFile => "New file name:",
            FileOpKind::NewFolder => "New folder name:",
            FileOpKind::Rename => "Rename to:",
            FileOpKind::Duplicate => "Duplicate as:",
        }
    }
}

/// Reactive state for the name-prompt modal.
#[derive(Clone, Copy)]
pub struct FileOp {
    pub open: RwSignal<bool>,
    pub kind: RwSignal<FileOpKind>,
    /// Base directory (for new) or the target path (rename/duplicate).
    pub base: RwSignal<PathBuf>,
    pub input: RwSignal<String>,
}

impl FileOp {
    pub fn new() -> Self {
        Self {
            open: RwSignal::new(false),
            kind: RwSignal::new(FileOpKind::NewFile),
            base: RwSignal::new(PathBuf::new()),
            input: RwSignal::new(String::new()),
        }
    }
}

/// A default "duplicate" name: `foo.rs` -> `foo copy.rs`, or `foo copy 2.rs`
/// when that is taken.
pub fn duplicate_name(path: &Path) -> String {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("copy");
    let ext = path.extension().and_then(|e| e.to_str());
    let name = |copy: String| match ext {
        Some(ext) => format!("{stem} {copy}.{ext}"),
        None => format!("{stem} {copy}"),
    };
    (1..1000)
        .map(|n| match n {
            1 => name("copy".into()),
            n => name(format!("copy {n}")),
        })
        .find(|n| !is_there(&path.with_file_name(n)))
        .unwrap_or_else(|| name("copy".into()))
}

/// Whether anything is at `path`, a dangling link included.
fn is_there(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Whether `a` and `b` are one entry of one folder, spelled in two ways: on a
/// disk that doesn't tell case apart, `User.php` and `USER.php` are.
fn same_entry(a: &Path, b: &Path) -> bool {
    let lower = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
    let folder = |p: &Path| p.parent().and_then(|d| d.canonicalize().ok());
    #[cfg(unix)]
    let one_file = {
        use std::os::unix::fs::MetadataExt;
        match (a.symlink_metadata(), b.symlink_metadata()) {
            (Ok(a), Ok(b)) => (a.dev(), a.ino()) == (b.dev(), b.ino()),
            _ => false,
        }
    };
    #[cfg(not(unix))]
    let one_file = is_there(a) && is_there(b);
    one_file && lower(a) == lower(b) && folder(a) == folder(b)
}

/// Refuse a `to` that something else already has, before `from` is moved or
/// copied there.
pub fn check_free(from: &Path, to: &Path) -> std::io::Result<()> {
    if is_there(to) && !same_entry(from, to) {
        let name = to.file_name().unwrap_or(to.as_os_str()).to_string_lossy();
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("{name} already exists"),
        ));
    }
    Ok(())
}

/// Move `from` to `to`, making the folders it needs. Never over something
/// that is there; only changing the case of a name is fine.
pub fn move_path(from: &Path, to: &Path) -> std::io::Result<()> {
    check_free(from, to)?;
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::rename(from, to)
}

/// Recursively copy a file or directory.
pub fn copy_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        std::fs::create_dir_all(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            copy_recursive(&entry.path(), &dst.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(src, dst).map(|_| ())
    }
}

/// The name-prompt modal overlay.
pub fn file_op_prompt(state: AppState) -> impl IntoView {
    let op = state.file_op;

    let title =
        label(move || op.kind.get().title()).style(|s| s.color(theme::fg_dim()).font_size(12.0));

    let input = text_input(op.input)
        .on_enter(move || state.confirm_file_op())
        .style(|s| {
            theme::input_colors(s)
                .width(320.0)
                .height(30.0)
                .padding_horiz(8.0)
                .border(1.0)
                .border_radius(4.0)
        })
        .request_focus(move || {
            op.open.get();
        })
        .on_key_down(
            Key::Named(NamedKey::Escape),
            |_| true,
            move |_| op.open.set(false),
        );

    let box_ = stack((title, input)).style(|s| {
        s.flex_col()
            .gap(8.0)
            .padding(14.0)
            .background(theme::bg_panel())
            .border(1.0)
            .border_color(theme::border())
            .border_radius(8.0)
    });

    container(box_)
        .style(move |s| {
            let s = s
                .absolute()
                .inset(0.0)
                .size_full()
                .justify_center()
                .padding_top(120.0);
            if op.open.get() {
                s
            } else {
                s.hide()
            }
        })
        .on_click_stop(move |_| op.open.set(false))
}

#[cfg(test)]
mod tests {
    use super::{check_free, duplicate_name, move_path};
    use std::path::{Path, PathBuf};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("e-fileops-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_move_never_lands_on_another_file() {
        let dir = scratch("move");
        let (a, b) = (dir.join("a.php"), dir.join("b.php"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let e = move_path(&a, &b).unwrap_err();
        assert_eq!(e.to_string(), "b.php already exists");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "a");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "b");
        assert!(check_free(&a, &dir.join("c.php")).is_ok());
        move_path(&a, &dir.join("new/c.php")).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("new/c.php")).unwrap(), "a");
        // Another name for the same contents is still another file.
        #[cfg(unix)]
        {
            std::fs::hard_link(&b, dir.join("link.php")).unwrap();
            assert!(move_path(&b, &dir.join("link.php")).is_err());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_name_can_change_only_its_case() {
        let dir = scratch("case");
        std::fs::write(dir.join("OauthToken.php"), "x").unwrap();
        move_path(&dir.join("OauthToken.php"), &dir.join("OAuthToken.php")).unwrap();
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, ["OAuthToken.php"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_second_duplicate_gets_a_name_of_its_own() {
        let dir = scratch("dup");
        std::fs::write(dir.join("foo.rs"), "").unwrap();
        std::fs::write(dir.join("foo copy.rs"), "").unwrap();
        assert_eq!(duplicate_name(&dir.join("foo.rs")), "foo copy 2.rs");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_naming() {
        assert_eq!(duplicate_name(Path::new("/a/foo.rs")), "foo copy.rs");
        assert_eq!(duplicate_name(Path::new("/a/Makefile")), "Makefile copy");
    }
}
