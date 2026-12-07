//! The right-hand Agent panel: runs a CLI coding agent (Elyra, Claude Code,
//! Codex …) in a PTY, with a header to switch agent / restart.

use std::ops::Range;

use floem::event::{Event, EventListener, EventPropagation};
use floem::keyboard::{Key, NamedKey};
use floem::menu::{Menu, MenuItem};
use floem::peniko::Color;
use floem::reactive::{SignalGet, SignalUpdate, SignalWith};
use floem::text::{Attrs, AttrsList, FamilyOwned, TextLayout};
use floem::views::{dyn_container, empty, label, rich_text, scroll, stack, Decorators};
use floem::IntoView;

use crate::app::handle_shortcut;
use crate::state::AppState;
use crate::terminal_view::{char_size, key_to_bytes};
use crate::theme;

/// Header: agent selector (popout menu) + restart button.
fn agent_header(state: AppState) -> impl IntoView {
    let title = label(move || {
        let id = state.agent.current.get();
        let name = state
            .agents
            .with(|list| list.iter().find(|a| a.id == id).map(|a| a.name.clone()))
            .unwrap_or_else(|| "Agent".to_string());
        format!("{name}  ▾")
    })
    .style(|s| {
        s.padding_horiz(10.0)
            .height(28.0)
            .items_center()
            .font_size(12.0)
            .color(theme::fg())
            .cursor(floem::style::CursorStyle::Pointer)
            .hover(|s| s.background(theme::bg_hover()))
    })
    .popout_menu(move || {
        let current = state.agent.current.get_untracked();
        let mut menu = Menu::new("");
        for a in state.agents.get_untracked() {
            let id = a.id.clone();
            let mark = if id == current { "● " } else { "   " };
            menu = menu.entry(
                MenuItem::new(format!("{mark}{}", a.name)).action(move || state.select_agent(&id)),
            );
        }
        menu.separator()
            .entry(MenuItem::new("New Chat").action(move || state.native_agent_new_session()))
            .entry(MenuItem::new("Restart Agent").action(move || state.restart_agent()))
            .entry(MenuItem::new("Settings…  (⌘,)").action(move || state.open_settings()))
    });

    let icon_btn = |glyph: &'static str| {
        label(move || glyph.to_string()).style(|s| {
            s.width(28.0)
                .height(28.0)
                .items_center()
                .justify_center()
                .font_size(14.0)
                .color(theme::fg_dim())
                .cursor(floem::style::CursorStyle::Pointer)
                .hover(|s| s.background(theme::bg_hover()).color(theme::fg()))
        })
    };

    let restart = icon_btn("⟳").on_click_stop(move |_| state.restart_agent());
    let close = icon_btn("×").on_click_stop(move |_| state.close_agent());

    let spacer = empty().style(|s| s.flex_grow(1.0_f32));

    stack((title, spacer, restart, close)).style(|s| {
        s.items_center()
            .width_full()
            .height(28.0)
            .background(theme::bg_panel())
            .border_bottom(1.0)
            .border_color(theme::border())
    })
}

