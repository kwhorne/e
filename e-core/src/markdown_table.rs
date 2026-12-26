//! Lining up a Markdown table's source: the pipes under one another, each cell
//! on its column's side, short rows filled in. Only the spacing changes — the
//! table reads the same, or it is left alone.

use std::ops::Range;

use pulldown_cmark::{Alignment, Event, Options, Parser, Tag};
use unicode_width::UnicodeWidthStr;

/// A table's new text, what it replaces, and where the caret goes in the
/// document, in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formatted {
    pub range: Range<usize>,
    pub text: String,
    pub caret: usize,
}

/// Line up the table around byte `caret` of `text`; the caret stays at the same
/// place in its cell. `None` if there is no table there.
pub fn format_table(text: &str, caret: usize) -> Option<Formatted> {
    let (range, align) = table_at(text, caret)?;
    let rows: Vec<Row> = lines(text, range.clone())
        .enumerate()
        .map(|(i, line)| {
            // The table starts after the `- ` or `> ` it is in, on its first line.
            let prefix = if i == 0 {
                range.start - line.start
            } else {
                let source = &text[line.clone()];
                source.len() - source.trim_start_matches([' ', '\t', '>']).len()
            };
            Row {
                prefix: line.start..line.start + prefix,
                cells: split_cells(text, line.start + prefix..line.end),
                line,
            }
        })
        .collect();

    // The second row is the `---` one, drawn to fit rather than measured.
    let columns = align.len().max(rows.iter().map(|r| r.cells.len()).max()?);
    let mut widths = vec![3; columns];
    for (i, row) in rows.iter().enumerate() {
        for (cell, width) in row.cells.iter().zip(&mut widths) {
            if i != 1 {
                *width = (*width).max(text[cell.clone()].width());
            }
        }
    }

    let start = rows.first()?.line.start;
    let first_prefix = &text[rows[0].prefix.clone()];
    let mut out = String::new();
    let mut new_caret = None;
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let row_start = start + out.len();
        let prefix = &text[row.prefix.clone()];
        // Rows indented each their own way start where the first one does.
        let blank = |s: &str| s.trim().is_empty();
        out.push_str(if blank(prefix) && blank(first_prefix) {
            first_prefix
        } else {
            prefix
        });
        out.push('|');
        let in_row = (row.line.start..=row.line.end).contains(&caret);
        for (col, width) in widths
            .iter()
            .enumerate()
            .take(align.len().max(row.cells.len()))
        {
            let align = align.get(col).copied().unwrap_or(Alignment::None);
            let cell = row.cells.get(col).cloned();
            let (left, content, right) = if i == 1 {
                (0, rule(align, *width), 0)
            } else {
                let content = cell.clone().map_or("", |c| &text[c]);
                let room = width - content.width();
                let left = match align {
                    Alignment::None | Alignment::Left => 0,
                    Alignment::Center => room / 2,
                    Alignment::Right => room,
                };
                (left, content.to_string(), room - left)
            };
            out.push(' ');
            out.push_str(&" ".repeat(left));
            // The last cell that starts at or before the caret has it.
            if let Some(cell) = cell.filter(|c| in_row && (col == 0 || c.start <= caret)) {
                let into = caret.saturating_sub(cell.start).min(cell.len());
                new_caret = Some(start + out.len() + into.min(content.len()));
            }
            out.push_str(&content);
            out.push_str(&" ".repeat(right));
            out.push_str(" |");
        }
        if in_row {
            new_caret = new_caret.or(Some(row_start));
        }
        if text[row.line.clone()].ends_with('\r') {
            out.push('\r');
        }
    }

    let range = start..rows.last()?.line.end;
    let whole = format!("{}{out}{}", &text[..range.start], &text[range.end..]);
    if !reads_the_same(text, &whole) {
        return None;
    }
    Some(Formatted {
        range,
        text: out,
        caret: new_caret.unwrap_or(caret),
    })
}

struct Row {
    /// The whole line, without its line break.
    line: Range<usize>,
    /// The indent and quote marks before the row.
    prefix: Range<usize>,
    /// Each cell's text, without the space around it.
    cells: Vec<Range<usize>>,
}

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_GFM
}

/// The table on the caret's line: the bytes it is written in, from its first
/// pipe or cell to the end of its last row.
fn table_at(text: &str, caret: usize) -> Option<(Range<usize>, Vec<Alignment>)> {
    Parser::new_ext(text, options())
        .into_offset_iter()
        .find_map(|(event, range)| {
            let Event::Start(Tag::Table(align)) = event else {
                return None;
            };
            let end = range.start + text[range.clone()].trim_end().len();
            let line_start = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
            let line_end = text[end..].find('\n').map_or(text.len(), |i| end + i);
            (line_start..=line_end)
                .contains(&caret)
                .then_some((range.start..line_end, align))
        })
}

/// The lines `range` is on, without their line breaks.
fn lines(text: &str, range: Range<usize>) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut at = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    text[at..range.end].split('\n').map(move |line| {
        let start = at;
        at += line.len() + 1;
        start..start + line.len()
    })
}

