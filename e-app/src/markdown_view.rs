//! Markdown preview (⌘⇧M): live, beside the editor, following its scroll line
//! by line (`markdown_scroll`).
//!
//! Blocks come from `e_core::markdown`; this draws them with native views —
//! selectable rich text, code blocks with Copy, tables, task boxes that tick
//! the text they are drawn from, local images, `<details>` that fold — and makes
//! links clickable: a URL opens in the browser, a relative `.md` in the editor,
//! and `#a-heading` or a footnote is scrolled to.
//! `markdown_body_selectable` renders Markdown anywhere else (agent replies,
//! panels).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use floem::kurbo::Point;
use floem::peniko::Color;
use floem::reactive::{RwSignal, SignalGet, SignalUpdate, SignalWith};
use floem::text::{
    Align, Attrs, AttrsList, FamilyOwned, LineHeightValue, Style as TextStyle, TextLayout, Weight,
};
use floem::unit::Pct;
use floem::views::{
    dyn_container, dyn_stack, empty, img, label, rich_text, scroll, stack, stack_from_iter,
    Decorators,
};
use floem::{AnyView, IntoView, View, ViewId};

use e_core::language::Language;
use e_core::markdown::{
    self, footnote_back_href, footnote_href, heading_size, plain, Block, Callout,
    Cell as TableCell, ColumnAlign, Span, Task,
};

use crate::markdown_scroll::{matching, synced, Anchors, EditorView, Follow};
use crate::state::AppState;
use crate::theme;

/// Where relative links and images resolve, and what a click on a link does.
#[derive(Clone)]
struct Ctx {
    base: Option<PathBuf>,
    on_link: Rc<dyn Fn(&str)>,
    /// The boxes that can be ticked; none in a text that isn't a file's.
    boxes: Option<Boxes>,
    places: Places,
}

/// What can be linked to in a preview, and what is folded.
#[derive(Clone, Default)]
struct Places {
    /// The views links go to, by name.
    targets: Rc<RefCell<HashMap<String, Target>>>,
    /// The `<details>` around what is being built.
    within: Vec<RwSignal<bool>>,
    /// How many `<details>` with the same summary there have been.
    seen: Rc<RefCell<HashMap<String, usize>>>,
    folds: Folds,
}

struct Target {
    view: ViewId,
    /// The `<details>` it is in.
    within: Vec<RwSignal<bool>>,
}

/// The `<details>` the reader has opened or closed, by summary and its number
/// among those with the same. Outlives the views, which are built anew when
/// the text changes.
type Folds = Rc<RefCell<HashMap<(String, usize), bool>>>;

impl Places {
    fn add(&self, name: String, view: ViewId) {
        let mut targets = self.targets.borrow_mut();
        targets.entry(name).or_insert_with(|| Target {
            view,
            within: self.within.clone(),
        });
    }

    /// Where `name` is in `list`, once it is laid out.
    fn y_of(&self, name: &str, list: ViewId) -> Option<f64> {
        let mut id = self.targets.borrow().get(name)?.view;
        if id.get_size()?.height <= 0.0 {
            return None;
        }
        let mut y = 0.0;
        while id != list {
            y += id.get_layout()?.location.y as f64;
            id = id.parent()?;
        }
        Some(y)
    }
}

/// Where a link goes.
enum Goal {
    /// A heading or a footnote, by name.
    View(String),
    /// HTML with a name, by the line it is on.
    Line(usize),
}

impl Places {
    /// What `#name` is a link to, unfolding the `<details>` it is in.
    fn find(&self, name: &str, placed: &markdown::Placed) -> Option<Goal> {
        let targets = self.targets.borrow();
        let exact = markdown::unescape(name);
        let lower = exact.to_lowercase();
        if let Some(name) = [exact, lower].into_iter().find(|n| targets.contains_key(n)) {
            for shown in &targets[&name].within {
                if !shown.get_untracked() {
                    shown.set(true);
                }
            }
            return Some(Goal::View(name));
        }
        // `#top` is the top of any page, unless something is named that.
        let top = matches!(name, "" | "top").then_some(0);
        placed.line_of(name).or(top).map(Goal::Line)
    }
}

/// Where a buffer's preview is and what is folded in it.
#[derive(Default)]
struct Place {
    buffer: u64,
    follow: Rc<RefCell<Follow>>,
    folds: Folds,
}

/// The task boxes of a preview, each with its view.
#[derive(Clone)]
struct Boxes {
    /// Called with where in the source the clicked box's mark is.
    on_tick: Rc<dyn Fn(usize)>,
    drawn: Rc<RefCell<Vec<(Task, ViewId)>>>,
}

/// The preview on screen.
#[derive(Clone)]
pub struct Shown {
    pane: ViewId,
    anchors: Rc<RefCell<Anchors>>,
    follow: Rc<RefCell<Follow>>,
    boxes: Rc<RefCell<Vec<(Task, ViewId)>>>,
}

