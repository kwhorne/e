//! Bottom "Problems" panel — LSP diagnostics across all open files.

use floem::peniko::Color;
use floem::views::{dyn_stack, label, scroll, stack, Decorators};
use floem::IntoView;
use lsp_types::DiagnosticSeverity;

use crate::state::AppState;
use crate::theme;

fn severity_color(severity: Option<DiagnosticSeverity>) -> Color {
    match severity {
        Some(DiagnosticSeverity::ERROR) => theme::error(),
        Some(DiagnosticSeverity::WARNING) => theme::warning(),
        _ => theme::info(),
    }
}

/// One rendered row: a file header or a diagnostic line.
#[derive(Clone)]
enum Row {
    Header(String, usize, usize),
    Item {
        uri: String,
        line: u32,
        col: u32,
        msg: String,
        severity: Option<DiagnosticSeverity>,
    },
}

impl Row {
    /// What the row shows, as an identity for the list.
    fn key(&self) -> String {
        match self {
            Row::Header(rel, errors, warnings) => format!("{rel}\u{1}{errors}\u{1}{warnings}"),
            Row::Item {
                uri,
                line,
                col,
                msg,
                severity,
            } => format!("{uri}\u{1}{line}\u{1}{col}\u{1}{msg}\u{1}{severity:?}"),
        }
    }
}

fn rows(state: AppState) -> Vec<Row> {
    let mut rows = Vec::new();
    for (uri, diags) in state.all_diagnostics() {
        let errors = diags
            .iter()
            .filter(|d| d.severity == Some(DiagnosticSeverity::ERROR))
            .count();
        let warnings = diags
            .iter()
            .filter(|d| d.severity == Some(DiagnosticSeverity::WARNING))
            .count();
        rows.push(Row::Header(state.rel_path(&uri), errors, warnings));
        for d in diags {
            rows.push(Row::Item {
                uri: uri.clone(),
                line: d.range.start.line,
                col: d.range.start.character,
                msg: d.message.replace('\n', " "),
                severity: d.severity,
            });
        }
    }
    rows
}

pub fn problems_panel(state: AppState) -> impl IntoView {
    let header =
        label(move || format!("PROBLEMS · {}", state.total_diagnostic_count())).style(|s| {
            s.height(26.0)
                .width_full()
                .items_center()
                .padding_horiz(10.0)
                .font_size(11.0)
                .color(theme::fg_dim())
                .border_bottom(1.0)
                .border_color(theme::border())
        });

    let list = dyn_stack(
        move || rows(state).into_iter().enumerate().collect::<Vec<_>>(),
        // By content too: keyed by position alone, a row kept showing the
        // message it was built with after the list beneath it changed.
        |(i, row)| (*i, row.key()),
        move |(_, row)| match row {
            Row::Header(rel, errors, warnings) => {
                label(move || format!("{rel}   ⨯ {errors}  ⚠ {warnings}"))
                    .style(|s| {
                        s.height(24.0)
                            .width_full()
                            .items_center()
                            .padding_horiz(10.0)
                            .font_size(12.0)
                            .color(theme::fg())
                            .background(theme::bg_panel())
                    })
                    .into_any()
            }
            Row::Item {
                uri,
                line,
                col,
                msg,
                severity,
            } => {
                let color = severity_color(severity);
                let uri_click = uri.clone();
                let msg_text = msg.clone();
                let uri_menu = uri.clone();
                label(move || format!("{}:{}  {msg}", line + 1, col + 1))
                    .style(move |s| {
                        s.height(22.0)
                            .width_full()
                            .items_center()
                            .padding_left(28.0)
                            .padding_right(10.0)
                            .text_ellipsis()
                            .color(color)
                            .cursor(floem::style::CursorStyle::Pointer)
                            .hover(|s| s.background(theme::bg_hover()))
                    })
                    .on_click_stop(move |_| state.jump_to(&uri_click, line as usize, col as usize))
                    .context_menu(move || {
                        let file = uri_menu
                            .strip_prefix("file://")
                            .unwrap_or(&uri_menu)
                            .to_string();
                        let msg = msg_text.clone();
                        floem::menu::Menu::new("").entry(
                            floem::menu::MenuItem::new("Fix with AI agent").action(move || {
                                state.send_to_agent(&format!(
                                    "Fix this problem in {file} at line {}: {msg}",
                                    line + 1
                                ));
                            }),
                        )
                    })
                    .into_any()
            }
        },
    )
    .style(|s| s.flex_col().width_full());

    stack((
        header,
        scroll(list).style(|s| s.flex_grow(1.0_f32).width_full()),
    ))
    .style(move |s| {
        let s = s
            .flex_col()
            .width_full()
            .height(160.0)
            .background(theme::bg())
            .border_top(1.0)
            .border_color(theme::border());
        if state.total_diagnostic_count() == 0 {
            s.hide()
        } else {
            s
        }
    })
}

/// What the language servers and linters report, and the code actions on it.
///
/// `Copy`, like `AppState`: signals and handles only.
#[derive(Clone, Copy)]
pub struct Problems {
    /// Diagnostics keyed by `file://` URI.
    /// Merged view: uri -> diagnostics from every server. Readers use this.
    pub by_file:
        floem::reactive::RwSignal<std::collections::HashMap<String, Vec<lsp_types::Diagnostic>>>,
    /// Per-server storage behind [`Self::diagnostics`], keyed `(server id, uri)`,
    /// so two servers publishing for the same file don't clobber each other.
    pub by_server: floem::reactive::RwSignal<
        std::collections::HashMap<(String, String), Vec<lsp_types::Diagnostic>>,
    >,
    /// LSP code actions (quick fixes / refactors) offered at the cursor, and
    /// whether the picker is open.
    pub code_actions: floem::reactive::RwSignal<Vec<e_lsp::CodeActionItem>>,
    /// The open documents' versions when those were asked for.
    pub code_actions_at: floem::reactive::RwSignal<std::collections::HashMap<String, i64>>,
    pub code_actions_open: floem::reactive::RwSignal<bool>,
    /// Agents waiting for fresh diagnostics on a file they just wrote.
    pub waiters: floem::reactive::RwSignal<Vec<crate::state::DiagWaiter>>,
}
