//! Writing Markdown: the editor keeps lists going, toggles emphasis and
//! checkboxes, and makes links — the small things that make a Markdown editor
//! feel like one. The rules are pure functions on lines and selections, tested
//! below; `AppState` applies them to the active buffer.

use std::ops::Range;

use floem::reactive::{SignalGet, SignalUpdate};
use floem::views::editor::core::cursor::{Cursor, CursorMode};
use floem::views::editor::core::editor::EditType;
use floem::views::editor::core::selection::Selection;
use floem::views::editor::text::Document;

use e_core::language::Language;

use crate::state::AppState;

/// What Enter does at the end of a list or quote line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Continuation {
    /// Start the next item: insert a newline and this prefix.
    Next(String),
    /// The item was empty: end the list by clearing the marker (`len` bytes
    /// from the start of the line) instead of adding another.
    End { marker_len: usize },
}

/// What a line starts with, if it is a list item, a task or a quote: how many
/// bytes of it, the prefix for the next one, and whether nothing comes after.
fn list_prefix(line: &str) -> Option<(usize, String, bool)> {
    let (next, rest) = next_prefix(line)?;
    Some((line.len() - rest.len(), next, rest.trim().is_empty()))
}

/// The prefix for the item after `line`, and what `line` has after its own.
fn next_prefix(line: &str) -> Option<(String, &str)> {
    let indent_len = line.len() - line.trim_start().len();
    let (indent, rest) = line.split_at(indent_len);
    // Quote: `> `
    if let Some(after) = rest.strip_prefix("> ") {
        return Some((format!("{indent}> "), after));
    }
    if rest == ">" {
        return Some((format!("{indent}> "), ""));
    }
    // Task or bullet: `- [ ] `, `- [x] `, `- `, `* `, `+ `
    for bullet in ['-', '*', '+'] {
        let Some(after) = rest.strip_prefix(bullet).and_then(|r| r.strip_prefix(' ')) else {
            continue;
        };
        if let Some(task_rest) = after
            .strip_prefix("[ ] ")
            .or_else(|| after.strip_prefix("[x] "))
            .or_else(|| after.strip_prefix("[X] "))
            .or_else(|| {
                if after == "[ ]" || after == "[x]" || after == "[X]" {
                    Some("")
                } else {
                    None
                }
            })
        {
            return Some((format!("{indent}{bullet} [ ] "), task_rest));
        }
        return Some((format!("{indent}{bullet} "), after));
    }
    // Ordered: `1. ` or `1) `
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() {
        let after_digits = &rest[digits.len()..];
        for sep in ['.', ')'] {
            if let Some(after) = after_digits
                .strip_prefix(sep)
                .and_then(|r| r.strip_prefix(' '))
            {
                let n: u64 = digits.parse().unwrap_or(0);
                return Some((format!("{indent}{}{sep} ", n + 1), after));
            }
        }
    }
    None
}

/// Enter on `line` (the caret is at its end): continue the list, end it, or
/// `None` for a plain newline.
pub fn continue_list(line: &str) -> Option<Continuation> {
    let (_, prefix, empty) = list_prefix(line)?;
    if empty {
        // The marker as written on this line, not the next one's.
        let indent_len = line.len() - line.trim_start().len();
        Some(Continuation::End {
            marker_len: line.len().max(indent_len),
        })
    } else {
        Some(Continuation::Next(prefix))
    }
}

/// Enter at byte `at` of `line`, inside an item, task or quote: what comes after
/// moves to one of its own. `None` for a plain newline: the caret is in the
/// marker, or nothing comes after it.
pub fn split_item(line: &str, at: usize) -> Option<Replacement> {
    let (written, next, _) = list_prefix(line)?;
    if at < written || line[at..].trim().is_empty() {
        return None;
    }
    // The space it is split at is on neither line.
    let start = line[written..at].trim_end().len() + written;
    let end = line.len() - line[at..].trim_start().len();
    if start == written && next.ends_with("[ ] ") {
        // All of a task moves down, ticked or not: the new one is above it.
        let above = format!("{next}\n{}", &line[..written]);
        return Some(Replacement {
            range: 0..end,
            select: above.len()..above.len(),
            text: above,
        });
    }
    let text = format!("\n{next}");
    Some(Replacement {
        range: start..end,
        select: text.len()..text.len(),
        text,
    })
}

