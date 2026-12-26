//! A small Markdown parser that turns text into a flat list of renderable
//! blocks. Used by the GUI's preview and by panels that show Markdown.
//!
//! Tables, task lists and strikethrough are on (GitHub's dialect, which is what
//! READMEs are written in); ordered lists carry their numbers, links their
//! targets, and images their source, so the renderer can draw all of it. Quotes
//! and table cells hold blocks of their own: a list or an image inside one
//! stays inside it, and so does what a `<details>` folds away. Headings carry the
//! name GitHub gives them, for links to them; footnotes are gathered at the end.
//! `parse_placed` also says which source lines each block is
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
    /// Its level, its text and the name links use for it (`#getting-started`).
    Heading(u8, Vec<Span>, String),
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
    /// HTML's `<details>`: a summary, and what it folds away.
    Details {
        open: bool,
        summary: Vec<Span>,
        blocks: Vec<Block>,
    },
    /// A footnote, at the end of the document. Its number is a link to it, with
    /// `footnote_href` as its target; it ends with a link back to that.
    Footnote {
        number: usize,
        blocks: Vec<Block>,
    },
}

/// What a footnote's number links to. No heading has a `^` in its name.
pub fn footnote_href(number: usize) -> String {
    format!("#^{number}")
}

/// What the link back from a footnote is to.
pub fn footnote_back_href(number: usize) -> String {
    format!("#^back-{number}")
}

/// What a `Flow` is the inside of.
#[derive(Default, PartialEq)]
enum Within {
    /// The document, a quote, a table cell or a footnote.
    #[default]
    Markdown,
    /// A `<details>`, from this byte of the source, and its summary once read.
    Details {
        open: bool,
        summary: Vec<Span>,
        start: usize,
    },
    /// The `<summary>` of the one around it.
    Summary,
}

