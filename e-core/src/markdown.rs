//! A small Markdown parser that turns text into a flat list of renderable
//! blocks. Used by the GUI's preview and by panels that show Markdown.
//!
//! Tables, task lists and strikethrough are on (GitHub's dialect, which is what
//! READMEs are written in); ordered lists carry their numbers, links their
//! targets, and images their source, so the renderer can draw all of it. Quotes
//! and table cells hold blocks of their own: a list or an image inside one
//! stays inside it. `parse_placed` also says which source lines each block is
//! from, so a preview can scroll with the text.

use std::ops::Range;

use pulldown_cmark::{Alignment, BlockQuoteKind, CodeBlockKind, Event, Options, Parser};
use pulldown_cmark::{Tag, TagEnd};

use crate::language::Language;

/// An inline run of text with style flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: bool,
    pub strike: bool,
    /// The link's target, for spans inside a link.
    pub href: Option<String>,
}

/// What a GitHub callout (`> [!NOTE]`) is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Callout {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl Callout {
    pub fn title(self) -> &'static str {
        match self {
            Callout::Note => "Note",
            Callout::Tip => "Tip",
            Callout::Important => "Important",
            Callout::Warning => "Warning",
            Callout::Caution => "Caution",
        }
    }
}

impl From<BlockQuoteKind> for Callout {
    fn from(kind: BlockQuoteKind) -> Self {
        match kind {
            BlockQuoteKind::Note => Callout::Note,
            BlockQuoteKind::Tip => Callout::Tip,
            BlockQuoteKind::Important => Callout::Important,
            BlockQuoteKind::Warning => Callout::Warning,
            BlockQuoteKind::Caution => Callout::Caution,
        }
    }
}

/// How a table column is aligned (`:--`, `:-:`, `--:`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColumnAlign {
    #[default]
    Left,
    Center,
    Right,
}

impl From<Alignment> for ColumnAlign {
    fn from(a: Alignment) -> Self {
        match a {
            Alignment::None | Alignment::Left => ColumnAlign::Left,
            Alignment::Center => ColumnAlign::Center,
            Alignment::Right => ColumnAlign::Right,
        }
    }
}

/// A task item's box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Task {
    pub checked: bool,
    /// Where the mark between the brackets is in the source, in bytes.
    pub at: usize,
}

/// A table cell: paragraphs and images, or nothing.
pub type Cell = Vec<Block>;

/// A renderable block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading(u8, Vec<Span>),
    Paragraph(Vec<Span>),
    /// A quote, or a callout when it opens with `[!NOTE]` or one of its kin.
    Quote {
        callout: Option<Callout>,
        blocks: Vec<Block>,
    },
    ListItem {
        depth: usize,
        /// The item's number in an ordered list.
        number: Option<u64>,
        task: Option<Task>,
        spans: Vec<Span>,
    },
    /// A code block, with the language its fence names (plain text if none).
    Code {
        language: Language,
        code: String,
    },
    Rule,
    Table {
        /// One per column.
        align: Vec<ColumnAlign>,
        header: Vec<Cell>,
        rows: Vec<Vec<Cell>>,
    },
    Image {
        src: String,
        alt: String,
        /// The width an HTML `<img width="…">` asks for, in pixels.
        width: Option<u32>,
    },
}

/// The blocks of one container — the document, a quote or a table cell — and
/// the lists open in it.
#[derive(Default)]
struct Flow {
    blocks: Vec<Block>,
    /// The bytes of the source each block is from.
    sources: Vec<Range<usize>>,
    /// One entry per open list: the next number for an ordered list.
    lists: Vec<Option<u64>>,
    /// How many list items are open (an item can hold a nested list).
    items_open: usize,
    item_number: Option<u64>,
    task: Option<Task>,
    /// Whether the open item has yet to show its marker.
    unmarked: bool,
}

impl Flow {
    fn push(&mut self, block: Block, source: Range<usize>) {
        self.blocks.push(block);
        self.sources.push(source);
    }
}

#[derive(Default)]
struct Builder {
    /// The bytes of the source the current event is from.
    at: Range<usize>,
    /// Those `spans` are from.
    spans_at: Option<Range<usize>>,
    /// The innermost open container, and those around it.
    flow: Flow,
    outer: Vec<Flow>,
    spans: Vec<Span>,
    bold: bool,
    italic: bool,
    strike: bool,
    href: Option<String>,
    code_block: Option<(Language, String)>,
    heading: Option<u8>,
    /// Alt text collected while inside an image.
    image: Option<(String, String)>,
    align: Vec<ColumnAlign>,
    header: Vec<Cell>,
    rows: Vec<Vec<Cell>>,
    row: Vec<Cell>,
}

