//! Live `laravel.log` panel: tails the log, colours levels, and makes stack
//! frames clickable to jump to the file:line.

use floem::peniko::Color;
use floem::reactive::{SignalGet, SignalUpdate, SignalWith};
use floem::views::{dyn_stack, label, scroll, stack, Decorators};
use floem::IntoView;

use crate::state::AppState;
use crate::theme;
fn red() -> Color {
    theme::error()
}
fn yellow() -> Color {
    theme::warning()
}

/// Parse a PHP stack-trace frame `#N /abs/File.php(123): …` → `(path, line)`.
fn parse_frame(line: &str) -> Option<(String, usize)> {
    let t = line.trim_start();
    if !t.starts_with('#') {
        return None;
    }
    let popen = line.find(".php(")? + 4; // index of '('
    let pathstart = line[..popen].rfind(' ').map(|i| i + 1).unwrap_or(0);
    let path = line[pathstart..popen].to_string();
    let after = &line[popen + 1..];
    let close = after.find(')')?;
    let ln: usize = after[..close].parse().ok()?;
    Some((path, ln))
}

fn line_color(line: &str) -> Color {
    if line.contains(".ERROR") || line.contains(".CRITICAL") || line.contains(".EMERGENCY") {
        red()
    } else if line.contains(".WARNING") {
        yellow()
    } else if line.trim_start().starts_with('#') {
        theme::fg_dim()
    } else {
        theme::fg()
    }
}

pub fn laravel_log_panel(state: AppState) -> impl IntoView {
    let title = label(|| "Laravel Log".to_string()).style(|s| {
        s.flex_grow(1.0_f32)
            .font_size(13.0)
            .font_bold()
            .color(theme::fg())
    });
    let refresh = pill("↻ Refresh", move || state.refresh_laravel_log());
    let fix = pill("✨ Fix with AI", move || state.log_fix_with_agent());
    let close = label(|| "✕".to_string())
        .style(|s| {
            s.padding_horiz(8.0)
                .color(theme::fg_dim())
                .cursor(floem::style::CursorStyle::Pointer)
                .hover(|s| s.color(theme::fg()))
        })
        .on_click_stop(move |_| state.log.open.set(false));
    let header = stack((title, refresh, fix, close)).style(|s| {
        s.flex_row()
            .items_center()
            .gap(8.0)
            .padding_horiz(12.0)
            .padding_vert(8.0)
            .width_full()
            .border_bottom(1.0)
            .border_color(theme::border())
    });

    let lines = dyn_stack(
        move || {
            state
                .log
                .lines
                .get()
                .into_iter()
                .enumerate()
                .collect::<Vec<_>>()
        },
        |(i, it)| crate::row_key::row_key(*i, it),
        move |(_, line)| {
            let frame = parse_frame(&line);
            let color = line_color(&line);
            let clickable = frame.is_some();
            label(move || line.clone())
                .style(move |s| {
                    let s = s
                        .font_family(theme::mono_family())
                        .font_size(11.5)
                        .padding_horiz(12.0)
                        .padding_vert(1.0)
                        .width_full()
                        .color(color);
                    if clickable {
                        s.cursor(floem::style::CursorStyle::Pointer)
                            .hover(|s| s.background(theme::bg_hover()))
                    } else {
                        s
                    }
                })
                .on_click_stop(move |_| {
                    if let Some((path, ln)) = &frame {
                        state.jump_to(&format!("file://{path}"), ln.saturating_sub(1), 0);
                    }
                })
        },
    )
    .style(|s| s.flex_col().width_full());

    let empty_hint =
        label(|| "No log entries (storage/logs/laravel.log).".to_string()).style(move |s| {
            let s = s.padding(16.0).color(theme::fg_dim()).font_size(12.0);
            if state.log.lines.with(|l| l.is_empty()) {
                s
            } else {
                s.hide()
            }
        });

    let card = stack((
        header,
        empty_hint,
        scroll(lines).style(|s| s.flex_grow(1.0_f32).width_full()),
    ))
    .style(|s| {
        s.flex_col()
            .width(900.0)
            .height(600.0)
            .border(1.0)
            .border_color(theme::border())
            .border_radius(10.0)
            .background(theme::bg())
    });

    floem::views::container(card).style(move |s| {
        let s = s
            .absolute()
            .inset(0.0)
            .size_full()
            .items_center()
            .justify_center()
            .background(Color::from_rgba8(0, 0, 0, 0xCC));
        if state.log.open.get() {
            s
        } else {
            s.hide()
        }
    })
}

fn pill(text: &'static str, on: impl Fn() + 'static) -> impl IntoView {
    label(move || text.to_string())
        .style(|s| {
            s.padding_horiz(10.0)
                .padding_vert(3.0)
                .border_radius(4.0)
                .font_size(11.0)
                .color(theme::fg_dim())
                .cursor(floem::style::CursorStyle::Pointer)
                .hover(|s| s.background(theme::bg_hover()).color(theme::fg()))
        })
        .on_click_stop(move |_| on())
}

/// The Laravel log, the exceptions caught in it and the failed jobs.
///
/// `Copy`, like `AppState`: signals and handles only.
#[derive(Clone, Copy)]
pub struct LogPanel {
    pub open: floem::reactive::RwSignal<bool>,
    pub lines: floem::reactive::RwSignal<Vec<String>>,
    /// The Laravel log followed for exceptions, and how far it has been read.
    pub read: floem::reactive::RwSignal<Option<(std::path::PathBuf, u64)>>,
    /// Exceptions the running app logged, placed in the project's code, and
    /// failed queued jobs; newest last.
    pub caught: floem::reactive::RwSignal<Vec<crate::caught::Caught>>,
    /// The `failed_jobs` table as last read (its count and newest id), or
    /// that it couldn't be: unchanged, there is nothing to read again.
    pub failed_jobs_seen: floem::reactive::RwSignal<Option<String>>,
    /// A look at `failed_jobs` is under way.
    pub failed_jobs_busy: floem::reactive::RwSignal<bool>,
}