impl Shown {
    /// For `ui_state`: the source line (1-based) at the top, and where in the
    /// window the preview and its task boxes are.
    pub fn describe(&self) -> serde_json::Value {
        let rect = |id: ViewId| {
            // Folded away, it has kept the place it had.
            let r = if id.is_hidden_recursive() {
                floem::kurbo::Rect::ZERO
            } else {
                id.layout_rect()
            };
            [r.x0, r.y0, r.x1, r.y1]
        };
        serde_json::json!({
            "line": self.anchors.borrow().line_at(self.follow.borrow().y()) + 1.0,
            "rect": rect(self.pane),
            "tasks": self.boxes.borrow().iter().map(|(task, id)| serde_json::json!({
                "checked": task.checked,
                "rect": rect(*id),
            })).collect::<Vec<_>>(),
        })
    }
}

fn code_color() -> Color {
    theme::number()
}

/// A span's text as drawn. Text has no strikethrough attribute, so struck
/// text carries U+0336 (combining long stroke overlay) after each character.
fn shown(sp: &Span) -> std::borrow::Cow<'_, str> {
    if sp.strike && !sp.code {
        sp.text
            .chars()
            .flat_map(|c| [c, '\u{0336}'])
            .collect::<String>()
            .into()
    } else {
        sp.text.as_str().into()
    }
}

fn layout(spans: &[Span], size: f32, base_bold: bool, align: ColumnAlign) -> TextLayout {
    let sans: Vec<FamilyOwned> = FamilyOwned::parse_list("sans-serif").collect();
    let mono: Vec<FamilyOwned> = FamilyOwned::parse_list(&theme::mono_family()).collect();

    let mut base = Attrs::new()
        .family(&sans)
        .font_size(size)
        .line_height(LineHeightValue::Normal(1.45))
        .color(theme::fg());
    if base_bold {
        base = base.weight(Weight::BOLD);
    }

    let mut text = String::new();
    let mut styled: Vec<(Range<usize>, Attrs)> = Vec::new();
    for sp in spans {
        let start = text.len();
        text.push_str(&shown(sp));
        let mut a = Attrs::new()
            .font_size(size)
            .line_height(LineHeightValue::Normal(1.45));
        let color = if sp.link {
            theme::accent()
        } else if sp.strike {
            theme::fg_dim()
        } else {
            theme::fg()
        };
        if sp.code {
            a = a.family(&mono).color(code_color());
        } else {
            a = a.family(&sans).color(color);
        }
        if sp.bold || base_bold {
            a = a.weight(Weight::BOLD);
        }
        if sp.italic {
            a = a.style(TextStyle::Italic);
        }
        styled.push((start..text.len(), a));
    }

    let mut list = AttrsList::new(base);
    for (range, attrs) in styled {
        list.add_span(range, attrs);
    }
    let mut tl = TextLayout::new();
    let align = match align {
        ColumnAlign::Left => None,
        ColumnAlign::Center => Some(Align::Center),
        ColumnAlign::Right => Some(Align::Right),
    };
    tl.set_text(&text, list, align);
    tl
}

/// The link under byte `offset` of the laid-out text, if any.
fn href_at(spans: &[Span], offset: usize) -> Option<String> {
    let mut pos = 0;
    for sp in spans {
        let end = pos + shown(sp).len();
        if offset >= pos && offset < end {
            return sp.href.clone();
        }
        pos = end;
    }
    None
}

/// Selectable rich text for one block; a click on a link follows it.
fn inline(spans: Vec<Span>, size: f32, bold: bool, ctx: &Ctx) -> floem::views::RichText {
    inline_aligned(spans, size, bold, ColumnAlign::Left, ctx)
}

fn inline_aligned(
    spans: Vec<Span>,
    size: f32,
    bold: bool,
    align: ColumnAlign,
    ctx: &Ctx,
) -> floem::views::RichText {
    let for_layout = spans.clone();
    let on_link = ctx.on_link.clone();
    let text = rich_text(move || layout(&for_layout, size, bold, align));
    // A footnote links back to the first text with its number.
    for href in spans.iter().filter_map(|s| s.href.as_deref()) {
        if let Some(n) = href.strip_prefix("#^").and_then(|n| n.parse().ok()) {
            ctx.places.add(anchor(&footnote_back_href(n)), text.id());
        }
    }
    text.selectable().on_click_offset(move |off| {
        if let Some(href) = href_at(&spans, off) {
            on_link(&href);
        }
    })
}

/// The name in a link to a place in the document.
fn anchor(href: &str) -> String {
    href.trim_start_matches('#').to_string()
}