impl Builder {
    fn push_text(&mut self, text: &str, code: bool) {
        if let Some((_, cb)) = self.code_block.as_mut() {
            cb.push_str(text);
            return;
        }
        if let Some((_, alt)) = self.image.as_mut() {
            alt.push_str(text);
            return;
        }
        // The space around a `<br>` in the source doesn't indent the new line.
        let text = match self.spans.last() {
            Some(last) if last.text == "\n" && !code => text.trim_start(),
            _ => text,
        };
        if text.is_empty() {
            return;
        }
        self.extend_spans_at();
        self.spans.push(Span {
            text: text.to_string(),
            bold: self.bold,
            italic: self.italic,
            code,
            link: self.href.is_some(),
            strike: self.strike,
            href: self.href.clone(),
        });
    }

    fn extend_spans_at(&mut self) {
        let start = self.spans_at.as_ref().map_or(self.at.start, |r| r.start);
        self.spans_at = Some(start..self.at.end);
    }

    /// A line break the author asked for: two trailing spaces, `\` or `<br>`.
    fn push_break(&mut self) {
        if self.code_block.is_some() || self.image.is_some() {
            self.push_text(" ", false);
            return;
        }
        // Unstyled, so that strikethrough doesn't strike the break itself.
        self.spans.push(Span {
            text: "\n".to_string(),
            bold: false,
            italic: false,
            code: false,
            link: false,
            strike: false,
            href: None,
        });
    }

    /// The pending inline text, without blank ends (a break before an image,
    /// say, has nothing left to break).
    fn take_spans(&mut self) -> Vec<Span> {
        let mut spans = std::mem::take(&mut self.spans);
        let blank = |s: &Span| !s.code && s.text.trim().is_empty();
        let end = spans.iter().rposition(|s| !blank(s)).map_or(0, |i| i + 1);
        spans.truncate(end);
        let start = spans.iter().position(|s| !blank(s)).unwrap_or(0);
        spans.drain(..start);
        spans
    }

    /// Open a quote or a table cell: what follows goes in blocks of its own.
    fn enter(&mut self) {
        self.flush_paragraph();
        self.outer.push(std::mem::take(&mut self.flow));
    }

    /// Close it again, and hand over its blocks.
    fn leave(&mut self) -> Vec<Block> {
        self.flush_paragraph();
        let outer = self.outer.pop().unwrap_or_default();
        std::mem::replace(&mut self.flow, outer).blocks
    }

    /// Flush pending inline text as the block it belongs to.
    fn flush_paragraph(&mut self) {
        let source = self.spans_at.take().unwrap_or_else(|| self.at.clone());
        let spans = self.take_spans();
        if spans.is_empty() {
            return;
        }
        // `… an image ![x](y).`: the image stands on its own line, and the
        // punctuation after it belongs at the end of the text before it, not
        // alone on a line of its own.
        let only_punctuation = spans.iter().all(|s| {
            s.text
                .chars()
                .all(|c| c.is_ascii_punctuation() || c.is_whitespace())
        });
        if only_punctuation && matches!(self.flow.blocks.last(), Some(Block::Image { .. })) {
            let before = self
                .flow
                .blocks
                .len()
                .checked_sub(2)
                .and_then(|i| self.flow.blocks.get_mut(i));
            if let Some(Block::Paragraph(prev) | Block::ListItem { spans: prev, .. }) = before {
                if let Some(last) = prev.last_mut() {
                    last.text.truncate(last.text.trim_end().len());
                }
                prev.extend(spans);
                return;
            }
        }
        if self.flow.items_open > 0 {
            let depth = self.flow.lists.len().max(1);
            let item = Block::ListItem {
                depth,
                number: self.flow.item_number,
                task: self.flow.task,
                spans,
            };
            self.flow.push(item, source);
            self.flow.unmarked = false;
            // A second paragraph in the same item continues it unnumbered.
            self.flow.item_number = None;
            self.flow.task = None;
        } else {
            self.flow.push(Block::Paragraph(spans), source);
        }
    }
}

pub fn parse(text: &str) -> Vec<Block> {
    parse_flow(text).blocks
}

