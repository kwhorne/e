//! Moving, duplicating and deleting lines, at the end of a file without a
//! final newline and with several carets.

use floem_editor_core::buffer::rope_text::RopeText;
use floem_editor_core::buffer::Buffer;
use floem_editor_core::command::EditCommand;
use floem_editor_core::cursor::{Cursor, CursorMode};
use floem_editor_core::editor::{Action, EditConf};
use floem_editor_core::register::{Clipboard, Register};
use floem_editor_core::selection::{SelRegion, Selection};

struct NoClipboard;
impl Clipboard for NoClipboard {
    fn get_string(&mut self) -> Option<String> {
        None
    }
    fn put_string(&mut self, _: impl AsRef<str>) {}
}

/// The text after `cmd` with a caret at each of `carets`, and the carets.
fn run(text: &str, carets: &[usize], cmd: EditCommand) -> (String, Vec<usize>) {
    let mut buffer = Buffer::new(text);
    let mut selection = Selection::new();
    for &at in carets {
        selection.add_region(SelRegion::caret(at));
    }
    let mut cursor = Cursor::new(CursorMode::Insert(selection), None, None);
    Action::do_edit(
        &mut cursor,
        &mut buffer,
        &cmd,
        &mut NoClipboard,
        &mut Register::default(),
        EditConf {
            comment_token: "//",
            modal: false,
            smart_tab: false,
            keep_indent: true,
            auto_indent: true,
        },
    );
    let CursorMode::Insert(selection) = &cursor.mode else {
        panic!("still inserting");
    };
    let carets = selection.regions().iter().map(|r| r.end).collect();
    (buffer.text().to_string(), carets)
}

#[test]
fn lines_change_places_at_the_end_without_a_newline() {
    use EditCommand::{MoveLineDown, MoveLineUp};
    assert_eq!(run("a\nb", &[2], MoveLineUp), ("b\na".into(), vec![0]));
    assert_eq!(run("a\nb", &[0], MoveLineDown), ("b\na".into(), vec![2]));
    assert_eq!(run("\nb", &[1], MoveLineUp), ("b\n".into(), vec![0]));
    assert_eq!(
        run("a\r\nbc", &[1], MoveLineDown),
        ("bc\r\na".into(), vec![5])
    );
    // With the newline, as before.
    assert_eq!(run("a\nb\n", &[2], MoveLineUp), ("b\na\n".into(), vec![0]));
    assert_eq!(
        run("a\nb\n", &[0], MoveLineDown),
        ("b\na\n".into(), vec![2])
    );
}

#[test]
fn a_duplicate_of_the_last_line_is_a_line_of_its_own() {
    for cmd in [EditCommand::DuplicateLineDown, EditCommand::DuplicateLineUp] {
        assert_eq!(run("a\nb", &[2], cmd.clone()).0, "a\nb\nb");
        assert_eq!(run("b", &[0], cmd.clone()).0, "b\nb");
        assert_eq!(run("a\nb\n", &[2], cmd).0, "a\nb\nb\n");
    }
}

#[test]
fn only_the_lines_with_a_caret_are_deleted() {
    use EditCommand::DeleteLine;
    assert_eq!(run("a\nb\nc\nd\n", &[0, 4], DeleteLine).0, "b\nd\n");
    assert_eq!(run("a\nb\nc\nd\n", &[2, 4], DeleteLine).0, "a\nd\n");
    assert_eq!(run("ab\nc\n", &[0, 2], DeleteLine).0, "c\n");
}