/// The blocks of one container — the document, a quote or a table cell — and
/// the lists open in it.
#[derive(Default)]
struct Flow {
    within: Within,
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
    /// `<code>` in a `<details>`.
    html_code: bool,
    /// The HTML block being read, and which byte of the source each piece of it
    /// starts at.
    html: Option<(String, Vec<(usize, usize)>)>,
    /// Ends of items and lists to come whose `Flow` has been closed already.
    stray_items: usize,
    stray_lists: usize,
    /// The names that can be linked to, and where in the source they are.
    anchors: Vec<(String, usize)>,
    /// Footnotes by number: the labels referred to, in order.
    cited: Vec<String>,
    footnotes: Vec<(String, Vec<Block>, Range<usize>)>,
    /// The label of each footnote being read.
    labels: Vec<String>,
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
        self.spans.push(plain("\n"));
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
        link_urls(spans)
    }

    /// Open a quote or a table cell: what follows goes in blocks of its own.
    fn enter(&mut self) {
        self.flush_paragraph();
        self.outer.push(std::mem::take(&mut self.flow));
    }

    /// Close it again, and hand over its blocks.
    fn leave(&mut self) -> Vec<Block> {
        while self.flow.within != Within::Markdown {
            self.close_html();
        }
        self.leave_flow().blocks
    }

    fn leave_flow(&mut self) -> Flow {
        self.flush_paragraph();
        let outer = self.outer.pop().unwrap_or_default();
        std::mem::replace(&mut self.flow, outer)
    }

    /// An item that opens with something else than text has yet to show its
    /// marker: `1. > quote`.
    fn mark_item(&mut self) {
        if self.flow.items_open > 0 && std::mem::take(&mut self.flow.unmarked) {
            let item = Block::ListItem {
                depth: self.flow.lists.len().max(1),
                number: self.flow.item_number.take(),
                task: self.flow.task.take(),
                spans: Vec::new(),
            };
            self.flow.push(item, self.at.start..self.at.start);
        }
    }

    /// Close the innermost `<summary>` or `<details>`, at its end tag or because
    /// what it is in ends without one.
    fn close_html(&mut self) {
        (self.bold, self.italic, self.html_code) = (false, false, false);
        let flow = self.leave_flow();
        match flow.within {
            Within::Markdown => {}
            Within::Summary => {
                if let Within::Details { summary, .. } = &mut self.flow.within {
                    for block in flow.blocks {
                        let (Block::Heading(_, spans, _)
                        | Block::Paragraph(spans)
                        | Block::ListItem { spans, .. }) = block
                        else {
                            continue;
                        };
                        if !summary.is_empty() {
                            summary.push(plain(" "));
                        }
                        summary.extend(spans);
                    }
                }
            }
            Within::Details {
                open,
                summary,
                start,
            } => {
                // `</details>` indented into an item: its end is still to come.
                self.stray_items += flow.items_open;
                self.stray_lists += flow.lists.len();
                let details = Block::Details {
                    open,
                    summary,
                    blocks: flow.blocks,
                };
                let end = self.at.end.max(start);
                self.flow.push(details, start..end);
            }
        }
    }

    /// A piece of HTML: `<details>`, images and the names of places are shown
    /// or kept; in a `<details>`, so are text and emphasis. The rest has no
    /// native rendering and stays hidden. `source` says where in the source a
    /// byte of it is.
    fn html(&mut self, html: &str, source: impl Fn(usize) -> usize, inline: bool) {
        let whole = self.at.clone();
        for (piece, at) in html_pieces(html) {
            self.at = source(at.start)..source(at.end).max(source(at.start));
            let folded = self.flow.within != Within::Markdown;
            let tag = match piece {
                Piece::Tag(tag) => tag,
                Piece::Text(text) => {
                    if folded {
                        self.html_text(text);
                    }
                    continue;
                }
            };
            let (closing, name) = tag_name(tag);
            if !closing {
                let named =
                    html_attr(tag, "id").or_else(|| html_attr(tag, "name").filter(|_| name == "a"));
                if let Some(id) = named {
                    self.anchors.push((id, self.at.start));
                }
            }
            match name.as_str() {
                "details" if !closing => {
                    self.flush_paragraph();
                    self.mark_item();
                    self.enter();
                    self.flow.within = Within::Details {
                        open: has_attr(tag, "open"),
                        summary: Vec::new(),
                        start: self.at.start,
                    };
                }
                "details" => {
                    if self.flow.within == Within::Summary {
                        self.close_html();
                    }
                    if folded {
                        self.close_html();
                    }
                }
                "summary" if !closing => {
                    if matches!(self.flow.within, Within::Details { .. }) {
                        self.enter();
                        self.flow.within = Within::Summary;
                    }
                }
                "summary" => {
                    if self.flow.within == Within::Summary {
                        self.close_html();
                    }
                }
                "img" => {
                    if let Some(src) = html_attr(tag, "src") {
                        let alt = html_attr(tag, "alt").unwrap_or_default();
                        let width = html_attr(tag, "width")
                            .and_then(|w| w.trim_end_matches("px").parse().ok());
                        self.flush_paragraph();
                        self.flow
                            .push(Block::Image { src, alt, width }, self.at.clone());
                    }
                }
                "br" if inline || folded => self.push_break(),
                "b" | "strong" if folded => self.bold = !closing,
                "i" | "em" if folded => self.italic = !closing,
                "code" | "kbd" if folded => self.html_code = !closing,
                "a" | "span" | "sub" | "sup" | "small" | "u" | "s" | "del" | "ins" => {}
                // A `<p>` or `<li>` starts on a line of its own.
                _ if folded && !inline => self.flush_paragraph(),
                _ => {}
            }
        }
        self.at = whole;
    }

    /// Text between tags, where line breaks are spaces.
    fn html_text(&mut self, text: &str) {
        let mut out = String::new();
        for c in text.chars() {
            match c {
                c if !c.is_whitespace() => out.push(c),
                _ if !out.ends_with(' ') => out.push(' '),
                _ => {}
            }
        }
        for (entity, c) in [
            ("&nbsp;", "\u{a0}"),
            ("&lt;", "<"),
            ("&gt;", ">"),
            ("&quot;", "\""),
            ("&#39;", "'"),
            ("&amp;", "&"),
        ] {
            out = out.replace(entity, c);
        }
        // The line break after a tag is not text.
        let start = self.spans.is_empty();
        self.push_text(if start { out.trim_start() } else { &out }, self.html_code);
    }

    /// The name GitHub gives a heading: `Getting started!` is
    /// `getting-started`, and the second of the same name `getting-started-1`.
    fn name_heading(&mut self, spans: &[Span]) -> String {
        let name: String = spans
            .iter()
            .flat_map(|s| s.text.chars())
            .flat_map(char::to_lowercase)
            .filter_map(|c| match c {
                ' ' | '\n' => Some('-'),
                '-' | '_' => Some(c),
                c => c.is_alphanumeric().then_some(c),
            })
            .collect();
        let taken = |n: &str| self.anchors.iter().any(|(a, _)| a == n);
        let mut unique = name.clone();
        let mut n = 0;
        while taken(&unique) {
            n += 1;
            unique = format!("{name}-{n}");
        }
        self.anchors.push((unique.clone(), self.at.start));
        unique
    }

    /// The footnotes referred to, in order, below a rule. (GitHub leaves out
    /// the others too.)
    fn push_footnotes(&mut self) {
        let cited = std::mem::take(&mut self.cited);
        let mut footnotes = std::mem::take(&mut self.footnotes);
        for (i, label) in cited.iter().enumerate() {
            let Some(found) = footnotes.iter().position(|(l, _, _)| l == label) else {
                continue;
            };
            let (_, mut blocks, source) = footnotes.swap_remove(found);
            if i == 0 {
                self.flow.push(Block::Rule, source.start..source.start);
            }
            let number = i + 1;
            let back = Span {
                link: true,
                href: Some(footnote_back_href(number)),
                ..plain("↩")
            };
            match blocks.last_mut() {
                Some(Block::Paragraph(spans)) => spans.extend([plain(" "), back]),
                _ => blocks.push(Block::Paragraph(vec![back])),
            }
            self.flow.push(Block::Footnote { number, blocks }, source);
        }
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
    parse_source(text).0.blocks
}