/// A task: its box, which ticks the text it is drawn from, and what to do.
fn task_item(task: Task, spans: Vec<Span>, indent: f64, ctx: &Ctx) -> AnyView {
    let glyph = [plain(if task.checked { "☑" } else { "☐" })];
    let tick = rich_text(move || layout(&glyph, 14.0, false, ColumnAlign::Left)).style(|s| {
        // The two glyphs aren't equally wide.
        s.width(22.0)
            .flex_shrink(0.0_f32)
            .justify_center()
            .margin_right(4.0)
            .border_radius(4.0)
    });
    let tick = match &ctx.boxes {
        Some(boxes) => {
            boxes.drawn.borrow_mut().push((task, tick.id()));
            let on_tick = boxes.on_tick.clone();
            tick.style(|s| {
                s.cursor(floem::style::CursorStyle::Pointer)
                    .hover(|s| s.background(theme::bg_hover()))
            })
            .on_click_stop(move |_| on_tick(task.at))
            .into_any()
        }
        None => tick.into_any(),
    };
    let text = inline(spans, 14.0, false, ctx)
        .style(|s| s.flex_basis(0.0).flex_grow(1.0_f32).min_width(0.0));
    stack((tick, text))
        .style(move |s| s.width_full().items_start().padding_left(indent))
        .into_any()
}

fn block_view(block: Block, ctx: Ctx) -> AnyView {
    match block {
        Block::Heading(level, spans, name) => {
            let heading = inline(spans, heading_size(level), true, &ctx);
            ctx.places.add(name, heading.id());
            heading
                .style(|s| s.width_full().padding_top(8.0))
                .into_any()
        }
        Block::Details {
            open,
            summary,
            blocks,
        } => details(open, summary, blocks, ctx),
        Block::Footnote { number, blocks } => footnote(number, blocks, &ctx),
        Block::Paragraph(spans) => inline(spans, 14.0, false, &ctx)
            .style(|s| s.width_full())
            .into_any(),
        Block::Quote { callout, blocks } => quote(callout, blocks, &ctx),
        Block::ListItem {
            depth,
            number,
            task,
            mut spans,
        } => {
            let indent = depth.saturating_sub(1) as f64 * 18.0;
            if let Some(task) = task {
                return task_item(task, spans, indent, &ctx);
            }
            let marker = match number {
                Some(n) => format!("{n}.  "),
                None => "•  ".to_string(),
            };
            spans.insert(0, plain(&marker));
            inline(spans, 14.0, false, &ctx)
                .style(move |s| s.width_full().padding_left(indent))
                .into_any()
        }
        Block::Code { language, code } => code_block(language, code),
        Block::Rule => empty()
            .style(|s| {
                s.width_full()
                    .height(1.0)
                    .margin_top(8.0)
                    .background(theme::border())
            })
            .into_any(),
        Block::Table {
            align,
            header,
            rows,
        } => table(align, header, rows, &ctx),
        Block::Image { src, alt, width } => image(&src, &alt, width, ColumnAlign::Left, &ctx),
    }
}

/// A fenced code block in the code font, coloured in the fence's language,
/// with a Copy button.
fn code_block(language: Language, code: String) -> AnyView {
    let body = code.clone();
    let highlights = e_core::syntax::highlight_lines(language, &code);
    let code_text = rich_text(move || {
        let mono: Vec<FamilyOwned> = FamilyOwned::parse_list(&theme::mono_family()).collect();
        let attrs = Attrs::new()
            .family(&mono)
            .font_size(13.0)
            .line_height(LineHeightValue::Normal(1.4))
            .color(theme::fg());
        let mut list = AttrsList::new(attrs.clone());
        let palette = theme::palette();
        let mut line_start = 0;
        for (line, spans) in body.split('\n').zip(&highlights) {
            for sp in spans {
                if let Some(color) = theme::syntax_color_in(&palette, sp.kind) {
                    let range = line_start + sp.start..line_start + sp.end;
                    list.add_span(range, attrs.clone().color(color));
                }
            }
            line_start += line.len() + 1;
        }
        let mut tl = TextLayout::new();
        tl.set_text(&body, list, None);
        tl
    })
    .selectable()
    .style(|s| s.width_full().padding(12.0));

    let copied = RwSignal::new(false);
    let copy = label(move || {
        if copied.get() {
            "Copied".to_string()
        } else {
            "Copy".to_string()
        }
    })
    .style(|s| {
        s.absolute()
            .inset_right(8.0)
            .inset_top(8.0)
            .padding_horiz(8.0)
            .padding_vert(2.0)
            .font_size(11.0)
            .color(theme::fg_dim())
            .background(theme::bg())
            .border(1.0)
            .border_color(theme::border())
            .border_radius(4.0)
            .cursor(floem::style::CursorStyle::Pointer)
            .hover(|s| s.color(theme::fg()).background(theme::bg_hover()))
    })
    .on_click_stop(move |_| {
        let _ = floem::Clipboard::set_contents(code.clone());
        copied.set(true);
        floem::action::exec_after(std::time::Duration::from_millis(1200), move |_| {
            copied.set(false)
        });
    });

    stack((code_text, copy))
        .style(|s| {
            s.width_full()
                .background(theme::bg_panel())
                .border(1.0)
                .border_color(theme::border())
                .border_radius(6.0)
        })
        .into_any()
}