/// The blocks, each with the lines of `text` (0-based) it is from. An image in
/// a paragraph shares its line with the text around it.
pub fn parse_placed(text: &str) -> Vec<(Block, Range<usize>)> {
    let newlines: Vec<usize> = text.match_indices('\n').map(|(i, _)| i).collect();
    let line_of = |at: usize| newlines.partition_point(|n| *n < at);
    let flow = parse_flow(text);
    let lines = flow.sources.into_iter().map(|source| {
        // Without the line breaks around it.
        let written = &text[source.clone()];
        let start = source.end - written.trim_start().len();
        let end = source.start + written.trim_end().len();
        line_of(start)..line_of(end.max(start)) + 1
    });
    flow.blocks.into_iter().zip(lines).collect()
}

fn parse_flow(text: &str) -> Flow {
    let mut b = Builder::default();
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_GFM; // callouts

    // Where what the parser reads starts in `text`.
    let mut base = 0;
    if let Some((yaml, rest)) = front_matter(text) {
        base = text.len() - rest.len();
        b.flow.push(
            Block::Code {
                language: Language::PlainText,
                code: yaml.trim_end().to_string(),
            },
            0..base,
        );
    }

    for (event, at) in Parser::new_ext(&text[base..], options).into_offset_iter() {
        b.at = base + at.start..base + at.end;
        match event {
            Event::Start(Tag::Heading { level, .. }) => b.heading = Some(level as u8),
            Event::End(TagEnd::Heading(_)) => {
                let spans = b.take_spans();
                b.spans_at = None;
                let level = b.heading.take().unwrap_or(1);
                b.flow.push(Block::Heading(level, spans), b.at.clone());
            }
            Event::Start(Tag::Paragraph) => {}
            Event::End(TagEnd::Paragraph) => b.flush_paragraph(),
            Event::Start(Tag::BlockQuote(_)) => {
                b.flush_paragraph();
                // `1. > quote`: the item has no text to carry its number.
                if b.flow.items_open > 0 && std::mem::take(&mut b.flow.unmarked) {
                    let item = Block::ListItem {
                        depth: b.flow.lists.len().max(1),
                        number: b.flow.item_number.take(),
                        task: b.flow.task.take(),
                        spans: Vec::new(),
                    };
                    b.flow.push(item, b.at.start..b.at.start);
                }
                b.enter();
            }
            Event::End(TagEnd::BlockQuote(kind)) => {
                let blocks = b.leave();
                let callout = kind.map(Callout::from);
                b.flow.push(Block::Quote { callout, blocks }, b.at.clone());
            }
            Event::Start(Tag::List(start)) => {
                // A nested list starts inside an item: the item's own text is
                // complete, and must not run into the nested item's.
                if b.flow.items_open > 0 {
                    b.flush_paragraph();
                }
                b.flow.lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                b.flow.lists.pop();
            }
            Event::Start(Tag::Item) => {
                b.flow.items_open += 1;
                b.flow.unmarked = true;
                b.flow.task = None;
                b.flow.item_number = match b.flow.lists.last_mut() {
                    Some(Some(n)) => {
                        let cur = *n;
                        *n += 1;
                        Some(cur)
                    }
                    _ => None,
                };
            }
            Event::TaskListMarker(checked) => {
                b.flow.task = Some(Task {
                    checked,
                    at: b.at.start + 1,
                });
            }
            Event::End(TagEnd::Item) => {
                // Items without an inner paragraph (tight lists) flush here.
                b.flush_paragraph();
                b.flow.items_open = b.flow.items_open.saturating_sub(1);
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                b.flush_paragraph();
                let language = match kind {
                    CodeBlockKind::Fenced(info) => Language::from_fence(&info),
                    CodeBlockKind::Indented => Language::PlainText,
                };
                b.code_block = Some((language, String::new()));
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((language, code)) = b.code_block.take() {
                    let code = code.trim_end().to_string();
                    b.flow.push(Block::Code { language, code }, b.at.clone());
                }
            }
            // READMEs centre their logo with raw HTML: show its `<img>`s.
            // Other HTML has no native rendering and stays hidden.
            Event::InlineHtml(html) if is_br(&html) => b.push_break(),
            Event::Html(html) | Event::InlineHtml(html) => {
                for (src, alt, width) in html_images(&html) {
                    b.flush_paragraph();
                    b.flow.push(Block::Image { src, alt, width }, b.at.clone());
                }
            }
            Event::Start(Tag::Emphasis) => b.italic = true,
            Event::End(TagEnd::Emphasis) => b.italic = false,
            Event::Start(Tag::Strong) => b.bold = true,
            Event::End(TagEnd::Strong) => b.bold = false,
            Event::Start(Tag::Strikethrough) => b.strike = true,
            Event::End(TagEnd::Strikethrough) => b.strike = false,
            Event::Start(Tag::Link { dest_url, .. }) => b.href = Some(dest_url.to_string()),
            Event::End(TagEnd::Link) => b.href = None,
            Event::Start(Tag::Image { dest_url, .. }) => {
                b.image = Some((dest_url.to_string(), String::new()));
            }
            Event::End(TagEnd::Image) => {
                if let Some((src, alt)) = b.image.take() {
                    // An image stands on its own line; text around it becomes
                    // its own paragraph.
                    b.flush_paragraph();
                    let width = None;
                    b.flow.push(Block::Image { src, alt, width }, b.at.clone());
                }
            }
            Event::Start(Tag::Table(align)) => {
                b.align = align.into_iter().map(ColumnAlign::from).collect();
                b.header.clear();
                b.rows.clear();
            }
            Event::End(TagEnd::Table) => {
                let table = Block::Table {
                    align: std::mem::take(&mut b.align),
                    header: std::mem::take(&mut b.header),
                    rows: std::mem::take(&mut b.rows),
                };
                b.flow.push(table, b.at.clone());
            }
            Event::Start(Tag::TableHead) => {
                b.row.clear();
            }
            Event::End(TagEnd::TableHead) => {
                b.header = std::mem::take(&mut b.row);
            }
            Event::Start(Tag::TableRow) => b.row.clear(),
            Event::End(TagEnd::TableRow) => {
                let row = std::mem::take(&mut b.row);
                b.rows.push(row);
            }
            Event::Start(Tag::TableCell) => b.enter(),
            Event::End(TagEnd::TableCell) => {
                let cell = b.leave();
                b.row.push(cell);
            }
            Event::Text(t) => b.push_text(&t, false),
            Event::Code(t) => b.push_text(&t, true),
            Event::SoftBreak => b.push_text(" ", false),
            Event::HardBreak => b.push_break(),
            Event::Rule => b.flow.push(Block::Rule, b.at.clone()),
            _ => {}
        }
    }

    // Flush any trailing spans.
    b.flush_paragraph();

    b.flow
}