/// A document and where it is in its source, in 0-based lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Placed {
    /// The blocks and the lines each is from. An image in a paragraph shares
    /// its line with the text around it.
    pub blocks: Vec<(Block, Range<usize>)>,
    /// What can be linked to — headings, and HTML with an `id` — and its line.
    pub anchors: Vec<(String, usize)>,
}

impl Placed {
    /// The line `#name` is a link to; `name` as it is in the link, escapes and
    /// all.
    pub fn line_of(&self, name: &str) -> Option<usize> {
        let name = unescape(name);
        let find = |n: &str| self.anchors.iter().find(|(a, _)| a == n).map(|(_, l)| *l);
        find(&name).or_else(|| find(&name.to_lowercase()))
    }
}

/// `%C3%B8` in a link is `ø`.
pub fn unescape(link: &str) -> String {
    let bytes = link.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |at: usize| (*bytes.get(at)? as char).to_digit(16);
        match (bytes[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(a), Some(b)) => {
                out.push((a * 16 + b) as u8);
                i += 3;
            }
            (b, ..) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| link.to_string())
}

pub fn parse_placed(text: &str) -> Placed {
    let newlines: Vec<usize> = text.match_indices('\n').map(|(i, _)| i).collect();
    let line_of = |at: usize| newlines.partition_point(|n| *n < at);
    let (flow, anchors) = parse_source(text);
    let lines = flow.sources.into_iter().map(|source| {
        // Without the line breaks around it.
        let written = &text[source.clone()];
        let start = source.end - written.trim_start().len();
        let end = source.start + written.trim_end().len();
        line_of(start)..line_of(end.max(start)) + 1
    });
    Placed {
        blocks: flow.blocks.into_iter().zip(lines).collect(),
        anchors: anchors
            .into_iter()
            .map(|(a, at)| (a, line_of(at)))
            .collect(),
    }
}

