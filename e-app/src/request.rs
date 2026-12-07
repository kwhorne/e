//! Request-replay response overlay: status, body, and captured SQL queries
//! (with N+1 detection), launched from the architecture map.

use std::collections::HashMap;

use floem::peniko::Color;
use floem::reactive::{SignalGet, SignalWith};
use floem::views::{dyn_stack, label, scroll, stack, Decorators};
use floem::IntoView;

use crate::state::AppState;
use crate::theme;

/// Flatten a JSON value into indented `(depth, label)` rows for the props tree.
fn flatten(key: &str, value: &serde_json::Value, depth: usize, out: &mut Vec<(usize, String)>) {
    use serde_json::Value;
    if depth > 5 || out.len() > 300 {
        return;
    }
    match value {
        Value::Object(map) => {
            out.push((depth, key.to_string())); // section
            for (k, v) in map.iter().take(40) {
                flatten(k, v, depth + 1, out);
            }
        }
        Value::Array(arr) => {
            out.push((depth, format!("{key}  [{} items]", arr.len())));
            if let Some(first) = arr.first() {
                flatten("[0]", first, depth + 1, out);
            }
        }
        Value::String(s) => {
            let v: String = s.chars().take(80).collect();
            out.push((depth, format!("{key}: \"{v}\"")));
        }
        Value::Null => out.push((depth, format!("{key}: null"))),
        other => out.push((depth, format!("{key}: {other}"))),
    }
}

/// Normalise a query so repeated queries with different literals group together.
fn normalize(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            while chars.peek().map(|c| c.is_ascii_digit()).unwrap_or(false) {
                chars.next();
            }
            out.push('?');
        } else if c == '\'' {
            for x in chars.by_ref() {
                if x == '\'' {
                    break;
                }
            }
            out.push('?');
        } else {
            out.push(c);
        }
    }
    out
}