/// The YAML between the `---` lines a document opens with, and the text after
/// it. Only at the very top: further down, `---` is a rule or a heading.
fn front_matter(text: &str) -> Option<(&str, &str)> {
    let mut lines = text.split_inclusive('\n');
    let first = lines.next()?;
    if first.trim_end() != "---" {
        return None;
    }
    let start = first.len();
    let mut end = start;
    for line in lines {
        if matches!(line.trim_end(), "---" | "...") {
            return (end > start).then(|| (&text[start..end], &text[end + line.len()..]));
        }
        // `---` and a blank line is a rule.
        if end == start && line.trim().is_empty() {
            return None;
        }
        end += line.len();
    }
    None
}

/// Where the fenced code block around byte `offset` starts, if there is one.
/// A fence that isn't closed runs to the end of the document.
pub fn fence_at(text: &str, offset: usize) -> Option<usize> {
    Parser::new(text)
        .into_offset_iter()
        .take_while(|(_, range)| range.start < offset)
        .find_map(|(event, range)| match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_))) if offset <= range.end => {
                Some(range.start)
            }
            _ => None,
        })
}

/// Whether an HTML tag is a `<br>`, `<br/>` or `<br clear="all">`.
fn is_br(html: &str) -> bool {
    let name = html.trim_start_matches('<');
    let name = name.split(|c: char| c.is_whitespace() || c == '/' || c == '>');
    name.into_iter()
        .next()
        .is_some_and(|n| n.eq_ignore_ascii_case("br"))
}

/// The `src`, `alt` and pixel `width` of each `<img …>` tag in some HTML.
fn html_images(html: &str) -> Vec<(String, String, Option<u32>)> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find("<img") {
        let start = from + at + 4;
        let end = lower[start..].find('>').map_or(html.len(), |e| start + e);
        let tag = &html[start..end];
        if let Some(src) = html_attr(tag, "src") {
            let width = html_attr(tag, "width").and_then(|w| w.trim_end_matches("px").parse().ok());
            out.push((src, html_attr(tag, "alt").unwrap_or_default(), width));
        }
        from = end;
    }
    out
}