/// The document's blocks, and where in `text` what can be linked to is.
fn parse_source(text: &str) -> (Flow, Vec<(String, usize)>) {
    let mut b = Builder::default();
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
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
                let name = b.name_heading(&spans);
                b.flow
                    .push(Block::Heading(level, spans, name), b.at.clone());
            }
            Event::Start(Tag::Paragraph) => {}
            Event::End(TagEnd::Paragraph) => b.flush_paragraph(),
            Event::Start(Tag::BlockQuote(_)) => {
                b.flush_paragraph();
                b.mark_item();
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
                // A `<details>` opened in the list and never closed.
                while b.flow.within != Within::Markdown && b.flow.lists.is_empty() {
                    if b.stray_lists > 0 {
                        break;
                    }
                    b.close_html();
                }
                if b.stray_lists > 0 {
                    b.stray_lists -= 1;
                    continue;
                }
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
                if b.stray_items > 0 {
                    b.stray_items -= 1;
                    continue;
                }
                while b.flow.within != Within::Markdown && b.flow.items_open == 0 {
                    b.close_html();
                }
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
            // A tag can go on over several lines, which come one by one.
            Event::Start(Tag::HtmlBlock) => {
                b.flush_paragraph();
                b.html = Some(Default::default());
            }
            Event::Html(html) => {
                if let Some((all, pieces)) = b.html.as_mut() {
                    pieces.push((all.len(), b.at.start));
                    all.push_str(&html);
                }
            }
            Event::End(TagEnd::HtmlBlock) => {
                if let Some((html, pieces)) = b.html.take() {
                    let source = |at: usize| {
                        let i = pieces.partition_point(|p| p.0 <= at).saturating_sub(1);
                        pieces.get(i).map_or(0, |p| p.1 + (at - p.0))
                    };
                    b.html(&html, source, false);
                    b.flush_paragraph();
                }
            }
            Event::InlineHtml(html) => {
                let start = b.at.start;
                b.html(&html, |at| start + at, true);
            }
            Event::FootnoteReference(label) => {
                let label = label.to_lowercase();
                let known = b.cited.iter().position(|l| *l == label);
                let number = known.unwrap_or_else(|| {
                    b.cited.push(label);
                    b.cited.len() - 1
                }) + 1;
                b.extend_spans_at();
                b.spans.push(Span {
                    link: true,
                    href: Some(footnote_href(number)),
                    ..plain(&superscript(number))
                });
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                b.labels.push(label.to_lowercase());
                b.enter();
            }
            Event::End(TagEnd::FootnoteDefinition) => {
                let blocks = b.leave();
                let label = b.labels.pop().unwrap_or_default();
                b.footnotes.push((label, blocks, b.at.clone()));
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

    // Flush any trailing spans, and close any `<details>` left open.
    b.at = text.len()..text.len();
    b.flush_paragraph();
    while b.flow.within != Within::Markdown {
        b.close_html();
    }
    b.push_footnotes();

    (b.flow, b.anchors)
}

/// Make the addresses written out in the text links, as GitHub does.
fn link_urls(spans: Vec<Span>) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::with_capacity(spans.len());
    let is_text = |s: &Span| !s.code && !s.link && s.text != "\n";
    for span in spans {
        // The parser hands over `a_b` in pieces, and an address can have a `_`.
        match out.last_mut() {
            Some(last)
                if is_text(last)
                    && is_text(&span)
                    && (last.bold, last.italic, last.strike)
                        == (span.bold, span.italic, span.strike) =>
            {
                last.text.push_str(&span.text)
            }
            _ => out.push(span),
        }
    }
    let mut linked = Vec::with_capacity(out.len());
    for span in out {
        let urls = if is_text(&span) {
            urls(&span.text)
        } else {
            Vec::new()
        };
        let mut from = 0;
        for (at, href) in urls {
            if from < at.start {
                linked.push(Span {
                    text: span.text[from..at.start].to_string(),
                    ..span.clone()
                });
            }
            from = at.end;
            linked.push(Span {
                text: span.text[at].to_string(),
                link: true,
                href: Some(href),
                ..span.clone()
            });
        }
        if from == 0 {
            linked.push(span);
        } else if from < span.text.len() {
            linked.push(Span {
                text: span.text[from..].to_string(),
                ..span
            });
        }
    }
    linked
}