pub fn request_view(state: AppState) -> impl IntoView {
    let title = label(move || state.req.url.get()).style(|s| {
        s.flex_grow(1.0_f32)
            .font_size(12.0)
            .font_family(theme::mono_family())
            .color(theme::fg())
            .text_ellipsis()
    });

    let status = label(move || match state.req.status.get() {
        Some(code) => format!("{code}"),
        None if state.req.running.get() => "…".to_string(),
        None => String::new(),
    })
    .style(move |s| {
        let s = s
            .font_size(12.0)
            .font_bold()
            .padding_horiz(8.0)
            .padding_vert(2.0)
            .border_radius(4.0);
        match state.req.status.get() {
            Some(c) if (200..300).contains(&c) => s.color(theme::success()),
            Some(_) => s.color(theme::error()),
            None => s.color(theme::fg_dim()),
        }
    });

    let time = label(move || {
        let t = state.req.time.get();
        if t.is_empty() {
            String::new()
        } else {
            format!("{t}s")
        }
    })
    .style(|s| s.font_size(11.0).color(theme::fg_dim()));

    let explain = label(|| "✨ Explain".to_string())
        .style(|s| {
            s.font_size(11.0)
                .padding_horiz(8.0)
                .padding_vert(2.0)
                .border_radius(4.0)
                .color(theme::accent())
                .cursor(floem::style::CursorStyle::Pointer)
                .hover(|s| s.background(theme::bg_hover()))
        })
        .on_click_stop(move |_| {
            let url = state.req.url.get_untracked();
            let status = state
                .req
                .status
                .get_untracked()
                .map(|c| c.to_string())
                .unwrap_or_default();
            let qn = state.req.queries.with_untracked(|q| q.len());
            state.send_to_agent(&format!(
                "Analyze this request. URL: {url} (status {status}). It ran {qn} SQL queries. \
                 Point out any N+1 problems and how to fix them."
            ));
        });

    // Generate a Pest test from this replay (status + response assertions).
    let gen_test = label(|| "🧪 Test".to_string())
        .style(move |s| {
            let s = s
                .font_size(11.0)
                .padding_horiz(8.0)
                .padding_vert(2.0)
                .border_radius(4.0)
                .color(theme::fg())
                .cursor(floem::style::CursorStyle::Pointer)
                .hover(|s| s.background(theme::bg_hover()));
            // Only meaningful once we have a response.
            if state.req.status.get().is_some() {
                s
            } else {
                s.hide()
            }
        })
        .on_click_stop(move |_| state.generate_pest_test());

    let close = label(|| "✕".to_string())
        .style(|s| {
            s.padding_horiz(8.0)
                .color(theme::fg_dim())
                .cursor(floem::style::CursorStyle::Pointer)
                .hover(|s| s.color(theme::fg()))
        })
        .on_click_stop(move |_| state.close_request());

    let header = stack((title, status, time, explain, gen_test, close)).style(|s| {
        s.flex_row()
            .items_center()
            .gap(10.0)
            .padding_horiz(12.0)
            .padding_vert(8.0)
            .width_full()
            .border_bottom(1.0)
            .border_color(theme::border())
    });

    // Query summary bar with N+1 warning.
    let qsummary = label(move || {
        let qs = state.req.queries.get();
        if qs.is_empty() {
            if state.req.running.get() {
                String::new()
            } else {
                "No queries captured (install laravel/clockwork to see SQL).".to_string()
            }
        } else {
            let mut counts: HashMap<String, usize> = HashMap::new();
            for (sql, _) in &qs {
                *counts.entry(normalize(sql)).or_default() += 1;
            }
            let dupes = counts.values().filter(|&&c| c > 1).count();
            let worst = counts.values().copied().max().unwrap_or(1);
            if dupes > 0 {
                format!(
                    "{} queries · ⚠ possible N+1: a query ran {worst}×",
                    qs.len()
                )
            } else {
                format!("{} queries", qs.len())
            }
        }
    })
    .style(move |s| {
        let s = s.font_size(11.0).padding_horiz(12.0).padding_vert(4.0);
        let has_dupe = state.req.queries.with(|qs| {
            let mut counts: HashMap<String, usize> = HashMap::new();
            for (sql, _) in qs {
                *counts.entry(normalize(sql)).or_default() += 1;
            }
            counts.values().any(|&c| c > 1)
        });
        if has_dupe {
            s.color(theme::warning())
        } else {
            s.color(theme::fg_dim())
        }
    });

    let queries = dyn_stack(
        move || {
            state
                .req
                .queries
                .get()
                .into_iter()
                .enumerate()
                .collect::<Vec<_>>()
        },
        |(i, it)| crate::row_key::row_key(*i, it),
        move |(_, (sql, dur))| {
            stack((
                label(move || sql.clone()).style(|s| {
                    s.flex_grow(1.0_f32)
                        .font_family(theme::mono_family())
                        .font_size(11.0)
                        .color(theme::fg())
                        .text_ellipsis()
                }),
                label(move || dur.clone())
                    .style(|s| s.font_size(10.0).color(theme::fg_dim()).min_width(60.0)),
            ))
            .style(|s| {
                s.flex_row()
                    .items_center()
                    .gap(8.0)
                    .width_full()
                    .padding_horiz(12.0)
                    .padding_vert(2.0)
            })
        },
    )
    .style(|s| s.flex_col().width_full().max_height(180.0));

    // Inertia component header (click to open the page component).
    let inertia_head = label(move || {
        state
            .req
            .inertia
            .with(|i| i.as_ref().map(|(c, _)| format!("⚛ {c}")))
            .unwrap_or_default()
    })
    .style(move |s| {
        let s = s
            .padding_horiz(12.0)
            .padding_vert(5.0)
            .font_size(12.0)
            .font_bold()
            .color(theme::info())
            .cursor(floem::style::CursorStyle::Pointer)
            .border_top(1.0)
            .border_color(theme::border())
            .hover(|s| s.background(theme::bg_hover()));
        if state.req.inertia.with(|i| i.is_some()) {
            s
        } else {
            s.hide()
        }
    })
    .on_click_stop(move |_| {
        if let Some(c) = state
            .req
            .inertia
            .with_untracked(|i| i.as_ref().map(|(c, _)| c.clone()))
        {
            state.open_page_or_view(&c);
        }
    });

    // Inertia props tree (replaces the raw body when present).
    let inertia_tree = dyn_stack(
        move || {
            state
                .req
                .inertia
                .with(|i| {
                    i.as_ref().map(|(_, props)| {
                        let mut out = Vec::new();
                        flatten("props", props, 0, &mut out);
                        out
                    })
                })
                .unwrap_or_default()
                .into_iter()
                .enumerate()
                .collect::<Vec<_>>()
        },
        |(i, it)| crate::row_key::row_key(*i, it),
        move |(_, (depth, text))| {
            let indent = 10.0 + depth as f64 * 14.0;
            label(move || text.clone()).style(move |s| {
                s.font_family(theme::mono_family())
                    .font_size(11.5)
                    .padding_left(indent)
                    .padding_right(12.0)
                    .padding_vert(1.0)
                    .width_full()
                    .color(theme::fg())
                    .text_ellipsis()
            })
        },
    )
    .style(move |s| {
        let s = s.flex_col().width_full();
        if state.req.inertia.with(|i| i.is_some()) {
            s
        } else {
            s.hide()
        }
    });

    let body = scroll(
        stack((
            inertia_tree,
            label(move || state.req.body.get()).style(move |s| {
                let s = s
                    .font_family(theme::mono_family())
                    .font_size(12.0)
                    .padding(10.0)
                    .color(theme::fg());
                // Hide the raw HTML body once we have a parsed Inertia tree.
                if state.req.inertia.with(|i| i.is_some()) {
                    s.hide()
                } else {
                    s
                }
            }),
        ))
        .style(|s| s.flex_col().width_full()),
    )
    .style(|s| {
        s.flex_grow(1.0_f32)
            .width_full()
            .border_top(1.0)
            .border_color(theme::border())
    });

    let err = label(move || state.req.error.get().unwrap_or_default()).style(move |s| {
        let s = s
            .padding_horiz(12.0)
            .padding_vert(4.0)
            .font_size(11.0)
            .color(theme::error());
        if state.req.error.get().is_some() {
            s
        } else {
            s.hide()
        }
    });

    let card = stack((
        header,
        err,
        qsummary,
        scroll(queries).style(|s| s.max_height(180.0).width_full()),
        inertia_head,
        body,
    ))
    .style(|s| {
        s.flex_col()
            .width(860.0)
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
        if state.req.open.get() {
            s
        } else {
            s.hide()
        }
    })
}

/// The request runner: what was sent and what came back.
///
/// `Copy`, like `AppState`: signals and handles only.
#[derive(Clone, Copy)]
pub struct RequestPanel {
    pub open: floem::reactive::RwSignal<bool>,
    pub url: floem::reactive::RwSignal<String>,
    pub status: floem::reactive::RwSignal<Option<u16>>,
    pub time: floem::reactive::RwSignal<String>,
    pub body: floem::reactive::RwSignal<String>,
    /// Captured SQL queries `(sql, duration)` (via Clockwork if available).
    pub queries: floem::reactive::RwSignal<Vec<(String, String)>>,
    pub error: floem::reactive::RwSignal<Option<String>>,
    pub running: floem::reactive::RwSignal<bool>,
    /// For an Inertia response: `(component, props)` shown as a tree.
    pub inertia: floem::reactive::RwSignal<Option<(String, serde_json::Value)>>,
}