/// An attribute's value in the inside of an HTML tag (`src="x"`, `src='x'`
/// or `src=x`).
fn html_attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(name) {
        let pos = from + at;
        from = pos + name.len();
        let preceded = pos == 0 || lower.as_bytes()[pos - 1].is_ascii_whitespace();
        let rest = tag[pos + name.len()..].trim_start();
        let (true, Some(rest)) = (preceded, rest.strip_prefix('=')) else {
            continue;
        };
        let rest = rest.trim_start();
        let value = match rest.chars().next()? {
            q @ ('"' | '\'') => rest[1..].split(q).next()?,
            _ => rest.split(|c: char| c.is_whitespace() || c == '/').next()?,
        };
        return Some(value.to_string());
    }
    None
}

/// Heading level used by the renderer (1..=6).
pub fn heading_size(level: u8) -> f32 {
    match level {
        1 => 24.0,
        2 => 20.0,
        3 => 17.0,
        4 => 15.0,
        5 => 14.0,
        _ => 13.0,
    }
}

#[cfg(test)]
mod tests {
    use super::{fence_at, parse, parse_placed, Block, Callout, Cell, ColumnAlign};
    use crate::language::Language;

    #[test]
    fn code_blocks_carry_their_language() {
        let blocks = parse("```php\n$a = 1;\n```\n\n    indented\n");
        assert_eq!(
            blocks,
            vec![
                Block::Code {
                    language: Language::Php,
                    code: "$a = 1;".into()
                },
                Block::Code {
                    language: Language::PlainText,
                    code: "indented".into()
                },
            ]
        );
    }