/// Whether Enter at `offset`, in a line `continue_list` or `split_item` would
/// carry on, is a plain newline after all: `- x` in a fenced code block is code. A
/// `> ` still continues where the fence itself is quoted.
fn is_code_line(text: &str, offset: usize) -> bool {
    let line_at = |at: usize| text[..at].rfind('\n').map_or(0, |i| i + 1);
    let quoted = |start: usize| {
        text[start..]
            .trim_start_matches([' ', '\t'])
            .starts_with('>')
    };
    e_core::markdown::fence_at(text, offset)
        .is_some_and(|fence| !(quoted(line_at(fence)) && quoted(line_at(offset))))
}

/// A change to the text: what replaces which bytes, and the caret or selection
/// after it, relative to the replacement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacement {
    pub range: Range<usize>,
    pub text: String,
    pub select: Range<usize>,
}

/// Wrap the bytes `sel` of `text` in `marker` … `marker`, or unwrap them when
/// they already are — with the markers inside the selection or, as after
/// wrapping, just outside it.
pub fn toggle_wrap(text: &str, sel: Range<usize>, marker: &str) -> Replacement {
    let m = marker.len();
    // `**` is bold and not two italics; `***` is both.
    let is_marked = |run: usize| if m == 1 { run % 2 == 1 } else { run >= m };
    let mark = marker.as_bytes()[0];
    let leading = |s: &str| s.bytes().take_while(|b| *b == mark).count();
    let trailing = |s: &str| s.bytes().rev().take_while(|b| *b == mark).count();

    let selected = &text[sel.clone()];
    let inside = leading(selected)
        .min(trailing(selected))
        .min(selected.len() / 2);
    if is_marked(inside) {
        let inner = &selected[m..selected.len() - m];
        return Replacement {
            range: sel.clone(),
            text: inner.to_string(),
            select: 0..inner.len(),
        };
    }
    let outside = trailing(&text[..sel.start]).min(leading(&text[sel.end..]));
    if is_marked(outside) {
        return Replacement {
            range: sel.start - m..sel.end + m,
            text: selected.to_string(),
            select: 0..selected.len(),
        };
    }
    Replacement {
        range: sel.clone(),
        text: format!("{marker}{selected}{marker}"),
        select: m..m + selected.len(),
    }
}

/// `- [ ] x` ↔ `- [x] x`; a plain bullet gets a box; a plain line becomes a task.
pub fn toggle_task(line: &str) -> String {
    let indent_len = line.len() - line.trim_start().len();
    let (indent, rest) = line.split_at(indent_len);
    for bullet in ['-', '*', '+'] {
        if let Some(after) = rest.strip_prefix(bullet).and_then(|r| r.strip_prefix(' ')) {
            if let Some(r) = after.strip_prefix("[ ] ") {
                return format!("{indent}{bullet} [x] {r}");
            }
            if let Some(r) = after
                .strip_prefix("[x] ")
                .or_else(|| after.strip_prefix("[X] "))
            {
                return format!("{indent}{bullet} [ ] {r}");
            }
            return format!("{indent}{bullet} [ ] {after}");
        }
    }
    format!("{indent}- [ ] {rest}")
}

/// What to write at byte `at` of `now` to tick or clear the task box there, if
/// its line still reads as in `drawn`, the text its box was drawn from. (Not
/// if the text has moved since: that would write into something else.)
pub fn flip_mark(drawn: &str, now: &str, at: usize) -> Option<&'static str> {
    // The line, without the mark.
    fn around(text: &str, at: usize) -> Option<(&str, &str)> {
        let (before, after) = (text.get(..at)?, text.get(at + 1..)?);
        Some((
            before.rsplit('\n').next().unwrap_or(before),
            after.split('\n').next().unwrap_or(after),
        ))
    }
    if around(drawn, at)? != around(now, at)? {
        return None;
    }
    match now.as_bytes()[at] {
        b'x' | b'X' => Some(" "),
        b' ' | b'\t' => Some("x"),
        _ => None,
    }
}