fn callout_color(callout: Callout) -> Color {
    match callout {
        Callout::Note => theme::info(),
        Callout::Tip => theme::success(),
        Callout::Important => theme::keyword(),
        Callout::Warning => theme::warning(),
        Callout::Caution => theme::error(),
    }
}

/// A quote's blocks behind a rule; a callout's in its colour, under its name.
fn quote(callout: Option<Callout>, blocks: Vec<Block>, ctx: &Ctx) -> AnyView {
    let title = callout.map(|c| {
        label(move || c.title())
            .style(move |s| {
                s.font_size(13.0)
                    .font_weight(Weight::BOLD)
                    .color(callout_color(c))
            })
            .into_any()
    });
    let body = blocks.into_iter().map(|b| block_view(b, ctx.clone()));
    stack_from_iter(title.into_iter().chain(body))
        .style(move |s| {
            s.flex_col()
                .width_full()
                .gap(8.0)
                .padding_left(14.0)
                .border_left(3.0)
                .border_color(callout.map_or_else(theme::border, callout_color))
        })
        .into_any()
}

/// What stands before a block, `width` wide, on the line of its text.
fn marker(text: impl Fn() -> String + 'static, width: f64) -> impl IntoView {
    rich_text(move || layout(&[plain(&text())], 14.0, false, ColumnAlign::Left))
        .style(move |s| s.width(width).flex_shrink(0.0_f32))
}

/// A `<details>`: its summary, and what a click on that shows or hides.
fn details(open: bool, summary: Vec<Span>, blocks: Vec<Block>, mut ctx: Ctx) -> AnyView {
    let summary = if summary.is_empty() {
        vec![plain("Details")] // as browsers have it
    } else {
        summary
    };
    let key = {
        let text: String = summary.iter().map(|s| s.text.as_str()).collect();
        let mut seen = ctx.places.seen.borrow_mut();
        let n = seen.entry(text.clone()).or_default();
        *n += 1;
        (text, *n)
    };
    let folds = ctx.places.folds.clone();
    let shown = RwSignal::new(folds.borrow().get(&key).copied().unwrap_or(open));
    floem::reactive::create_effect(move |_| {
        let now = shown.get();
        let mut folds = folds.borrow_mut();
        if now == open {
            folds.remove(&key);
        } else {
            folds.insert(key.clone(), now);
        }
    });

    let arrow = marker(move || if shown.get() { "▾" } else { "▸" }.into(), 18.0);
    let title = inline(summary, 14.0, false, &ctx)
        .style(|s| s.flex_basis(0.0).flex_grow(1.0_f32).min_width(0.0));
    let row = stack((arrow, title))
        .style(|s| {
            s.width_full()
                .items_start()
                .border_radius(4.0)
                .cursor(floem::style::CursorStyle::Pointer)
                .hover(|s| s.background(theme::bg_hover()))
        })
        .on_click_stop(move |_| shown.update(|s| *s = !*s));

    ctx.places.within.push(shown);
    let body =
        stack_from_iter(blocks.into_iter().map(|b| block_view(b, ctx.clone()))).style(move |s| {
            let s = s.flex_col().width_full().gap(8.0).padding_left(18.0);
            if shown.get() {
                s
            } else {
                s.hide()
            }
        });
    stack((row, body))
        .style(|s| s.flex_col().width_full().gap(8.0))
        .into_any()
}

/// A footnote: its number, and its text beside it.
fn footnote(number: usize, blocks: Vec<Block>, ctx: &Ctx) -> AnyView {
    let mark = marker(move || format!("{number}."), 22.0);
    let blocks = blocks.into_iter().map(|b| block_view(b, ctx.clone()));
    let text = stack_from_iter(blocks).style(|s| {
        s.flex_col()
            .flex_basis(0.0)
            .flex_grow(1.0_f32)
            .min_width(0.0)
            .gap(8.0)
    });
    let note = stack((mark, text)).style(|s| s.width_full().items_start());
    ctx.places.add(anchor(&footnote_href(number)), note.id());
    note.into_any()
}

/// What a table cell holds, on its column's side.
fn cell_view(cell: TableCell, bold: bool, align: ColumnAlign, ctx: &Ctx) -> AnyView {
    let blocks = cell.into_iter().map(|block| match block {
        Block::Paragraph(spans) => inline_aligned(spans, 13.0, bold, align, ctx)
            .style(move |s| {
                let s = s.width_full();
                match align {
                    ColumnAlign::Left => s,
                    ColumnAlign::Center => s.justify_center(),
                    ColumnAlign::Right => s.justify_end(),
                }
            })
            .into_any(),
        Block::Image { src, alt, width } => image(&src, &alt, width, align, ctx),
        other => block_view(other, ctx.clone()),
    });
    stack_from_iter(blocks)
        .style(|s| {
            s.flex_col()
                .gap(4.0)
                .flex_basis(0.0)
                .flex_grow(1.0_f32)
                .min_width(0.0)
                .padding_horiz(10.0)
                .padding_vert(6.0)
        })
        .into_any()
}

