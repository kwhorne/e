//! A breadcrumb bar: the active file's path plus the symbol at the cursor,
//! and for a Markdown file a Preview switch at the right.

use floem::reactive::{SignalGet, SignalWith};
use floem::views::{label, stack, Decorators};
use floem::IntoView;

use e_core::language::Language;

use crate::state::AppState;
use crate::theme;

pub fn breadcrumbs(state: AppState) -> impl IntoView {
    let path = label(move || {
        let Some(buf) = state.active_buffer() else {
            return String::new();
        };

        // Relative path, shown as " › "-separated segments.
        let root = state.root.get();
        let path = buf
            .file
            .path
            .as_ref()
            .map(|p| {
                p.strip_prefix(&root)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .replace('/', "  ›  ")
            })
            .unwrap_or_else(|| buf.file.display_name());

        // Nearest enclosing symbol (deepest preceding outline entry).
        if let Some(editor) = buf.editor.get() {
            let line = editor.offset_to_line_col(editor.cursor.get().offset()).0;
            let sym = state.outline.with(|outline| {
                outline
                    .iter()
                    .rfind(|s| (s.line as usize) <= line)
                    .map(|s| s.name.clone())
            });
            if let Some(sym) = sym {
                return format!("{path}  ›  {sym}");
            }
        }
        path
    })
    .style(|s| s.flex_grow(1.0_f32).min_width(0.0).text_ellipsis());

    stack((path, preview_switch(state))).style(|s| {
        s.height(24.0)
            .width_full()
            .items_center()
            .padding_left(12.0)
            .padding_right(6.0)
            .font_size(12.0)
            .color(theme::fg_dim())
            .background(theme::bg())
            .border_bottom(1.0)
            .border_color(theme::border())
    })
}

/// Shows and hides the Markdown preview (as ⌘⇧M does); only there for a
/// Markdown file, and lit while the preview is open.
fn preview_switch(state: AppState) -> impl IntoView {
    let markdown = move || {
        state
            .active_buffer()
            .is_some_and(|b| b.file.language == Language::Markdown)
    };
    let on = move || state.editor.md_preview.get();
    label(move || {
        if on() {
            "◧ Preview: on"
        } else {
            "◧ Preview: off"
        }
    })
    .on_click_stop(move |_| state.toggle_md_preview())
    .style(move |s| {
        let s = s
            .padding_horiz(8.0)
            .padding_vert(1.0)
            .border_radius(4.0)
            .border(1.0)
            .font_size(11.0)
            .cursor(floem::style::CursorStyle::Pointer)
            .hover(|s| s.background(theme::bg_hover()).color(theme::fg()));
        let s = if on() {
            s.color(theme::accent()).border_color(theme::accent())
        } else {
            s.color(theme::fg_dim()).border_color(theme::border())
        };
        if markdown() {
            s
        } else {
            s.hide()
        }
    })
}