    #[test]
    fn punctuation_after_an_image_stays_with_the_text_before_it() {
        let blocks = parse("See the image ![alt](a.png).\n");
        assert_eq!(blocks.len(), 2, "{blocks:?}");
        match &blocks[0] {
            Block::Paragraph(spans) => {
                let text: String = spans.iter().map(|s| s.text.as_str()).collect();
                assert_eq!(text, "See the image.");
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(&blocks[1], Block::Image { src, .. } if src == "a.png"));
        // Real text after an image still gets its own paragraph.
        let blocks = parse("![alt](a.png) and more\n");
        assert_eq!(blocks.len(), 2, "{blocks:?}");
    }

    #[test]
    fn html_img_tags_become_images() {
        let blocks = parse(
            "<div align=\"center\">\n\n<img src=\"icons/e.png\" alt=\"e\" width=\"120\">\n\n</div>\n",
        );
        assert_eq!(
            blocks,
            vec![Block::Image {
                src: "icons/e.png".into(),
                alt: "e".into(),
                width: Some(120),
            }]
        );
        let blocks = parse("Logo: <img data-src='x' src='a.svg'> here\n");
        assert!(blocks.contains(&Block::Image {
            src: "a.svg".into(),
            alt: String::new(),
            width: None,
        }));
    }

    #[test]
    fn parses_heading_and_inline() {
        let blocks = parse("# Title\n\nHi **b** and `c` and ~~gone~~ [e](https://e.dev).\n");
        assert!(matches!(blocks[0], Block::Heading(1, _)));
        if let Block::Paragraph(spans) = &blocks[1] {
            assert!(spans.iter().any(|s| s.bold && s.text == "b"));
            assert!(spans.iter().any(|s| s.code && s.text == "c"));
            assert!(spans.iter().any(|s| s.strike && s.text == "gone"));
            let link = spans.iter().find(|s| s.text == "e").unwrap();
            assert!(link.link);
            assert_eq!(link.href.as_deref(), Some("https://e.dev"));
        } else {
            panic!("expected paragraph");
        }
    }

    #[test]
    fn lists_carry_numbers_tasks_and_depth() {
        let blocks = parse("3. three\n4. four\n   - nested\n\n- [ ] todo\n- [x] done\n");
        let items: Vec<(usize, Option<u64>, Option<bool>, String)> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::ListItem {
                    depth,
                    number,
                    task,
                    spans,
                } => Some((
                    *depth,
                    *number,
                    task.map(|t| t.checked),
                    spans[0].text.clone(),
                )),
                _ => None,
            })
            .collect();
        assert_eq!(
            items,
            vec![
                (1, Some(3), None, "three".into()),
                (1, Some(4), None, "four".into()),
                (2, None, None, "nested".into()),
                (1, None, Some(false), "todo".into()),
                (1, None, Some(true), "done".into()),
            ]
        );
    }

    #[test]
    fn tables_and_images() {
        let blocks = parse("| a | b |\n|---|---|\n| 1 | **2** |\n\n![logo](img/logo.png)\n");
        match &blocks[0] {
            Block::Table { header, rows, .. } => {
                assert_eq!(header.len(), 2);
                assert_eq!(cell_text(&header[0]), "a");
                assert_eq!(rows.len(), 1);
                assert!(matches!(&rows[0][1][0], Block::Paragraph(s) if s[0].bold));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            blocks[1],
            Block::Image {
                src: "img/logo.png".into(),
                alt: "logo".into(),
                width: None,
            }
        );
    }

    /// A block's text; a quote's, item by item.
    fn text(block: &Block) -> String {
        match block {
            Block::Heading(_, spans) | Block::Paragraph(spans) | Block::ListItem { spans, .. } => {
                spans.iter().map(|s| s.text.as_str()).collect()
            }
            Block::Quote { blocks, .. } => {
                format!(
                    "[{}]",
                    blocks.iter().map(text).collect::<Vec<_>>().join("|")
                )
            }
            Block::Image { src, .. } => format!("<{src}>"),
            other => panic!("{other:?}"),
        }
    }

    fn cell_text(cell: &Cell) -> String {
        cell.iter().map(text).collect::<Vec<_>>().join("|")
    }

    #[test]
    fn front_matter_is_not_a_heading() {
        for text in [
            "---\ntitle: Hi\ntags: [a]\n---\n\n# Title\n",
            "---\r\ntitle: Hi\r\ntags: [a]\r\n---\r\n\r\n# Title\r\n",
        ] {
            let blocks = parse(text);
            assert_eq!(blocks.len(), 2, "{blocks:?}");
            assert!(
                matches!(&blocks[0], Block::Code { code, .. } if code.replace('\r', "") == "title: Hi\ntags: [a]")
            );
            assert!(matches!(blocks[1], Block::Heading(1, _)));
        }
        // A rule at the top, one further down, and a fence that never closes.
        for text in [
            "---\n\ntext\n\n---\n",
            "text\n\n---\nx\n\n---\n",
            "---\nx\n",
        ] {
            assert!(parse(text).contains(&Block::Rule), "{text:?}");
        }
    }

    #[test]
    fn quotes_hold_blocks() {
        let blocks = parse("> before\n>\n> - a\n> - b\n>\n> > inner\n>\n> after\n\nout\n");
        assert_eq!(blocks.len(), 2, "{blocks:?}");
        assert_eq!(text(&blocks[0]), "[before|a|b|[inner]|after]");
        assert!(
            matches!(&blocks[0], Block::Quote { callout: None, blocks } if matches!(blocks[1], Block::ListItem { depth: 1, .. }))
        );
        assert_eq!(text(&blocks[1]), "out");
        // A quote in a list item leaves the list as it was.
        let blocks = parse("1. one\n   > q\n2. two\n");
        assert_eq!(text(&blocks[0]), "one");
        assert_eq!(text(&blocks[1]), "[q]");
        assert!(matches!(
            blocks[2],
            Block::ListItem {
                number: Some(2),
                depth: 1,
                ..
            }
        ));
        let blocks = parse("4. > q\n");
        assert!(matches!(
            &blocks[0],
            Block::ListItem {
                number: Some(4),
                ..
            }
        ));
        assert_eq!(text(&blocks[1]), "[q]");
    }

    #[test]
    fn callouts_have_a_kind() {
        for (tag, kind) in [
            ("NOTE", Callout::Note),
            ("TIP", Callout::Tip),
            ("IMPORTANT", Callout::Important),
            ("WARNING", Callout::Warning),
            ("CAUTION", Callout::Caution),
        ] {
            let blocks = parse(&format!("> [!{tag}]\n> Mind **this**.\n"));
            assert_eq!(blocks.len(), 1);
            assert!(matches!(&blocks[0], Block::Quote { callout, .. } if *callout == Some(kind)));
            assert_eq!(text(&blocks[0]), "[Mind this.]");
        }
        assert_eq!(text(&parse("> [!OTHER]\n> x\n")[0]), "[[!OTHER] x]");
    }

    #[test]
    fn line_breaks_are_kept() {
        for source in [
            "a  \nb\n",
            "a\\\nb\n",
            "a<br>b\n",
            "a<br />\nb\n",
            "a<BR/> b\n",
        ] {
            assert_eq!(text(&parse(source)[0]), "a\nb", "{source:?}");
        }
        assert_eq!(text(&parse("a\nb\n")[0]), "a b");
        // The break is never struck through, and none is left at the end.
        match &parse("~~a<br>b~~<br>\n")[0] {
            Block::Paragraph(s) => {
                assert_eq!(s.len(), 3, "{s:?}");
                assert!(s[0].strike && !s[1].strike && s[2].strike);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn table_cells_keep_images_and_breaks() {
        let blocks = parse(
            "| a | b |\n| - | - |\n| before ![x](x.png) after | 1<br>2 |\n| <img src=\"y.png\"> | |\n",
        );
        assert_eq!(blocks.len(), 1, "{blocks:?}");
        let Block::Table { rows, .. } = &blocks[0] else {
            panic!("{blocks:?}")
        };
        let rows: Vec<Vec<String>> = rows
            .iter()
            .map(|r| r.iter().map(cell_text).collect())
            .collect();
        assert_eq!(rows[0], ["before |<x.png>| after", "1\n2"]);
        assert_eq!(rows[1], ["<y.png>", ""]);
    }

    #[test]
    fn blocks_know_their_lines() {
        let source = "---\nt: 1\n---\n\n# Æ\n\none\ntwo\n\n- a\n- b\n  - c\n\n<!-- hidden\n-->\n\n```php\n$a;\n```\n\n> q\n>\n> r\n\nx ![i](i.png)\ny\n\n| a |\n| - |\n| 1 |\n\n---\nend";
        let lines: Vec<_> = parse_placed(source).into_iter().map(|(_, l)| l).collect();
        assert_eq!(
            lines,
            [
                0..3,  // front matter
                4..5,  // heading
                6..8,  // paragraph
                9..10, // items
                10..11,
                11..12,
                16..19, // code
                20..23, // quote
                24..25, // text, image, text
                24..25,
                25..26,
                27..30, // table
                31..32, // rule
                32..33,
            ]
        );
        // The same lines, whatever ends them.
        let crlf = parse_placed(&source.replace('\n', "\r\n"));
        assert_eq!(crlf.into_iter().map(|(_, l)| l).collect::<Vec<_>>(), lines);
        assert!(parse_placed("").is_empty());
    }

    #[test]
    fn tasks_know_where_their_mark_is() {
        fn marks(blocks: &[Block], out: &mut Vec<(bool, usize)>) {
            for block in blocks {
                match block {
                    Block::ListItem { task: Some(t), .. } => out.push((t.checked, t.at)),
                    Block::Quote { blocks, .. } => marks(blocks, out),
                    _ => {}
                }
            }
        }
        let source = "---\nt: 1\n---\n- [ ] å\n  1. [x] b\n* [X]   c\n\n> - [ ] d\n> - [x] > e\n";
        let mut found = Vec::new();
        marks(&parse(source), &mut found);
        let expected: Vec<(bool, usize)> = source
            .match_indices(['[', ']'])
            .step_by(2)
            .map(|(i, _)| (source.as_bytes()[i + 1] != b' ', i + 1))
            .collect();
        assert_eq!(found.len(), 5);
        assert_eq!(found, expected);
    }

    #[test]
    fn table_columns_are_aligned() {
        use ColumnAlign::*;
        let blocks = parse("| a | b | c | d |\n| --- | :-- | :-: | --: |\n| 1 | 2 | 3 | 4 |\n");
        assert!(
            matches!(&blocks[0], Block::Table { align, .. } if *align == [Left, Left, Center, Right])
        );
    }

    #[test]
    fn fences_are_found_around_an_offset() {
        let text = "- a\n\n```yaml\n- b\n```\n\n- c\n\n~~~\n- d";
        let end_of = |s: &str| text.find(s).unwrap() + s.len();
        assert_eq!(fence_at(text, end_of("- a")), None);
        assert_eq!(fence_at(text, end_of("- b")), text.find("```yaml"));
        assert_eq!(fence_at(text, end_of("- c")), None);
        assert_eq!(fence_at(text, end_of("- d")), text.find("~~~"));
    }
}