/// A table: the header row bold on the panel colour, cells sharing the width.
fn table(
    align: Vec<ColumnAlign>,
    header: Vec<TableCell>,
    rows: Vec<Vec<TableCell>>,
    ctx: &Ctx,
) -> AnyView {
    let row_view = |cells: Vec<TableCell>, bold: bool, ctx: &Ctx| -> AnyView {
        let cells: Vec<AnyView> = cells
            .into_iter()
            .enumerate()
            .map(|(i, cell)| cell_view(cell, bold, align.get(i).copied().unwrap_or_default(), ctx))
            .collect();
        stack_from_iter(cells)
            .style(move |s| {
                let s = s
                    .flex_row()
                    .width_full()
                    .border_bottom(1.0)
                    .border_color(theme::border());
                if bold {
                    s.background(theme::bg_panel())
                } else {
                    s
                }
            })
            .into_any()
    };
    let mut all: Vec<AnyView> = vec![row_view(header, true, ctx)];
    for row in rows {
        all.push(row_view(row, false, ctx));
    }
    stack_from_iter(all)
        .style(|s| {
            s.flex_col()
                .width_full()
                .border(1.0)
                .border_color(theme::border())
                .border_radius(6.0)
        })
        .into_any()
}

/// A local image, scaled to the column; a remote one or a missing file shows
/// its alt text and where it was meant to come from.
fn image(src: &str, alt: &str, width: Option<u32>, align: ColumnAlign, ctx: &Ctx) -> AnyView {
    let placeholder = |why: &str| -> AnyView {
        let text = if alt.is_empty() {
            format!("🖼 {src}  ({why})")
        } else {
            format!("🖼 {alt}  —  {src}  ({why})")
        };
        label(move || text.clone())
            .style(|s| {
                s.font_size(12.0)
                    .color(theme::fg_dim())
                    .padding(10.0)
                    .border(1.0)
                    .border_color(theme::border())
                    .border_radius(6.0)
            })
            .into_any()
    };
    if src.starts_with("http://") || src.starts_with("https://") {
        return placeholder("remote image");
    }
    let path = if Path::new(src).is_absolute() {
        PathBuf::from(src)
    } else {
        match &ctx.base {
            Some(base) => base.join(src),
            None => return placeholder("no base folder"),
        }
    };
    let Ok(bytes) = std::fs::read(&path) else {
        return placeholder("not found");
    };
    let caption = alt.to_string();
    let has_caption = !caption.is_empty();
    // `<img width="120">`: that wide, and as tall as the picture's own
    // proportions make it (a width alone would stretch it).
    let size = width.zip(pixel_size(&bytes)).map(|(w, (pw, ph))| {
        let w = w as f64;
        (w, w * ph as f64 / pw.max(1) as f64)
    });
    let picture = img(move || bytes.clone()).style(move |s| {
        let s = s.max_width(Pct(100.0));
        match size {
            Some((w, h)) => s.width(w).height(h),
            None => s,
        }
    });
    let cap = label(move || caption.clone()).style(move |s| {
        let s = s.font_size(11.5).color(theme::fg_dim()).margin_top(4.0);
        if has_caption {
            s
        } else {
            s.hide()
        }
    });
    stack((picture, cap))
        .style(move |s| {
            let s = s.flex_col().width_full();
            match align {
                ColumnAlign::Left => s.items_start(),
                ColumnAlign::Center => s.items_center(),
                ColumnAlign::Right => s.items_end(),
            }
        })
        .into_any()
}

/// A PNG's or GIF's size in pixels, from its header.
fn pixel_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.len() >= 24 {
        let be = |i: usize| u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap());
        return Some((be(16), be(20)));
    }
    if bytes.starts_with(b"GIF8") && bytes.len() >= 10 {
        let le = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]) as u32;
        return Some((le(6), le(8)));
    }
    None
}

/// Render an arbitrary Markdown string as a *selectable* column of rich block
/// views, so the reader can drag-select and copy (`⌘C`) any text while keeping
/// inline formatting. Links open in the browser.
pub fn markdown_body_selectable(text: &str) -> impl IntoView {
    let blocks = markdown::parse(text);
    let ctx = Ctx {
        base: None,
        on_link: Rc::new(open_external_link),
        boxes: None,
        places: Places::default(),
    };
    dyn_stack(
        move || blocks.clone().into_iter().enumerate().collect::<Vec<_>>(),
        |(i, it)| crate::row_key::row_key(*i, it),
        move |(_, block)| block_view(block, ctx.clone()),
    )
    .style(|s| s.flex_col().width_full().gap(8.0))
}

/// A URL goes to the browser (or mail client); anything else is left alone.
fn open_external_link(href: &str) {
    if href.starts_with("http://") || href.starts_with("https://") || href.starts_with("mailto:") {
        crate::platform::open_url(href);
    }
}