/// The `https://…`, `http://…` and `www.…` in some text, and what each links
/// to. What ends a sentence or a parenthesis around one is not part of it.
fn urls(text: &str) -> Vec<(Range<usize>, String)> {
    let lower = text.to_ascii_lowercase();
    let mut out: Vec<(Range<usize>, String)> = Vec::new();
    let mut from = 0;
    while from < text.len() {
        let next = ["https://", "http://", "www."]
            .into_iter()
            .filter_map(|scheme| Some((from + lower[from..].find(scheme)?, scheme)))
            .min();
        let Some((start, scheme)) = next else { break };
        let host = start + scheme.len();
        from = host;
        if text[..start].ends_with(char::is_alphanumeric) {
            continue; // `awww.`
        }
        let end = text[start..]
            .find(|c: char| c.is_whitespace() || c == '<')
            .map_or(text.len(), |i| start + i);
        let mut url = &text[start..end];
        while let Some(last) = url.chars().last() {
            let count = |c: char| url.matches(c).count();
            let trailing = match last {
                '?' | '!' | '.' | ',' | ':' | ';' | '*' | '_' | '~' | '\'' | '"' | '…' | '»'
                | '”' | '’' => true,
                ')' => count(')') > count('('),
                ']' => count(']') > count('['),
                _ => false,
            };
            if !trailing {
                break;
            }
            url = &url[..url.len() - last.len_utf8()];
        }
        let end = start + url.len();
        let named = text[host..].starts_with(char::is_alphanumeric);
        // `www.example`: a name with a dot in it.
        let dotted = scheme != "www." || text[host..end.max(host)].contains('.');
        if end <= host || !named || !dotted {
            continue;
        }
        let href = match scheme {
            "www." => format!("http://{url}"),
            _ => format!("{scheme}{}", &text[host..end]),
        };
        out.push((start..end, href));
        from = end;
    }
    out
}

/// Unstyled text.
pub fn plain(text: &str) -> Span {
    Span {
        text: text.to_string(),
        bold: false,
        italic: false,
        code: false,
        link: false,
        strike: false,
        href: None,
    }
}

