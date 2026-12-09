//! The bottom status bar — reflects the active buffer.

use floem::peniko::Color;
use floem::reactive::SignalGet;
use floem::views::editor::text::Document;
use floem::views::{label, stack, Decorators};
use floem::IntoView;

use crate::state::AppState;
use crate::theme;

/// Colour for a language server that isn't running (missing, crashed, given up).
fn lsp_warn() -> Color {
    theme::warning()
}

pub fn status_bar(state: AppState) -> impl IntoView {
    let left = label(move || match state.active_buffer() {
        Some(b) => {
            let mark = if b.dirty.get() { " ●" } else { "" };
            format!("{}{mark}", b.file.display_name())
        }
        None => String::new(),
    });

    let position = label(move || match state.cursor_info() {
        Some((line, col, sel)) if sel > 0 => format!("Ln {line}, Col {col}  ({sel} sel)"),
        Some((line, col, _)) => format!("Ln {line}, Col {col}"),
        None => String::new(),
    });

    let diags = label(move || {
        let (errors, warnings) = state.active_diagnostic_counts();
        if errors == 0 && warnings == 0 {
            String::new()
        } else {
            format!("⨯ {errors}   ⚠ {warnings}")
        }
    });

    let language = label(move || match state.active_buffer() {
        Some(b) => b.file.language.name().to_string(),
        None => String::new(),
    });

    // Language-server health for the active file: `intelephense ✓`, or what it
    // is busy with, or why it isn't there. Click to (re)start what's down.
    let lsp = label(move || state.lsp_status().map(|(text, _)| text).unwrap_or_default())
        .style(move |s| {
            let ok = state.lsp_status().map(|(_, ok)| ok).unwrap_or(true);
            let s = s
                .cursor(floem::style::CursorStyle::Pointer)
                .text_ellipsis()
                .max_width(320.0)
                .hover(|s| s.color(theme::fg()));
            if ok {
                s
            } else {
                s.color(lsp_warn())
            }
        })
        .on_click_stop(move |_| state.retry_lsp_for_active());

    let branch = label(move || {
        state
            .git
            .branch
            .get()
            .map(|b| format!("⎇ {b}"))
            .unwrap_or_default()
    });

    // What one level of indentation is in the active file (from its
    // EditorConfig, its content, or its language), not just the setting.
    let indent = label(move || {
        use floem::views::editor::core::indent::IndentStyle;
        match state.active_buffer().map(|b| b.doc.indent_style()) {
            Some(IndentStyle::Tabs) => "Tabs".to_string(),
            Some(IndentStyle::Spaces(n)) => format!("Spaces: {n}"),
            None => format!("Spaces: {}", state.settings.get().tab_width),
        }
    });

    let line_ending = label(move || match state.active_buffer() {
        Some(b) if b.doc.text().to_string().contains("\r\n") => "CRLF".to_string(),
        Some(_) => "LF".to_string(),
        None => String::new(),
    })
    .style(|s| {
        s.cursor(floem::style::CursorStyle::Pointer)
            .hover(|s| s.color(theme::fg()))
    })
    .popout_menu(move || {
        floem::menu::Menu::new("Line endings")
            .entry(floem::menu::MenuItem::new("LF").action(move || state.set_line_ending(false)))
            .entry(floem::menu::MenuItem::new("CRLF").action(move || state.set_line_ending(true)))
    });

    let encoding = label(move || {
        state
            .active_buffer()
            .map(|b| b.encoding.get())
            .unwrap_or_default()
    });

    let blame = label(move || {
        state.editor.blame_rev.get();
        state.cursor_info(); // re-render on caret movement
        state.active_line_blame().unwrap_or_default()
    })
    .style(|s| s.color(theme::fg_dim()).text_ellipsis().max_width(360.0));

    let right = stack((
        diags,
        lsp,
        branch,
        position,
        indent,
        line_ending,
        encoding,
        language,
    ))
    .style(|s| s.items_center().gap(14.0));

    let agent_mark = label(move || match state.agent.mark.get() {
        Some((p, line)) => format!(
            "🤖 {}:{}",
            p.file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default(),
            line + 1
        ),
        None => String::new(),
    })
    .style(move |s| {
        let s = s
            .color(theme::accent())
            .text_ellipsis()
            .max_width(240.0)
            .cursor(floem::style::CursorStyle::Pointer);
        if state.agent.mark.get().is_some() {
            s
        } else {
            s.hide()
        }
    })
    .on_click_stop(move |_| state.jump_to_agent_mark());

    let tests = crate::test_on_save::save_run_status(state);
    let caught = crate::caught::caught_status(state);

    let left = stack((left, caught, tests, blame, agent_mark))
        .style(|s| s.items_center().gap(14.0).min_width(0.0));

    stack((left, right)).style(|s| {
        s.height(24.0)
            .width_full()
            .items_center()
            .justify_between()
            .padding_horiz(10.0)
            .background(theme::bg_panel())
            .border_top(1.0)
            .border_color(theme::border())
            .color(theme::fg_dim())
    })
}