fn is_markdown(state: AppState) -> bool {
    state
        .active_buffer()
        .map(|b| b.file.language == Language::Markdown)
        .unwrap_or(false)
}

/// What the editor shows of its text.
fn editor_view(ed: &floem::views::editor::Editor) -> EditorView {
    let vp = ed.viewport.get();
    let line_h = (ed.line_height(0) as f64).max(1.0);
    // The row at the top, of the many a wrapped line can have.
    let line = ed.screen_lines.with(|lines| {
        lines
            .iter_line_info()
            .take_while(|row| row.vline_y <= vp.y0)
            .last()
            .map_or(vp.y0 / line_h, |row| {
                let rows = row.vline_info.line_count.max(1) as f64;
                let at = row.vline_info.rvline;
                let into = ((vp.y0 - row.vline_y) / line_h).clamp(0.0, 1.0);
                at.line as f64 + (at.line_index as f64 + into) / rows
            })
    });
    let total = (ed.last_vline().get() + 1) as f64 * line_h;
    EditorView {
        line,
        y: vp.y0,
        max: total - vp.height(),
        height: vp.height(),
    }
}

/// How far to scroll the editor for what the preview shows at `y` of `max`.
fn editor_place(
    ed: &floem::views::editor::Editor,
    view: EditorView,
    anchors: &Anchors,
    y: f64,
    max: f64,
) -> f64 {
    use floem::views::editor::visual_line::VLine;
    let line_h = (ed.line_height(0) as f64).max(1.0);
    let rows = ed.last_vline().get() + 1;
    let lines = ed.num_lines();
    let first_row = |line: usize| match line < lines {
        true => ed.vline_of_line(line).get(),
        false => rows,
    };
    let y_of = |line: f64| {
        let (top, end) = (first_row(line as usize), first_row(line as usize + 1));
        (top as f64 + line.fract() * end.saturating_sub(top) as f64) * line_h
    };
    let rows_from = |from: f64| {
        ed.iter_vlines(false, VLine((from / line_h) as usize))
            .map(|row| {
                let into = row.rvline.line_index as f64 / row.line_count.max(1) as f64;
                (
                    row.vline.get() as f64 * line_h,
                    row.rvline.line as f64 + into,
                )
            })
            .chain([(rows as f64 * line_h, lines as f64)])
            .collect()
    };
    matching(anchors, y, max, view, y_of, rows_from)
}

/// Scroll the editor, once: its `scroll_to` is also what a split starts with.
fn scroll_editor(ed: &floem::views::editor::Editor, y: f64) {
    let x = ed.viewport.get_untracked().x0;
    ed.scroll_to.set(Some(floem::kurbo::Vec2::new(x, y)));
    ed.scroll_to.set(None);
}

impl AppState {
    /// A link clicked in the preview: a URL opens outside, a relative file (a
    /// sibling `.md`, say) opens in the editor, at the heading named after a `#`.
    pub fn follow_markdown_link(&self, href: &str, base: Option<&Path>) {
        if href.starts_with("http://")
            || href.starts_with("https://")
            || href.starts_with("mailto:")
        {
            open_external_link(href);
            return;
        }
        let (target, heading) = href.split_once('#').unwrap_or((href, ""));
        if target.is_empty() {
            return; // in the document itself, which the preview sees to
        }
        let resolve = |target: &str| match base {
            Some(b) => Some(b.join(target)), // `target` itself if absolute
            None => Path::new(target).is_absolute().then(|| target.into()),
        };
        let Some(mut path) = resolve(target) else {
            return;
        };
        if !path.exists() {
            // `my%20notes.md`
            path = resolve(&markdown::unescape(target)).unwrap_or(path);
        }
        if path.is_file() {
            let line = (!heading.is_empty()).then(|| self.markdown_heading(&path, heading));
            match line.flatten() {
                Some(line) => self.jump_to_line(&path, line + 1, 1),
                None => self.open_path(path),
            }
        } else if path.is_dir() {
            self.open_project(path);
        } else {
            Self::notify(&format!("{} doesn't exist", path.display()));
        }
    }

    /// The line `#name` is a link to in the Markdown file at `path`, as it is
    /// in its tab if it has one.
    fn markdown_heading(&self, path: &Path, name: &str) -> Option<usize> {
        use floem::views::editor::text::Document;
        if Language::from_path(path) != Language::Markdown {
            return None;
        }
        let text = match self.buffer_for(path) {
            Some(buf) => buf.doc.text().to_string(),
            None => std::fs::read_to_string(path).ok()?,
        };
        markdown::parse_placed(&text).line_of(name)
    }
}