/// A link from the selection and (when it looks like one) the clipboard URL:
/// the replacement and the caret's range inside it — on the URL when there is
/// none to fill in, after the link otherwise.
pub fn make_link(selected: &str, clipboard: Option<&str>) -> (String, usize, usize) {
    let url = clipboard
        .map(str::trim)
        .filter(|c| {
            c.starts_with("http://") || c.starts_with("https://") || c.starts_with("mailto:")
        })
        .unwrap_or("");
    let text = if selected.is_empty() {
        "link text"
    } else {
        selected
    };
    let out = format!("[{text}]({url})");
    if url.is_empty() {
        let at = 1 + text.len() + 2; // inside the ()
        (out, at, at)
    } else if selected.is_empty() {
        (out, 1, 1 + text.len())
    } else {
        let end = out.len();
        (out, end, end)
    }
}

impl AppState {
    fn markdown_buffer(&self) -> Option<crate::state::Buffer> {
        let buf = self.active_buffer()?;
        (buf.file.language == Language::Markdown).then_some(buf)
    }

    /// Enter in a Markdown buffer: continue or end a list. `false` leaves the
    /// newline to the editor.
    pub fn markdown_newline(&self) -> bool {
        let Some(buf) = self.markdown_buffer() else {
            return false;
        };
        let Some(editor) = buf.editor.get_untracked() else {
            return false;
        };
        let cursor = editor.cursor.get_untracked();
        let CursorMode::Insert(sel) = cursor.mode.clone() else {
            return false;
        };
        let regions = sel.regions();
        if regions.len() != 1 || regions[0].min() != regions[0].max() {
            return false;
        }
        let off = regions[0].min();
        let text = buf.doc.text().to_string();
        let line_start = text[..off].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let line_end = text[off..]
            .find('\n')
            .map(|i| off + i)
            .unwrap_or(text.len());
        let line = &text[line_start..line_end];
        if off != line_end {
            let Some(split) = split_item(line, off - line_start) else {
                return false;
            };
            if is_code_line(&text, off) {
                return false;
            }
            let at = line_start + split.range.start;
            let mut it = std::iter::once((
                Selection::region(at, line_start + split.range.end),
                split.text.as_str(),
            ));
            buf.doc.edit(&mut it, EditType::InsertNewline);
            editor.cursor.set(Cursor::new(
                CursorMode::Insert(Selection::caret(at + split.select.start)),
                None,
                None,
            ));
            return true;
        }
        let continuation = continue_list(line);
        // Asked second: it reads the document, and most lines aren't lists.
        if continuation.is_some() && is_code_line(&text, off) {
            return false;
        }
        match continuation {
            Some(Continuation::Next(prefix)) => {
                let insert = format!("\n{prefix}");
                let mut it = std::iter::once((Selection::caret(off), insert.as_str()));
                buf.doc.edit(&mut it, EditType::InsertNewline);
                let at = off + insert.len();
                editor.cursor.set(Cursor::new(
                    CursorMode::Insert(Selection::caret(at)),
                    None,
                    None,
                ));
                true
            }
            Some(Continuation::End { marker_len }) => {
                let indent_len = line.len() - line.trim_start().len();
                let indent = line[..indent_len].to_string();
                let mut it = std::iter::once((
                    Selection::region(line_start, line_start + marker_len),
                    indent.as_str(),
                ));
                buf.doc.edit(&mut it, EditType::Delete);
                editor.cursor.set(Cursor::new(
                    CursorMode::Insert(Selection::caret(line_start + indent.len())),
                    None,
                    None,
                ));
                true
            }
            None => false,
        }
    }