/// `12` as `¹²`.
fn superscript(n: usize) -> String {
    n.to_string()
        .bytes()
        .map(|d| ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'][(d - b'0') as usize])
        .collect()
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

enum Piece<'a> {
    Text(&'a str),
    /// The inside of a tag: `a href="x"`, `/a`.
    Tag(&'a str),
}

/// The tags in some HTML and the text between them, and where each is.
/// Comments are left out.
fn html_pieces(html: &str) -> Vec<(Piece<'_>, Range<usize>)> {
    let mut out = Vec::new();
    let (mut text, mut from) = (0, 0);
    while let Some(at) = html[from..].find('<').map(|i| from + i) {
        let rest = &html[at + 1..];
        let end = if let Some(comment) = rest.strip_prefix("!--") {
            comment.find("-->").map_or(html.len(), |i| at + 4 + i + 3)
        } else if rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!') {
            // A `>` in quotes doesn't end the tag.
            let mut quote = None;
            let end = rest.char_indices().find(|(_, c)| {
                match (quote, *c) {
                    (Some(q), c) if c == q => quote = None,
                    (None, '"' | '\'') => quote = Some(*c),
                    (None, '>') => return true,
                    _ => {}
                }
                false
            });
            end.map_or(html.len(), |(i, _)| at + 1 + i + 1)
        } else {
            from = at + 1;
            continue;
        };
        if text < at {
            out.push((Piece::Text(&html[text..at]), text..at));
        }
        if !rest.starts_with('!') {
            let tag = html[at + 1..end].trim_end_matches('>');
            out.push((Piece::Tag(tag), at..end));
        }
        (text, from) = (end, end);
    }
    if text < html.len() {
        out.push((Piece::Text(&html[text..]), text..html.len()));
    }
    out
}

/// Whether a tag is an end tag, and its name in lower case.
fn tag_name(tag: &str) -> (bool, String) {
    let name = tag.strip_prefix('/');
    let closing = name.is_some();
    let name = name.unwrap_or(tag).trim_start();
    let end = name.find(|c: char| !c.is_ascii_alphanumeric());
    let name = &name[..end.unwrap_or(name.len())];
    (closing, name.to_ascii_lowercase())
}

/// Whether a tag has an attribute, with a value or without one.
fn has_attr(tag: &str, name: &str) -> bool {
    html_attr(tag, name).is_some()
        || tag
            .trim_end_matches('/')
            .split_ascii_whitespace()
            .skip(1)
            .any(|a| a.eq_ignore_ascii_case(name))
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
        assert!(matches!(blocks[0], Block::Heading(1, ..)));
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
            Block::Heading(_, spans, _)
            | Block::Paragraph(spans)
            | Block::ListItem { spans, .. } => spans.iter().map(|s| s.text.as_str()).collect(),
            Block::Quote { blocks, .. } => {
                format!(
                    "[{}]",
                    blocks.iter().map(text).collect::<Vec<_>>().join("|")
                )
            }
            Block::Image { src, .. } => format!("<{src}>"),
            Block::Details {
                open,
                summary,
                blocks,
            } => {
                let mark = if *open { "v" } else { ">" };
                format!("{mark}{}({})", join(summary), texts(blocks))
            }
            Block::Footnote { number, blocks } => format!("{number}:{}", texts(blocks)),
            Block::Rule => "--".into(),
            Block::Code { code, .. } => format!("`{code}`"),
            other => panic!("{other:?}"),
        }
    }

    fn join(spans: &[super::Span]) -> String {
        spans.iter().map(|s| s.text.as_str()).collect()
    }

    fn texts(blocks: &[Block]) -> String {
        blocks.iter().map(text).collect::<Vec<_>>().join("|")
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
            assert!(matches!(blocks[1], Block::Heading(1, ..)));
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
        let lines: Vec<_> = parse_placed(source)
            .blocks
            .into_iter()
            .map(|(_, l)| l)
            .collect();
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
        assert_eq!(
            crlf.blocks.into_iter().map(|(_, l)| l).collect::<Vec<_>>(),
            lines
        );
        assert_eq!(parse_placed(""), Default::default());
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
    fn headings_are_named_as_on_github() {
        let source = "# Getting started!\n\n## `e --wait` & Æøå_2\n\n> # Getting *started*\n\n🚀 Launch\n---\n\n<a name=\"Here\"></a>\n\ntext <span id='mid'>x</span>\n\n<h2\n  id=\"far\">F</h2>\n";
        let placed = parse_placed(source);
        let anchors: Vec<_> = placed
            .anchors
            .iter()
            .map(|(a, l)| (a.as_str(), *l))
            .collect();
        assert_eq!(
            anchors,
            [
                ("getting-started", 0),
                ("e---wait--æøå_2", 2),
                ("getting-started-1", 4),
                ("-launch", 6),
                ("Here", 9),
                ("mid", 11),
                ("far", 13),
            ]
        );
        assert!(
            matches!(&placed.blocks[0].0, Block::Heading(1, _, name) if name == "getting-started")
        );
        assert_eq!(placed.line_of("Getting-Started"), Some(0));
        assert_eq!(placed.line_of("e---wait--%C3%A6%C3%B8%C3%A5_2"), Some(2));
        assert_eq!(placed.line_of("Here"), Some(9));
        assert_eq!(placed.line_of("gone"), None);
        assert_eq!(super::unescape("100%-%C3%"), "100%-%C3%");
    }

    #[test]
    fn footnotes_are_numbered_as_cited_and_gathered_at_the_end() {
        let source =
            "[^b]: B\n\n    more\n\none[^a] two[^B] one[^a] [^none]\n\n[^a]: - x\n[^unused]: U\n";
        let placed = parse_placed(source);
        let blocks: Vec<Block> = placed.blocks.iter().map(|b| b.0.clone()).collect();
        assert_eq!(texts(&blocks), "one¹ two² one¹ [^none]|--|1:x|↩|2:B|more ↩");
        let Block::Paragraph(spans) = &blocks[0] else {
            panic!("{blocks:?}")
        };
        assert_eq!(spans[1].href, Some(super::footnote_href(1)));
        assert_eq!(placed.blocks[2].1.start, 6);
        // Only cited ones, and none without a text.
        assert_eq!(texts(&parse("x\n\n[^a]: A\n")), "x");
    }

    #[test]
    fn details_fold_what_is_in_them() {
        let shown = |s: &str| texts(&parse(s));
        assert_eq!(
            shown("a\n\n<details>\n<summary>The <b>sum</b></summary>\n\n# H\n\n- [ ] x\n- y\n</details>\n\nb\n"),
            "a|>The sum(H|x|y)|b"
        );
        assert!(matches!(
            &parse("<details>\n<summary>The <b>sum</b></summary>\n</details>\n")[0],
            Block::Details { summary, .. } if !summary[0].bold && summary[1].bold
        ));
        // Open, nested, all in HTML, and a summary in Markdown.
        assert_eq!(
            shown("<details open><summary>A</summary>\n\n<details>\n<summary>B</summary>\n\nb\n\n</details>\n\na\n\n</details>\n"),
            "vA(>B(b)|a)"
        );
        assert_eq!(
            shown("<details>\n<summary>A &amp; B</summary>\nplain\n  text<br>and <code>x &lt; y</code>\n<p>second</p>\n<img src=\"i.png\">\n</details>\n"),
            ">A & B(plain text\nand x < y|second|<i.png>)"
        );
        assert_eq!(
            shown("<details>\n<summary>\n\n## Big\n\n</summary>\n\nx\n\n</details>\n"),
            ">Big(x)"
        );
        // Without a summary, never closed, or closed without being opened.
        assert_eq!(shown("<details>\n\nx\n"), ">(x)");
        assert_eq!(shown("> <details>\n>\n> x\n\ny\n"), "[>(x)]|y");
        assert_eq!(shown("</details>\n\nx</summary>\n"), "x");
        // Not in code or comments, and other HTML stays hidden.
        assert_eq!(
            shown("```\n<details>\n```\n\n<!-- <details>\n\n -->\n\nx\n"),
            "`<details>`|x"
        );
        assert_eq!(shown("<div>\nhidden\n</div>\n\nx\n"), "x");
    }

    #[test]
    fn details_in_lists_leave_the_list_as_it_was() {
        let numbers = |s: &str| -> Vec<(usize, Option<u64>)> {
            parse(s)
                .iter()
                .filter_map(|b| match b {
                    Block::ListItem { depth, number, .. } => Some((*depth, *number)),
                    _ => None,
                })
                .collect()
        };
        for inside in [
            "<details><summary>S</summary>\n\n   - t\n\n   </details>",
            "<details><summary>S</summary>\n\n   - t\n     </details>",
            "<details><summary>S</summary>\n\n   never closed",
        ] {
            let source = format!("1. a\n\n   {inside}\n\n2. b\n   - c\n\nend\n");
            assert_eq!(
                numbers(&source),
                [(1, Some(1)), (1, Some(2)), (2, None)],
                "{source}"
            );
            let blocks = parse(&source);
            assert!(matches!(blocks[1], Block::Details { .. }), "{blocks:?}");
            assert!(
                matches!(blocks.last(), Some(Block::Paragraph(_))),
                "{blocks:?}"
            );
        }
        assert_eq!(
            numbers("4. <details>\n   x\n   </details>\n"),
            [(1, Some(4))]
        );
    }

    #[test]
    fn addresses_in_the_text_are_links() {
        let links = |s: &str| -> Vec<(String, String)> {
            let blocks = parse(s);
            let Some(Block::Paragraph(spans)) = blocks.first() else {
                panic!("{blocks:?}")
            };
            // The text is as it was.
            assert!(!spans.iter().any(|s| s.text.is_empty()), "{spans:?}");
            spans
                .iter()
                .filter_map(|s| Some((s.text.clone(), s.href.clone()?)))
                .collect()
        };
        for (source, url) in [
            (
                "see https://e.dev/a_b_c?x=1&y=2#z.",
                "https://e.dev/a_b_c?x=1&y=2#z",
            ),
            ("(https://e.dev/x_(y))", "https://e.dev/x_(y)"),
            ("http://localhost:8000/, ok", "http://localhost:8000/"),
            ("**https://e.dev**!", "https://e.dev"),
            ("«https://æ.no/ø»", "https://æ.no/ø"),
        ] {
            assert_eq!(
                links(source),
                [(url.to_string(), url.to_string())],
                "{source}"
            );
        }
        assert_eq!(
            links("www.e.dev and HTTPS://E.dev"),
            [
                ("www.e.dev".to_string(), "http://www.e.dev".to_string()),
                ("HTTPS://E.dev".to_string(), "https://E.dev".to_string()),
            ]
        );
        for source in [
            "`https://e.dev`",
            "https:// and http://.",
            "awww.cute.example",
            "www.x",
            "plain a_b text",
        ] {
            assert_eq!(links(source), [], "{source}");
        }
        // One that is a link already goes where it did.
        assert_eq!(
            links("[https://a.b](https://c.d)"),
            [("https://a.b".to_string(), "https://c.d".to_string())]
        );
        assert_eq!(
            text(&parse("a www.e.dev, b_c www.f.dev\n")[0]),
            "a www.e.dev, b_c www.f.dev"
        );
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