/// The preview pane: beside the editor when `⌘⇧M` is on and the active file
/// is Markdown, re-rendered as the text changes, scrolled with the editor.
pub fn markdown_preview(state: AppState) -> impl IntoView {
    let visible = move || state.editor.md_preview.get() && is_markdown(state);

    // Re-render when the text has changed and typing has paused — not on
    // every keystroke, and not on caret moves, which bump `cache_rev` too.
    // Each render re-parses the document and rebuilds every block.
    let rendered = RwSignal::new(0u64);
    let pending = Rc::new(Cell::new(0u64));
    // A box was clicked: show it ticked at once.
    let ticked = Rc::new(Cell::new(false));
    let at_once = ticked.clone();
    floem::reactive::create_effect(move |last: Option<(u64, u64)>| {
        use floem::views::editor::text::Document;
        let Some(b) = state.active_buffer() else {
            return (0, 0);
        };
        b.doc.cache_rev().get();
        let now = (b.id, b.doc.rev());
        if last.is_some_and(|(id, rev)| id == now.0 && rev != now.1) {
            let g = pending.get() + 1;
            pending.set(g);
            let pending = pending.clone();
            let pause = if at_once.take() { 0 } else { 180 };
            floem::action::exec_after(std::time::Duration::from_millis(pause), move |_| {
                if pending.get() == g {
                    rendered.update(|r| *r += 1);
                }
            });
        }
        now
    });

    // Where the preview is, for the buffer it was last built for.
    let place: Rc<RefCell<Place>> = Rc::default();

    dyn_container(
        move || {
            let on = visible();
            let id = state.active_buffer().map(|b| b.id).unwrap_or(0);
            (on, rendered.get(), id)
        },
        move |(on, _rev, _id)| {
            state.editor.md_shown.set(None);
            if !on {
                place.take();
                return empty().into_any();
            }
            let Some(buf) = state.active_buffer() else {
                return empty().into_any();
            };
            use floem::views::editor::text::Document;
            let text = buf.doc.text().to_string();
            let rev = buf.doc.rev();
            let base: Option<PathBuf> = buf
                .file
                .path
                .as_ref()
                .and_then(|p| p.parent().map(Path::to_path_buf));
            let link_base = base.clone();
            let text: Rc<str> = text.into();
            let drawn: Rc<RefCell<Vec<(Task, ViewId)>>> = Rc::default();
            let boxes = Boxes {
                on_tick: {
                    let (text, ticked) = (text.clone(), ticked.clone());
                    let editor = buf.editor;
                    Rc::new(move |at| {
                        ticked.set(true);
                        let ed = editor.get_untracked();
                        let y = ed.as_ref().map(|ed| ed.viewport.get_untracked().y0);
                        state.markdown_flip_task(&text, at);
                        ticked.set(false);
                        // A change to the text brings the editor to its caret,
                        // which can be far from the box.
                        if let (Some(ed), Some(y)) = (ed, y) {
                            scroll_editor(&ed, y);
                        }
                        // The click took the keyboard: ⌘Z is the editor's.
                        state.editor.focus_pulse.update(|n| *n += 1);
                    })
                },
                drawn: drawn.clone(),
            };
            let follow = {
                let mut place = place.borrow_mut();
                if place.buffer != buf.id {
                    *place = Place {
                        buffer: buf.id,
                        ..Default::default()
                    };
                }
                place.follow.borrow_mut().rebuilt();
                place.follow.clone()
            };
            let places = Places {
                folds: place.borrow().folds.clone(),
                ..Default::default()
            };
            let placed = Rc::new(markdown::parse_placed(&text));
            // Bumped when the blocks have been laid out, and when the reader
            // scrolls or follows a link; `goal` is where to, until it has been laid out.
            let laid_out = RwSignal::new(0u64);
            let goal: Rc<RefCell<Option<Goal>>> = Rc::default();
            let ctx = Ctx {
                base,
                on_link: {
                    let (places, placed, goal) = (places.clone(), placed.clone(), goal.clone());
                    Rc::new(move |href| match href.strip_prefix('#') {
                        Some(name) => match places.find(name, &placed) {
                            Some(found) => {
                                goal.replace(Some(found));
                                laid_out.update(|n| *n += 1);
                                // The keyboard stays the editor's, as for a box.
                                state.editor.focus_pulse.update(|n| *n += 1);
                            }
                            None => {
                                let name = markdown::unescape(name);
                                AppState::notify(&format!("There is no heading #{name} here"));
                            }
                        },
                        None => state.follow_markdown_link(href, link_base.as_deref()),
                    })
                },
                boxes: Some(boxes),
                places: places.clone(),
            };
            let (blocks, sources): (Vec<Block>, Vec<Range<usize>>) =
                placed.blocks.iter().cloned().unzip();
            let lines = text.split('\n').count();
            let anchors: Rc<RefCell<Anchors>> = Rc::default();

            let list = dyn_stack(
                move || blocks.clone().into_iter().enumerate().collect::<Vec<_>>(),
                |(i, it)| crate::row_key::row_key(*i, it),
                move |(_, block)| block_view(block, ctx.clone()),
            )
            .style(|s| {
                s.flex_col()
                    .width_full()
                    .max_width(820.0)
                    .gap(10.0)
                    .padding(28.0)
            });
            let list_id = list.id();
            let list = list.on_resize({
                let anchors = anchors.clone();
                move |rect| {
                    let drawn = list_id.children().into_iter().map(|id| {
                        let l = id.get_layout().unwrap_or_default();
                        let top = l.location.y as f64;
                        (top, top + l.size.height as f64)
                    });
                    *anchors.borrow_mut() =
                        Anchors::new(sources.iter().cloned().zip(drawn), lines, rect.height());
                    laid_out.update(|n| *n += 1);
                }
            });

            let view = scroll(list);
            let pane = view.id();
            // How far the preview can scroll.
            let max = move || {
                let height = |id: ViewId| id.get_size().unwrap_or_default().height;
                (height(list_id) - height(pane)).max(0.0)
            };
            state.editor.md_shown.set(Some(Shown {
                pane,
                anchors: anchors.clone(),
                follow: follow.clone(),
                boxes: drawn,
            }));
            let scrolled = follow.clone();
            view.style(|s| s.size_full().background(theme::bg()))
                .on_scroll(move |shown| {
                    let by_reader = scrolled.borrow_mut().scrolled(shown.y0, max());
                    if by_reader {
                        laid_out.update(|n| *n += 1); // for the editor to follow
                    }
                })
                .scroll_to(move || {
                    let editor = buf.editor.get()?;
                    let ed = editor_view(&editor);
                    if laid_out.get() == 0 {
                        return None;
                    }
                    let mut follow = follow.borrow_mut();
                    let y = synced(&anchors.borrow(), ed, max());
                    let mut to = follow.place(ed.y, y, max());
                    let there = match &*goal.borrow() {
                        Some(Goal::View(name)) => places.y_of(name, list_id),
                        Some(Goal::Line(line)) => Some(anchors.borrow().y_of(*line as f64)),
                        None => None,
                    };
                    if let Some(y) = there {
                        goal.take();
                        to = follow.go(y, max());
                    }
                    if buf.doc.rev() != rev {
                        follow.stay(); // about to be built anew
                    }
                    if follow.leads() {
                        let matching = editor_place(&editor, ed, &anchors.borrow(), to, max());
                        let sent = follow.send(ed.y, matching);
                        drop(follow);
                        if let Some(y) = sent {
                            scroll_editor(&editor, y);
                        }
                    }
                    Some(Point::new(0.0, to))
                })
                .into_any()
        },
    )
    .style(move |s| {
        let s = s
            .height_full()
            .width(Pct(50.0))
            .min_width(0.0)
            .flex_shrink(0.0_f32)
            .border_left(1.0)
            .border_color(theme::border())
            .background(theme::bg());
        if visible() {
            s
        } else {
            s.hide()
        }
    })
}

