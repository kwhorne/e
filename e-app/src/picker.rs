//! A list-picker overlay used for "go to references" and workspace symbol
//! search (⌘T). Always shows a focused input so keyboard navigation works.

use floem::keyboard::{Key, NamedKey};
use floem::reactive::{create_effect, RwSignal, SignalGet, SignalUpdate};
use floem::views::{dyn_stack, label, scroll, stack, text_input, Decorators};
use floem::IntoView;

use crate::state::AppState;
use crate::theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PickerMode {
    References,
    Symbols,
    Search,
}

#[derive(Clone)]
pub struct PickerItem {
    pub label: String,
    pub detail: String,
    pub uri: String,
    pub line: u32,
    pub char: u32,
}

#[derive(Clone, Copy)]
pub struct Picker {
    pub open: RwSignal<bool>,
    pub mode: RwSignal<PickerMode>,
    pub query: RwSignal<String>,
    pub items: RwSignal<Vec<PickerItem>>,
    pub selected: RwSignal<usize>,
    /// Replacement text for workspace replace (Search mode).
    pub replace: RwSignal<String>,
    /// Match case. Governs the hit list *and* Replace All — one setting, so the
    /// two can't disagree about what matches.
    pub case_sensitive: RwSignal<bool>,
    /// Generation counter to drop stale async symbol results.
    pub gen: RwSignal<u64>,
}

impl Picker {
    pub fn new() -> Self {
        Self {
            open: RwSignal::new(false),
            mode: RwSignal::new(PickerMode::Symbols),
            query: RwSignal::new(String::new()),
            items: RwSignal::new(Vec::new()),
            selected: RwSignal::new(0),
            replace: RwSignal::new(String::new()),
            case_sensitive: RwSignal::new(false),
            gen: RwSignal::new(0),
        }
    }
}