/// The scrollable agent screen + cursor + keyboard input.
fn agent_body(state: AppState) -> impl IntoView {
    let content = rich_text(move || {
        state.term.tick.get();
        let runs = state.agent_runs();
        let family: Vec<FamilyOwned> = FamilyOwned::parse_list(&theme::mono_family()).collect();
        let default = Attrs::new()
            .family(&family)
            .font_size(13.0)
            .color(theme::fg());
        let mut attrs_list = AttrsList::new(default);
        let mut text = String::new();
        let mut spans: Vec<(Range<usize>, Color)> = Vec::new();
        for (li, line) in runs.iter().enumerate() {
            if li > 0 {
                text.push('\n');
            }
            for (seg, fg, _bg) in line {
                let start = text.len();
                text.push_str(seg);
                if let Some((r, g, b)) = fg {
                    spans.push((start..text.len(), Color::from_rgb8(*r, *g, *b)));
                }
            }
        }
        for (range, color) in spans {
            attrs_list.add_span(
                range,
                Attrs::new().family(&family).font_size(13.0).color(color),
            );
        }
        let mut layout = TextLayout::new();
        layout.set_text(&text, attrs_list, None);
        layout
    })
    // Drag to select agent output, Cmd/Ctrl+C to copy (click to resume typing).
    .selectable()
    // Click a file path in the output to open it in the editor.
    .on_click_offset(move |off| state.agent_open_link_at(off))
    .style(|s| s.padding(8.0));

    let cursor_block = empty().style(move |s| {
        state.term.tick.get();
        let (cw, lh) = char_size();
        match state.agent_cursor() {
            Some((row, col)) => s
                .absolute()
                .inset_left(8.0 + col as f64 * cw)
                .inset_top(8.0 + row as f64 * lh)
                .width(cw)
                .height(lh)
                .background(Color::from_rgba8(0xe8, 0xee, 0xfc, 0x88)),
            None => s.absolute().hide(),
        }
    });

    let body = stack((content, cursor_block)).style(|s| s.size_full());

    // Once the agent has exited (it quit, or never got past its start — say,
    // "No" to Claude Code's "do you trust this folder?"), the panel says how
    // to start it again rather than sit there dead.
    let exited = label(move || {
        let name = state
            .current_agent()
            .map(|a| a.name)
            .unwrap_or_else(|| "The agent".into());
        format!("{name} has exited. Press Enter, or ⟳ above, to start it again.")
    })
    .style(move |s| {
        state.term.tick.get();
        state.agent.term.with(|_| ());
        let s = s
            .padding_horiz(10.0)
            .padding_vert(6.0)
            .width_full()
            .font_size(12.0)
            .color(theme::fg())
            .background(theme::bg_panel())
            .border_top(1.0)
            .border_color(theme::border());
        if state.agent_exited() {
            s
        } else {
            s.hide()
        }
    });

    let screen = scroll(body)
        .style(|s| {
            s.size_full()
                .flex_grow(1.0_f32)
                .background(theme::bg_deep())
        })
        .on_resize(move |rect| {
            let (cw, lh) = char_size();
            let cols = (((rect.width() - 16.0) / cw).floor() as i64).max(20) as usize;
            let rows = (((rect.height() - 16.0) / lh).floor() as i64).max(5) as usize;
            state.resize_agent(rows, cols);
        })
        .keyboard_navigable()
        .request_focus(move || {
            state.agent.focus_pulse.get();
        })
        // The same as the terminal's.
        .context_menu(move || {
            Menu::new("")
                .entry(MenuItem::new("Paste").action(move || state.agent_paste()))
                .entry(MenuItem::new("Copy screen").action(move || state.agent_copy_screen()))
        })
        .on_event_cont(EventListener::FocusGained, move |_| {
            state.agent.focused.set(true)
        })
        .on_event_cont(EventListener::FocusLost, move |_| {
            state.agent.focused.set(false)
        })
        .on_event(EventListener::KeyDown, move |e| {
            if let Event::KeyDown(ke) = e {
                if crate::terminal_view::is_paste(ke) {
                    state.agent_paste();
                    return EventPropagation::Stop;
                }
                // F1–F12 are the editor's unless a full-screen program is up.
                let full_screen = state
                    .agent
                    .term
                    .get_untracked()
                    .is_some_and(|t| t.borrow().alternate_screen());
                let f_key = crate::terminal_view::is_function_key(&ke.key.logical_key);
                if (ke.modifiers.meta() || (f_key && !full_screen))
                    && handle_shortcut(
                        state,
                        &ke.key.logical_key,
                        Some(&ke.key.physical_key),
                        ke.modifiers,
                    )
                {
                    return EventPropagation::Stop;
                }
                if state.agent_exited() {
                    // Nothing reads what is typed now; Enter starts it again.
                    if ke.key.logical_key == Key::Named(NamedKey::Enter) {
                        state.restart_agent();
                    }
                    return EventPropagation::Stop;
                }
                let app_cursor = state
                    .agent
                    .term
                    .get_untracked()
                    .is_some_and(|t| t.borrow().application_cursor());
                if let Some(bytes) = key_to_bytes(ke, app_cursor) {
                    state.agent_input(&bytes);
                    return EventPropagation::Stop;
                }
            }
            EventPropagation::Continue
        });

    stack((screen, exited)).style(|s| s.flex_col().size_full().flex_grow(1.0_f32))
}

/// True when the currently-selected agent should render as the native chat
/// panel (elyra RPC) rather than a terminal PTY. Reactive: recomputes when the
/// setting or the selected agent changes.
fn native_selected(state: AppState) -> bool {
    // Opt-in (experimental, off by default): only Elyra renders as the native
    // chat panel, and only when the setting is on. See
    // `AppState::use_native_agent`.
    if !state.settings.with(|s| s.cascade) {
        return false;
    }
    let id = state.agent.current.get();
    let program = state
        .agents
        .with(|l| {
            l.iter().find(|a| a.id == id).map(|a| {
                a.command
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_string()
            })
        })
        .unwrap_or_default();
    id == "elyra" || program == "elyra" || program.rsplit('/').next() == Some("elyra")
}

pub fn agent_panel(state: AppState) -> impl IntoView {
    // Cascade brings its own header (session tab, history, menu); the terminal
    // keeps the agent switcher.
    let body = dyn_container(
        move || native_selected(state),
        move |native| {
            if native {
                crate::cascade::cascade_panel(state).into_any()
            } else {
                stack((agent_header(state), agent_body(state)))
                    .style(|s| s.flex_col().size_full())
                    .into_any()
            }
        },
    )
    .style(|s| s.flex_col().size_full());
    stack((body,)).style(move |s| {
        let s = s
            .flex_col()
            .width(state.agent.width.get())
            .height_full()
            .border_left(1.0)
            .border_color(theme::border());
        if state.agent.open.get() {
            s
        } else {
            s.hide()
        }
    })
}