#[cfg(test)]
mod layout_tests {
    use super::{layout, markdown, Block, ColumnAlign};

    /// Where each drawn line starts.
    fn line_starts(source: &str, align: ColumnAlign, width: Option<f32>) -> Vec<f32> {
        let Block::Paragraph(spans) = &markdown::parse(source)[0] else {
            panic!("not a paragraph: {source}")
        };
        let mut tl = layout(spans, 13.0, false, align);
        if let Some(w) = width {
            tl.set_size(w, f32::MAX);
        }
        tl.layout_runs()
            .map(|run| run.glyphs.first().map_or(0.0, |g| g.x))
            .collect()
    }

    #[test]
    fn cells_align_every_line_and_break_only_where_told() {
        for align in [ColumnAlign::Left, ColumnAlign::Center, ColumnAlign::Right] {
            for source in ["12", "A **bold** cell of `text`", "Æøå, 1 234,50 kr"] {
                assert_eq!(
                    line_starts(source, align, None).len(),
                    1,
                    "{source} {align:?}"
                );
            }
        }
        let source = "a much longer line<br>1";
        let left = line_starts(source, ColumnAlign::Left, None);
        let center = line_starts(source, ColumnAlign::Center, None);
        let right = line_starts(source, ColumnAlign::Right, None);
        assert_eq!((left.len(), center.len(), right.len()), (2, 2, 2));
        assert!(
            left[1] < center[1] && center[1] < right[1],
            "{left:?} {center:?} {right:?}"
        );
        // Wrapped to a narrow column, too.
        let narrow = line_starts(
            "some words that wrap in a cell",
            ColumnAlign::Right,
            Some(70.0),
        );
        assert!(
            narrow.len() > 1 && narrow.iter().any(|x| *x > 0.0),
            "{narrow:?}"
        );
    }
}

#[cfg(test)]
mod pixel_size_tests {
    #[test]
    fn reads_png_and_gif_headers() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend(512u32.to_be_bytes());
        png.extend(256u32.to_be_bytes());
        assert_eq!(super::pixel_size(&png), Some((512, 256)));
        let gif = b"GIF89a\x40\x01\xf0\x00";
        assert_eq!(super::pixel_size(gif), Some((320, 240)));
        assert_eq!(super::pixel_size(b"<svg"), None);
    }
}