    /// Make the change `f` works out from the text and the selection in it (an
    /// empty one at the caret), and place the caret or selection it asks for.
    fn markdown_replace(&self, f: impl FnOnce(&str, Range<usize>) -> Replacement) {
        let Some(buf) = self.markdown_buffer() else {
            return;
        };
        let Some(editor) = buf.editor.get_untracked() else {
            return;
        };
        let cursor = editor.cursor.get_untracked();
        let CursorMode::Insert(sel) = cursor.mode.clone() else {
            return;
        };
        let regions = sel.regions();
        if regions.len() != 1 {
            return;
        }
        let (s, e) = (regions[0].min(), regions[0].max());
        let text = buf.doc.text().to_string();
        let new = f(&text, s..e);
        let at = new.range.start;
        let mut it = std::iter::once((Selection::region(at, new.range.end), new.text.as_str()));
        buf.doc.edit(&mut it, EditType::InsertChars);
        let mode = if new.select.is_empty() {
            CursorMode::Insert(Selection::caret(at + new.select.start))
        } else {
            CursorMode::Insert(Selection::region(
                at + new.select.start,
                at + new.select.end,
            ))
        };
        editor.cursor.set(Cursor::new(mode, None, None));
    }

    pub fn markdown_bold(&self) {
        self.markdown_replace(|text, sel| toggle_wrap(text, sel, "**"));
    }

    pub fn markdown_italic(&self) {
        self.markdown_replace(|text, sel| toggle_wrap(text, sel, "_"));
    }

    pub fn markdown_code(&self) {
        self.markdown_replace(|text, sel| toggle_wrap(text, sel, "`"));
    }

    pub fn markdown_link(&self) {
        let clipboard = floem::Clipboard::get_contents().ok();
        self.markdown_replace(move |text, sel| {
            let (link, start, end) = make_link(&text[sel.clone()], clipboard.as_deref());
            Replacement {
                range: sel,
                text: link,
                select: start..end,
            }
        });
    }

    /// Line up the table the caret is in, as one step to undo.
    pub fn markdown_format_table(&self) {
        let Some(buf) = self.markdown_buffer() else {
            Self::notify("Format Table works on Markdown files");
            return;
        };
        let Some(editor) = buf.editor.get_untracked() else {
            return;
        };
        let text = buf.doc.text().to_string();
        let caret = editor.cursor.get_untracked().offset();
        let Some(new) = e_core::markdown_table::format_table(&text, caret) else {
            Self::notify("Put the caret in a table to format it");
            return;
        };
        if text[new.range.clone()] == new.text {
            return;
        }
        let mut it = std::iter::once((
            Selection::region(new.range.start, new.range.end),
            new.text.as_str(),
        ));
        buf.doc.edit(&mut it, EditType::Other);
        editor.cursor.set(Cursor::new(
            CursorMode::Insert(Selection::caret(new.caret)),
            None,
            None,
        ));
    }

    /// Tick or clear the task box whose mark is at byte `at` of the active
    /// Markdown file, as clicked in a preview of `drawn`. The caret stays.
    pub fn markdown_flip_task(&self, drawn: &str, at: usize) {
        let Some(buf) = self.markdown_buffer() else {
            return;
        };
        let text = buf.doc.text().to_string();
        let Some(mark) = flip_mark(drawn, &text, at) else {
            return;
        };
        let mut it = std::iter::once((Selection::region(at, at + 1), mark));
        buf.doc.edit(&mut it, EditType::Other);
    }

