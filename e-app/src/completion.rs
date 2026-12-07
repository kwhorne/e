//! Completion + hover popups (driven by the LSP layer).

use floem::kurbo::Point;
use floem::peniko::Color;
use floem::reactive::{RwSignal, SignalGet, SignalUpdate};
use floem::views::{dyn_stack, label, scroll, stack, Decorators};
use floem::IntoView;
use lsp_types::{CompletionItem, CompletionItemKind};

use crate::state::AppState;
use crate::theme;

const MAX_ROWS: usize = 50;

/// Reactive state for the completion popup.
#[derive(Clone, Copy)]
pub struct Completion {
    pub open: RwSignal<bool>,
    pub items: RwSignal<Vec<CompletionItem>>,
    pub selected: RwSignal<usize>,
    pub anchor: RwSignal<Point>,
    pub buffer_id: RwSignal<Option<u64>>,
    /// Byte offset where the replaced word starts.
    pub start_offset: RwSignal<usize>,
    /// Bumped per request (and on close); a result for an older generation is
    /// dropped, so a slow server can't overwrite what a newer keystroke showed.
    pub gen: RwSignal<u64>,
    /// Where the caret was when the items shown were asked for: a server's
    /// edit range ends relative to it.
    pub asked_at: RwSignal<usize>,
    /// A snippet being filled in, Tab by Tab.
    pub snippet: RwSignal<Option<crate::snippets::Session>>,
    /// Where a completion just accepted left the caret `(buffer, offset)`:
    /// the edit it made isn't typing, and mustn't open the popup again.
    pub accepted_at: RwSignal<Option<(u64, usize)>>,
}

impl Completion {
    pub fn new() -> Self {
        Self {
            open: RwSignal::new(false),
            items: RwSignal::new(Vec::new()),
            selected: RwSignal::new(0),
            anchor: RwSignal::new(Point::ZERO),
            buffer_id: RwSignal::new(None),
            start_offset: RwSignal::new(0),
            gen: RwSignal::new(0),
            asked_at: RwSignal::new(0),
            snippet: RwSignal::new(None),
            accepted_at: RwSignal::new(None),
        }
    }
}

/// Reactive state for the signature-help popup.
#[derive(Clone, Copy)]
pub struct SignatureState {
    pub open: RwSignal<bool>,
    pub label: RwSignal<String>,
    /// Char range of the active parameter within `label`.
    pub active: RwSignal<Option<(usize, usize)>>,
    pub anchor: RwSignal<Point>,
}

impl SignatureState {
    pub fn new() -> Self {
        Self {
            open: RwSignal::new(false),
            label: RwSignal::new(String::new()),
            active: RwSignal::new(None),
            anchor: RwSignal::new(Point::ZERO),
        }
    }
}

/// Reactive state for the hover popup.
#[derive(Clone, Copy)]
pub struct HoverState {
    pub open: RwSignal<bool>,
    pub text: RwSignal<String>,
    pub anchor: RwSignal<Point>,
}

impl HoverState {
    pub fn new() -> Self {
        Self {
            open: RwSignal::new(false),
            text: RwSignal::new(String::new()),
            anchor: RwSignal::new(Point::ZERO),
        }
    }
}

fn kind_icon(kind: Option<CompletionItemKind>) -> (&'static str, Color) {
    match kind {
        Some(CompletionItemKind::FUNCTION) | Some(CompletionItemKind::METHOD) => {
            ("ƒ", theme::info())
        }
        Some(CompletionItemKind::VARIABLE) | Some(CompletionItemKind::FIELD) => {
            ("$", theme::error())
        }
        Some(CompletionItemKind::CLASS)
        | Some(CompletionItemKind::INTERFACE)
        | Some(CompletionItemKind::STRUCT)
        | Some(CompletionItemKind::ENUM) => ("C", theme::warning()),
        Some(CompletionItemKind::CONSTANT) | Some(CompletionItemKind::ENUM_MEMBER) => {
            ("π", theme::number())
        }
        Some(CompletionItemKind::KEYWORD) => ("k", theme::keyword()),
        Some(CompletionItemKind::SNIPPET) => ("▢", theme::success()),
        _ => ("•", theme::fg_dim()),
    }
}