pub fn picker_overlay(state: AppState) -> impl IntoView {
    let p = state.picker;

    let focus_pulse: RwSignal<u64> = RwSignal::new(0);
    create_effect(move |_| {
        if p.open.get() {
            focus_pulse.update(|x| *x += 1);
        }
    });

    // Symbols and Search re-query asynchronously as the query changes.
    create_effect(move |_| {
        if p.open.get() && matches!(p.mode.get(), PickerMode::Symbols | PickerMode::Search) {
            let q = p.query.get();
            // Tracked so flipping Match Case re-runs the search.
            let _ = p.case_sensitive.get();
            state.run_picker_query(q);
        }
    });

    // Items actually displayed: references are filtered client-side.
    let displayed = move || -> Vec<(usize, PickerItem)> {
        let items = p.items.get();
        let q = p.query.get().to_lowercase();
        let filter = p.mode.get() == PickerMode::References && !q.is_empty();
        items
            .into_iter()
            .filter(|it| {
                !filter
                    || it.label.to_lowercase().contains(&q)
                    || it.detail.to_lowercase().contains(&q)
            })
            .take(300)
            .enumerate()
            .collect()
    };

    let displayed_for_keys = displayed;
    let accept = move || {
        let items = displayed_for_keys();
        if items.is_empty() {
            return;
        }
        let idx = p.selected.get().min(items.len() - 1);
        let it = items[idx].1.clone();
        p.open.set(false);
        state.jump_to(&it.uri, it.line as usize, it.char as usize);
    };

    let clicked_inside = RwSignal::new(false);
    let replace_focused = RwSignal::new(false);
    let input = text_input(p.query)
        .placeholder("Search…")
        .on_enter(accept)
        .style(|s| {
            theme::input_colors(s)
                .flex_grow(1.0_f32)
                .height(36.0)
                .padding_horiz(10.0)
                .border(0.0)
        })
        .request_focus(move || {
            focus_pulse.get();
        })
        .on_event_stop(floem::event::EventListener::FocusLost, move |_| {
            floem::action::exec_after(std::time::Duration::from_millis(150), move |_| {
                // A click inside the box (the Replace field, Aa, Replace All)
                // takes the focus too, and is no reason to close: the
                // backdrop closes on a click outside.
                if clicked_inside.get_untracked() {
                    clicked_inside.set(false);
                    if !replace_focused.get_untracked() {
                        focus_pulse.update(|x| *x += 1);
                    }
                    return;
                }
                if p.open.get_untracked() && !replace_focused.get_untracked() {
                    p.open.set(false);
                }
            });
        })
        .on_key_down(
            Key::Named(NamedKey::Escape),
            |_| true,
            move |_| p.open.set(false),
        )
        .on_key_down(
            Key::Named(NamedKey::ArrowDown),
            |_| true,
            move |_| {
                let len = displayed().len();
                if len > 0 {
                    p.selected.update(|i| *i = (*i + 1).min(len - 1));
                }
            },
        )
        .on_key_down(
            Key::Named(NamedKey::ArrowUp),
            |_| true,
            move |_| {
                p.selected.update(|i| *i = i.saturating_sub(1));
            },
        );

    let rows = dyn_stack(
        displayed,
        |(i, it)| (*i, it.label.clone(), it.detail.clone()),
        move |(i, it)| {
            let detail = it.detail.clone();
            stack((
                label(move || it.label.clone())
                    .style(|s| s.color(theme::fg()).flex_grow(1.0_f32).text_ellipsis()),
                label(move || detail.clone()).style(|s| s.color(theme::fg_dim()).text_ellipsis()),
            ))
            .style(move |s| {
                let s = s
                    .items_center()
                    .gap(10.0)
                    .height(24.0)
                    .width_full()
                    .padding_horiz(10.0)
                    .cursor(floem::style::CursorStyle::Pointer);
                if p.selected.get() == i {
                    s.background(theme::bg_active())
                } else {
                    s.hover(|s| s.background(theme::bg_hover()))
                }
            })
            .on_click_stop(move |_| {
                p.selected.set(i);
                p.open.set(false);
                state.jump_to(&it.uri, it.line as usize, it.char as usize);
            })
        },
    )
    .style(|s| s.flex_col().width_full());

    let list = floem::View::id(&rows);
    let rows_scroll = scroll(rows)
        .ensure_visible(move || crate::palette::row_rect(list, p.selected.get()))
        .style(|s| s.max_height(360.0).width_full());

    // Match Case applies to the hit list and to Replace All alike — it's the
    // one setting both read.
    let case_toggle =
        crate::find::opt_toggle("Aa", p.case_sensitive, "Match case").style(move |s| {
            if p.mode.get() == PickerMode::Search {
                s.margin_right(8.0)
            } else {
                s.hide()
            }
        });
    let query_row = stack((input, case_toggle)).style(|s| {
        s.items_center()
            .width_full()
            .border_bottom(1.0)
            .border_color(theme::border())
    });

    // Replace row — only for workspace search.
    let replace_input = text_input(p.replace)
        .placeholder("Replace…")
        .on_enter(move || state.replace_in_workspace())
        .style(|s| {
            theme::input_colors(s)
                .flex_grow(1.0_f32)
                .height(28.0)
                .padding_horiz(8.0)
                .border(1.0)
                .border_radius(4.0)
        })
        .on_event_cont(floem::event::EventListener::FocusGained, move |_| {
            replace_focused.set(true)
        })
        .on_event_cont(floem::event::EventListener::FocusLost, move |_| {
            replace_focused.set(false);
            // Clicked Aa or Replace All: typing goes back to the search.
            floem::action::exec_after(std::time::Duration::from_millis(150), move |_| {
                if clicked_inside.get_untracked() && !replace_focused.get_untracked() {
                    clicked_inside.set(false);
                    focus_pulse.update(|x| *x += 1);
                }
            });
        })
        .on_key_down(
            Key::Named(NamedKey::Escape),
            |_| true,
            move |_| p.open.set(false),
        );
    let replace_btn = label(|| "Replace All".to_string())
        .style(|s| {
            s.padding_horiz(12.0)
                .height(28.0)
                .items_center()
                .font_size(12.0)
                .border(1.0)
                .border_color(theme::border())
                .border_radius(4.0)
                .color(theme::fg())
                .cursor(floem::style::CursorStyle::Pointer)
                .hover(|s| s.background(theme::bg_hover()))
        })
        .on_click_stop(move |_| state.replace_in_workspace());
    let replace_row = stack((replace_input, replace_btn)).style(move |s| {
        let s = s
            .items_center()
            .gap(8.0)
            .width_full()
            .padding_horiz(10.0)
            .padding_vert(6.0)
            .border_bottom(1.0)
            .border_color(theme::border());
        if p.mode.get() == PickerMode::Search {
            s
        } else {
            s.hide()
        }
    });

    let box_ = stack((query_row, replace_row, rows_scroll))
        .style(|s| {
            s.flex_col()
                .width(620.0)
                .background(theme::bg_panel())
                .border(1.0)
                .border_color(theme::border())
                .border_radius(8.0)
        })
        .on_event_cont(floem::event::EventListener::PointerDown, move |_| {
            clicked_inside.set(true)
        })
        .on_click_stop(|_| {});

    floem::views::container(box_)
        .style(move |s| {
            let s = s
                .absolute()
                .inset(0.0)
                .size_full()
                .justify_center()
                .items_start()
                .padding_top(90.0);
            if p.open.get() {
                s
            } else {
                s.hide()
            }
        })
        .on_click_stop(move |_| p.open.set(false))
}