    /// Toggle the task box on the caret's line.
    pub fn markdown_toggle_task(&self) {
        let Some(buf) = self.markdown_buffer() else {
            return;
        };
        let Some(editor) = buf.editor.get_untracked() else {
            return;
        };
        let off = editor.cursor.get_untracked().offset();
        let text = buf.doc.text().to_string();
        let line_start = text[..off].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let line_end = text[off..]
            .find('\n')
            .map(|i| off + i)
            .unwrap_or(text.len());
        let line = &text[line_start..line_end];
        let new_line = toggle_task(line);
        let delta = new_line.len() as isize - line.len() as isize;
        let mut it = std::iter::once((Selection::region(line_start, line_end), new_line.as_str()));
        buf.doc.edit(&mut it, EditType::InsertChars);
        let at = ((off as isize) + delta).max(line_start as isize) as usize;
        editor.cursor.set(Cursor::new(
            CursorMode::Insert(Selection::caret(at)),
            None,
            None,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_inside_an_item_splits_it() {
        // `^` is the caret, before and after.
        let split = |source: &str| -> Option<String> {
            let at = source.find('^').unwrap();
            let line = source.replacen('^', "", 1);
            let new = split_item(&line, at)?;
            let caret = new.range.start + new.select.start;
            let mut out = line;
            out.replace_range(new.range, &new.text);
            out.insert(caret, '^');
            Some(out)
        };
        for (before, after) in [
            ("- one^ two", "- one\n- ^two"),
            ("- one ^two", "- one\n- ^two"),
            ("  * æ^øå", "  * æ\n  * ^øå"),
            ("9. one^ two", "9. one\n10. ^two"),
            ("3) a^b", "3) a\n4) ^b"),
            ("> one^ two", "> one\n> ^two"),
            ("- [x] one^ two", "- [x] one\n- [ ] ^two"),
            // At its start the item moves down, its box as it was.
            ("- ^one", "- \n- ^one"),
            ("- [x] ^one", "- [ ] \n- [x] ^one"),
        ] {
            assert_eq!(split(before).as_deref(), Some(after), "{before}");
        }
        for plain in [
            "-^ one",
            "^- one",
            "- [^x] one",
            "1^. one",
            "some^ text",
            "- one^ ",
        ] {
            assert_eq!(split(plain), None, "{plain}");
        }
    }

    #[test]
    fn a_clicked_box_flips_only_the_mark_it_was_drawn_from() {
        let drawn = "- [ ] å\n- [x] b\n> 1. [X] c";
        let at = |mark: &str| drawn.find(mark).unwrap() + 1;
        assert_eq!(flip_mark(drawn, drawn, at("[ ]")), Some("x"));
        assert_eq!(flip_mark(drawn, drawn, at("[x]")), Some(" "));
        assert_eq!(flip_mark(drawn, drawn, at("[X]")), Some(" "));
        // Ticked already, with the preview yet to show it; and another line
        // changed without moving this one.
        assert_eq!(flip_mark(drawn, "- [x] å\n", at("[ ]")), Some(" "));
        assert_eq!(flip_mark(drawn, "- [x] å\n- [x] b", at("[x]")), Some(" "));
        // The text has moved, or gone.
        assert_eq!(flip_mark(drawn, &format!("æ\n{drawn}"), at("[x]")), None);
        assert_eq!(flip_mark(drawn, "- [ ] å\n- [x] other", at("[x]")), None);
        assert_eq!(flip_mark(drawn, "", at("[ ]")), None);
    }

    #[test]
    fn lists_continue_and_end() {
        assert_eq!(
            continue_list("- one"),
            Some(Continuation::Next("- ".into()))
        );
        assert_eq!(
            continue_list("  * two"),
            Some(Continuation::Next("  * ".into()))
        );
        assert_eq!(
            continue_list("3. three"),
            Some(Continuation::Next("4. ".into()))
        );
        assert_eq!(
            continue_list("1) x"),
            Some(Continuation::Next("2) ".into()))
        );
        assert_eq!(
            continue_list("- [x] done"),
            Some(Continuation::Next("- [ ] ".into()))
        );
        assert_eq!(
            continue_list("- [ ] todo"),
            Some(Continuation::Next("- [ ] ".into()))
        );
        assert_eq!(
            continue_list("> quoted"),
            Some(Continuation::Next("> ".into()))
        );
        assert_eq!(
            continue_list("- "),
            Some(Continuation::End { marker_len: 2 })
        );
        assert_eq!(
            continue_list("  2. "),
            Some(Continuation::End { marker_len: 5 })
        );
        assert_eq!(
            continue_list("- [ ] "),
            Some(Continuation::End { marker_len: 6 })
        );
        assert_eq!(continue_list("plain text"), None);
        assert_eq!(continue_list("-not a list"), None);
        assert_eq!(continue_list("2024 was a year"), None);
    }

    #[test]
    fn enter_in_a_code_block_is_a_plain_newline() {
        let code = |text: &str| is_code_line(text, text.len());
        assert!(code("```yaml\n- x"));
        assert!(code("- item\n\n  ~~~\n  - x"));
        assert!(code("```sh\n> x"));
        assert!(code("- ```php"));
        assert!(!code("- x"));
        assert!(!code("```\n- x\n```\n\n- y"));
        // The fence is in the quote, and so is its next line.
        assert!(!code("> ```\n> - x"));
        // The block after the caret's line doesn't count.
        assert!(!is_code_line("- x\n\n```\ncode\n```\n", 3));
    }

    /// Toggle `marker` on the part of `marked` between the two `|` (or at the
    /// one), and show the result the same way.
    fn toggled(marked: &str, marker: &str) -> String {
        let start = marked.find('|').unwrap();
        let mut text = marked.replacen('|', "", 1);
        let end = text.find('|').unwrap_or(start);
        text = text.replace('|', "");
        let new = toggle_wrap(&text, start..end, marker);
        let at = new.range.start;
        text.replace_range(new.range, &new.text);
        if !new.select.is_empty() {
            text.insert(at + new.select.end, '|');
        }
        text.insert(at + new.select.start, '|');
        text
    }

    #[test]
    fn wrapping_toggles() {
        for marker in ["**", "_", "`"] {
            let wrapped = format!("en {marker}|blå|{marker} bil");
            assert_eq!(toggled("en |blå| bil", marker), wrapped);
            assert_eq!(toggled(&wrapped, marker), "en |blå| bil");
            // With nothing selected: between the markers, and back.
            let empty = format!("a {marker}|{marker} b");
            assert_eq!(toggled("a | b", marker), empty);
            assert_eq!(toggled(&empty, marker), "a | b");
        }
        // The markers are part of the selection.
        assert_eq!(toggled("|**word**|", "**"), "|word|");
        assert_eq!(toggled("|_word_|", "_"), "|word|");
        assert_eq!(toggled("|`|", "`"), "`|`|`");
    }

    #[test]
    fn bold_is_not_italic_twice() {
        assert_eq!(toggled("__|word|__", "_"), "___|word|___");
        assert_eq!(toggled("___|word|___", "_"), "__|word|__");
        assert_eq!(toggled("|__word__|", "_"), "_|__word__|_");
        assert_eq!(toggled("*|word|*", "**"), "***|word|***");
        assert_eq!(toggled("***|word|***", "**"), "*|word|*");
        // Two words that are bold on their own.
        assert_eq!(toggled("**a|b**", "**"), "**a**|**b**");
    }

    #[test]
    fn tasks_toggle() {
        assert_eq!(toggle_task("- [ ] buy milk"), "- [x] buy milk");
        assert_eq!(toggle_task("- [x] buy milk"), "- [ ] buy milk");
        assert_eq!(toggle_task("  * item"), "  * [ ] item");
        assert_eq!(toggle_task("plain"), "- [ ] plain");
    }

    #[test]
    fn links_use_the_clipboard_when_it_is_a_url() {
        assert_eq!(
            make_link("docs", Some("https://e.dev/docs")),
            ("[docs](https://e.dev/docs)".into(), 26, 26)
        );
        assert_eq!(
            make_link("docs", Some("not a url")),
            ("[docs]()".into(), 7, 7)
        );
        assert_eq!(
            make_link("", Some("https://x.y")),
            ("[link text](https://x.y)".into(), 1, 10)
        );
    }
}