pub fn completion_popup(state: AppState) -> impl IntoView {
    let comp = state.completion;

    let rows = dyn_stack(
        move || {
            comp.items
                .get()
                .into_iter()
                .take(MAX_ROWS)
                .enumerate()
                .collect::<Vec<_>>()
        },
        // By content too: a row is drawn once, so a new list with an item at
        // the same place must make a new row, not keep the old one's text.
        |(i, item)| (*i, item.label.clone(), item.detail.clone()),
        move |(i, item)| {
            let (icon, color) = kind_icon(item.kind);
            let lbl = item.label.clone();
            let detail = item.detail.clone().unwrap_or_default();
            stack((
                label(move || icon.to_string()).style(move |s| s.width(16.0).color(color)),
                label(move || lbl.clone())
                    .style(|s| s.color(theme::fg()).flex_grow(1.0_f32).text_ellipsis()),
                label(move || detail.clone())
                    .style(|s| s.color(theme::fg_dim()).text_ellipsis().max_width(140.0)),
            ))
            .style(move |s| {
                let s = s
                    .items_center()
                    .gap(8.0)
                    .height(22.0)
                    .width_full()
                    .padding_horiz(8.0)
                    .cursor(floem::style::CursorStyle::Pointer);
                if comp.selected.get() == i {
                    s.background(theme::bg_active())
                } else {
                    s.hover(|s| s.background(theme::bg_hover()))
                }
            })
            // Click to insert: select this row then accept it. The rows aren't
            // keyboard-focusable, so the editor keeps focus after the click.
            .on_click_stop(move |_| {
                comp.selected.set(i);
                // The console owns the popup via a sentinel buffer id; route to
                // its own accept path (the buffer-based one can't resolve it).
                if comp.buffer_id.get_untracked() == Some(crate::completion_state::CONSOLE_COMP_ID)
                {
                    state.accept_console_completion();
                } else {
                    state.accept_completion();
                }
            })
        },
    )
    .style(|s| s.flex_col().width_full());

    scroll(rows).style(move |s| {
        let anchor = comp.anchor.get();
        let s = s
            .absolute()
            .inset_left(anchor.x)
            .inset_top(anchor.y + 4.0)
            .width(420.0)
            .max_height(240.0)
            .background(theme::bg_panel())
            .border(1.0)
            .border_color(theme::border())
            .border_radius(6.0);
        if comp.open.get() && !comp.items.get().is_empty() {
            s
        } else {
            s.hide()
        }
    })
}

pub fn signature_popup(state: AppState) -> impl IntoView {
    let sig = state.signature;

    let before = label(move || {
        let l = sig.label.get();
        match sig.active.get() {
            Some((s, _)) => l.chars().take(s).collect(),
            None => l,
        }
    })
    .style(|s| s.color(theme::fg_dim()));

    let active = label(move || {
        let l = sig.label.get();
        match sig.active.get() {
            Some((s, e)) => l.chars().skip(s).take(e.saturating_sub(s)).collect(),
            None => String::new(),
        }
    })
    .style(|s| s.color(theme::accent()));

    let after = label(move || {
        let l = sig.label.get();
        match sig.active.get() {
            Some((_, e)) => l.chars().skip(e).collect(),
            None => String::new(),
        }
    })
    .style(|s| s.color(theme::fg_dim()));

    stack((before, active, after)).style(move |s| {
        let anchor = sig.anchor.get();
        let s = s
            .absolute()
            .inset_left(anchor.x)
            .inset_top(anchor.y)
            .items_center()
            .padding_horiz(8.0)
            .height(24.0)
            .font_family(theme::mono_family())
            .font_size(13.0)
            .background(theme::bg_panel())
            .border(1.0)
            .border_color(theme::border())
            .border_radius(6.0);
        if sig.open.get() && !sig.label.get().is_empty() {
            s
        } else {
            s.hide()
        }
    })
}

pub fn hover_popup(state: AppState) -> impl IntoView {
    let hover = state.hover;

    label(move || hover.text.get())
        .style(move |s| {
            let anchor = hover.anchor.get();
            let s = s
                .absolute()
                .inset_left(anchor.x)
                .inset_top(anchor.y + 4.0)
                .max_width(520.0)
                .padding(8.0)
                .background(theme::bg_panel())
                .color(theme::fg())
                .border(1.0)
                .border_color(theme::border())
                .border_radius(6.0);
            if hover.open.get() && !hover.text.get().is_empty() {
                s
            } else {
                s.hide()
            }
        })
        .on_event_stop(floem::event::EventListener::PointerDown, |_| {})
}