/// The cells between the pipes of a row; `\|` is not one of them, in code
/// either.
fn split_cells(text: &str, row: Range<usize>) -> Vec<Range<usize>> {
    let trim = |cell: Range<usize>| {
        let source = &text[cell.clone()];
        let start = cell.end - source.trim_start().len();
        let end = cell.start + source.trim_end().len();
        start.min(end.max(cell.start))..end.max(cell.start)
    };
    let row = trim(row);
    let mut cells = Vec::new();
    let mut start = row.start;
    for (i, _) in text[row.clone()].match_indices('|') {
        let at = row.start + i;
        if at > row.start && text.as_bytes()[at - 1] == b'\\' {
            continue;
        }
        // The pipe a row opens with has no cell before it.
        if at > row.start {
            cells.push(trim(start..at));
        }
        start = at + 1;
    }
    // Nor has the one it ends with a cell after it.
    if start < row.end {
        cells.push(trim(start..row.end));
    }
    cells
}

/// `---`, `:--`, `:-:` or `--:`, `width` wide.
fn rule(align: Alignment, width: usize) -> String {
    let (left, right) = match align {
        Alignment::None => ("", ""),
        Alignment::Left => (":", ""),
        Alignment::Center => (":", ":"),
        Alignment::Right => ("", ":"),
    };
    let dashes = width - left.len() - right.len();
    format!("{left}{}{right}", "-".repeat(dashes))
}

fn reads_the_same(a: &str, b: &str) -> bool {
    Parser::new_ext(a, options()).eq(Parser::new_ext(b, options()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Format the table around the `^` in `source`, with the caret put back.
    fn format(source: &str) -> Option<String> {
        let caret = source.find('^').unwrap();
        let text = source.replacen('^', "", 1);
        let new = format_table(&text, caret)?;
        let mut out = text.clone();
        out.replace_range(new.range, &new.text);
        // Once is enough.
        let again = format_table(&out, new.caret).unwrap();
        assert_eq!(out[again.range.clone()], again.text);
        assert_eq!(again.caret, new.caret);
        out.insert(new.caret, '^');
        Some(out)
    }

    #[test]
    fn pipes_line_up_and_cells_take_their_side() {
        assert_eq!(
            format("x\n\n|Name|Qty|Mid|\n|:-|-:|:-:|\n|Ap^ple|1|a|\n|Fig|1200|abcde|\n\ny\n")
                .unwrap(),
            "x\n\n\
             | Name  |  Qty |  Mid  |\n\
             | :---- | ---: | :---: |\n\
             | Ap^ple |    1 |   a   |\n\
             | Fig   | 1200 | abcde |\n\ny\n"
        );
    }

    #[test]
    fn no_text_is_lost() {
        // Short rows are filled in, long ones kept, outer pipes added.
        assert_eq!(
            format("a | b\n--- | ---\n1\n1 | 2 | 3^\n").unwrap(),
            "| a   | b   |\n| --- | --- |\n| 1   |     |\n| 1   | 2   | 3^   |\n"
        );
        // Escaped pipes, code, and letters wider than others.
        assert_eq!(
            format("| a^ | b |\n|---|---|\n| x \\| y | `p \\| q` |\n| 日本 | æøå |\n").unwrap(),
            "| a^      | b        |\n\
             | ------ | -------- |\n\
             | x \\| y | `p \\| q` |\n\
             | 日本   | æøå      |\n"
        );
    }

    #[test]
    fn tables_in_quotes_and_lists_stay_in_them() {
        assert_eq!(
            format("> | a | b |\n> |---|---|\n> | long | ^ |\n").unwrap(),
            "> | a    | b   |\n> | ---- | --- |\n> | long | ^    |\n"
        );
        assert_eq!(
            format("- | a | b |\n  |---|---|\n  | long^ | 1 |\n- c\n").unwrap(),
            "- | a    | b   |\n  | ---- | --- |\n  | long^ | 1   |\n- c\n"
        );
        assert_eq!(
            format("| a |\n  |---|\n | ^b |\n").unwrap(),
            "| a   |\n| --- |\n| ^b   |\n"
        );
    }

    #[test]
    fn the_caret_stays_in_its_cell() {
        let table = "|a|long one|\n|-|-|\n|1||\n";
        let formatted = "| a   | long one |\n| --- | -------- |\n| 1   |          |\n";
        for (i, _) in table.char_indices() {
            let new = format_table(table, i).unwrap();
            let mut out = table.to_string();
            out.replace_range(new.range, &new.text);
            assert_eq!(out, formatted);
            let line = |s: &str, at: usize| s[..at].matches('\n').count();
            assert_eq!(line(&out, new.caret), line(table, i), "{i}");
        }
        assert_eq!(
            format("|a|long^ one|\n|-|-|\n|1||\n").unwrap(),
            "| a   | long^ one |\n| --- | -------- |\n| 1   |          |\n"
        );
    }

    #[test]
    fn only_a_table_is_touched() {
        for source in [
            "te^xt\n\n| a |\n|---|\n",
            "| a |\n|---|\n\nte^xt\n",
            "```\n| a |\n|---|\n| ^b |\n```\n",
            "| no^ | table |\n",
            "^",
        ] {
            assert_eq!(format(source), None, "{source:?}");
        }
        // The one the caret is in, of two.
        assert_eq!(
            format("|a|\n|-|\n\n|b|\n|-|^\n").unwrap(),
            "|a|\n|-|\n\n| b   |\n| -^-- |\n"
        );
    }
}
