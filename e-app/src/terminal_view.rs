//! The integrated terminal panel.

use std::ops::Range;

use floem::event::{Event, EventListener, EventPropagation};
use floem::keyboard::{Key, NamedKey};
use floem::menu::{Menu, MenuItem};
use floem::peniko::Color;
use floem::reactive::{SignalGet, SignalUpdate};
use floem::text::{Attrs, AttrsList, FamilyOwned, TextLayout};
use floem::views::{
    container, dyn_container, dyn_stack, empty, label, rich_text, scroll, stack, text_input,
    Decorators,
};
use floem::IntoView;

use crate::app::handle_shortcut;
use crate::state::AppState;
use crate::theme;

/// The tab strip at the top of the terminal panel: one tab per session,
/// plus a "+" to add a new terminal.
fn terminal_tabs(state: AppState) -> impl IntoView {
    let tabs = dyn_stack(
        move || {
            state
                .term
                .sessions
                .get()
                .into_iter()
                .enumerate()
                .collect::<Vec<_>>()
        },
        |(_, t)| t.id,
        move |(i, t)| {
            let id = t.id;
            let name = t.name;
            let is_active =
                move || state.term.active.get() == Some(id) || state.term.active2.get() == Some(id);
            stack((
                label(move || {
                    let n = name.get();
                    if n.is_empty() {
                        format!("{} {}", crate::terminal_state::shell_name(), i + 1)
                    } else {
                        n
                    }
                })
                .style(|s| s.color(theme::fg())),
                label(|| "×".to_string())
                    .style(|s| {
                        s.padding_horiz(4.0)
                            .border_radius(4.0)
                            .color(theme::fg_dim())
                            .hover(|s| s.background(theme::bg_hover()).color(theme::fg()))
                    })
                    .on_click_stop(move |_| state.close_terminal(id)),
            ))
            .style(move |s| {
                let s = s
                    .items_center()
                    .gap(6.0)
                    .padding_horiz(10.0)
                    .height(28.0)
                    .font_size(12.0)
                    .cursor(floem::style::CursorStyle::Pointer)
                    .border_right(1.0)
                    .border_color(theme::border());
                if is_active() {
                    s.background(theme::bg_active())
                } else {
                    s.hover(|s| s.background(theme::bg_hover()))
                }
            })
            .on_click_stop(move |_| state.focus_terminal(id))
            .context_menu(move || {
                Menu::new("")
                    .entry(MenuItem::new("Rename").action(move || state.start_term_rename(id)))
                    .entry(MenuItem::new("Split").action(move || state.split_terminal()))
                    .separator()
                    .entry(MenuItem::new("Close").action(move || state.close_terminal(id)))
            })
        },
    )
    .style(|s| s.items_center());

    let icon_btn = |glyph: &'static str| {
        label(move || glyph.to_string()).style(|s| {
            s.width(28.0)
                .height(28.0)
                .items_center()
                .justify_center()
                .font_size(15.0)
                .color(theme::fg_dim())
                .cursor(floem::style::CursorStyle::Pointer)
                .hover(|s| s.background(theme::bg_hover()).color(theme::fg()))
        })
    };

    let split = icon_btn("⊟").on_click_stop(move |_| state.split_terminal());
    let add = icon_btn("+").on_click_stop(move |_| state.new_terminal());

    stack((tabs, split, add)).style(|s| {
        s.items_center()
            .width_full()
            .height(28.0)
            .background(theme::bg_panel())
            .border_bottom(1.0)
            .border_color(theme::border())
    })
}

/// Pixel size of one monospace cell at the terminal's font size.
pub(crate) fn char_size() -> (f64, f64) {
    let family: Vec<FamilyOwned> = FamilyOwned::parse_list(&theme::mono_family()).collect();
    let attrs = Attrs::new().family(&family).font_size(13.0);
    let mut layout = TextLayout::new();
    layout.set_text("W", AttrsList::new(attrs), None);
    let size = layout.size();
    (size.width.max(1.0), size.height.max(1.0))
}

/// Translate a key event into the bytes to send to the PTY.
/// Whether `ke` pastes into a terminal: ⌘V on macOS; Ctrl+Shift+V
/// elsewhere, where Ctrl+V is the shell's own (a literal next key); and
/// Shift+Insert everywhere. By the physical key too, so a layout or Caps
/// Lock that changes the letter still pastes.
pub(crate) fn is_paste(ke: &floem::keyboard::KeyEvent) -> bool {
    use floem::keyboard::{KeyCode, PhysicalKey};
    let mods = ke.modifiers;
    let v = matches!(&ke.key.logical_key, Key::Character(c) if c.eq_ignore_ascii_case("v"))
        || ke.key.physical_key == PhysicalKey::Code(KeyCode::KeyV);
    let chord = if cfg!(target_os = "macos") {
        mods.meta() && !mods.control()
    } else {
        mods.control() && mods.shift()
    };
    (v && chord)
        || (mods.shift()
            && !mods.control()
            && !mods.meta()
            && matches!(ke.key.logical_key, Key::Named(NamedKey::Insert)))
}

/// Translate a key event into the bytes to send to the PTY, as xterm does.
/// `app_cursor`: the program asked for application cursor keys (`vim`,
/// `less`), so the arrows go as `ESC O x`.
pub(crate) fn key_to_bytes(ke: &floem::keyboard::KeyEvent, app_cursor: bool) -> Option<Vec<u8>> {
    let mods = ke.modifiers;
    // A ⌘ chord is the app's, never a letter for the shell: ⌘V that isn't
    // a shortcut typed a `v`, ⌘C a `c`.
    if mods.meta() {
        return None;
    }
    // xterm's modifier parameter: 1 + shift + 2·alt + 4·ctrl.
    let m = 1 + mods.shift() as u8 + 2 * mods.alt() as u8 + 4 * mods.control() as u8;
    // `ESC [ 1 ; m x` with modifiers, else `ESC [ x` (or `ESC O x` in
    // application mode).
    let cursor = |x: char| -> Vec<u8> {
        if m > 1 {
            format!("\x1b[1;{m}{x}").into_bytes()
        } else if app_cursor {
            format!("\x1bO{x}").into_bytes()
        } else {
            format!("\x1b[{x}").into_bytes()
        }
    };
    // `ESC [ n ~`, with `; m` when modified.
    let tilde = |n: u8| -> Vec<u8> {
        if m > 1 {
            format!("\x1b[{n};{m}~").into_bytes()
        } else {
            format!("\x1b[{n}~").into_bytes()
        }
    };
    match &ke.key.logical_key {
        Key::Character(s) => {
            if mods.control() {
                let c = s.chars().next()?;
                // Ctrl+<letter> and the punctuation that has a control code.
                let code = match c.to_ascii_lowercase() {
                    l @ 'a'..='z' => Some(l as u8 & 0x1f),
                    '@' | ' ' | '2' => Some(0),
                    '[' | '3' => Some(0x1b),
                    '\\' | '4' => Some(0x1c),
                    ']' | '5' => Some(0x1d),
                    '^' | '6' => Some(0x1e),
                    '_' | '/' | '-' | '7' => Some(0x1f),
                    _ => None,
                };
                if let Some(code) = code {
                    return Some(vec![code]);
                }
            }
            // ⌥ types characters on a Mac (`@`, `[`, `|` on a Norwegian
            // keyboard), so the character goes as typed; elsewhere Alt is
            // Meta, sent as ESC before the key.
            if mods.alt() && !cfg!(target_os = "macos") {
                let mut out = vec![0x1b];
                out.extend_from_slice(s.as_bytes());
                return Some(out);
            }
            Some(s.as_bytes().to_vec())
        }
        Key::Named(named) => Some(match named {
            NamedKey::Enter => b"\r".to_vec(),
            NamedKey::Backspace if mods.alt() => b"\x1b\x7f".to_vec(),
            NamedKey::Backspace if mods.control() => vec![0x08],
            NamedKey::Backspace => vec![0x7f],
            NamedKey::Tab if mods.shift() => b"\x1b[Z".to_vec(),
            NamedKey::Tab => b"\t".to_vec(),
            NamedKey::Escape => vec![0x1b],
            NamedKey::Space if mods.control() => vec![0],
            NamedKey::Space => b" ".to_vec(),
            // ⌥← / ⌥→: a word back / forward, as the shells bind it (and
            // as a Mac terminal sends it).
            NamedKey::ArrowLeft if mods.alt() && !mods.control() && !mods.shift() => {
                b"\x1bb".to_vec()
            }
            NamedKey::ArrowRight if mods.alt() && !mods.control() && !mods.shift() => {
                b"\x1bf".to_vec()
            }
            NamedKey::ArrowUp => cursor('A'),
            NamedKey::ArrowDown => cursor('B'),
            NamedKey::ArrowRight => cursor('C'),
            NamedKey::ArrowLeft => cursor('D'),
            // Home and End go as `ESC O H` / `ESC O F` in either mode: that
            // is what the terminfo entry of the TERM we set says, and the
            // only form macOS' stock /etc/zshrc binds — `ESC [ H` left the
            // caret where it was at a zsh prompt. readline and fish take
            // both.
            NamedKey::Home if m == 1 => b"\x1bOH".to_vec(),
            NamedKey::End if m == 1 => b"\x1bOF".to_vec(),
            NamedKey::Home => cursor('H'),
            NamedKey::End => cursor('F'),
            NamedKey::Insert => tilde(2),
            NamedKey::Delete => tilde(3),
            NamedKey::PageUp => tilde(5),
            NamedKey::PageDown => tilde(6),
            NamedKey::F1 | NamedKey::F2 | NamedKey::F3 | NamedKey::F4 => {
                let x = match named {
                    NamedKey::F1 => 'P',
                    NamedKey::F2 => 'Q',
                    NamedKey::F3 => 'R',
                    _ => 'S',
                };
                if m > 1 {
                    format!("\x1b[1;{m}{x}").into_bytes()
                } else {
                    format!("\x1bO{x}").into_bytes()
                }
            }
            NamedKey::F5 => tilde(15),
            NamedKey::F6 => tilde(17),
            NamedKey::F7 => tilde(18),
            NamedKey::F8 => tilde(19),
            NamedKey::F9 => tilde(20),
            NamedKey::F10 => tilde(21),
            NamedKey::F11 => tilde(23),
            NamedKey::F12 => tilde(24),
            _ => return None,
        }),
        _ => None,
    }
}

/// F1–F12: the editor's own (hover, rename, debugging) at a shell prompt,
/// the program's while a full-screen one (`htop`, `mc`, `vim`) is up.
pub(crate) fn is_function_key(key: &Key) -> bool {
    matches!(
        key,
        Key::Named(
            NamedKey::F1
                | NamedKey::F2
                | NamedKey::F3
                | NamedKey::F4
                | NamedKey::F5
                | NamedKey::F6
                | NamedKey::F7
                | NamedKey::F8
                | NamedKey::F9
                | NamedKey::F10
                | NamedKey::F11
                | NamedKey::F12
        )
    )
}

/// Render one terminal pane: a scrollable coloured screen + cursor + input.
fn term_pane(state: AppState, pane_idx: u8) -> impl IntoView {
    let id_sig = if pane_idx == 1 {
        state.term.active2
    } else {
        state.term.active
    };
    // A session switched into this pane takes the pane's size.
    floem::reactive::create_effect(move |_| {
        let id = id_sig.get();
        state.fit_term_to_pane(pane_idx, id);
    });

    let content = rich_text(move || {
        state.term.tick.get();
        let runs = state.term_runs_of(id_sig.get());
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
    // Drag to select terminal output, Cmd/Ctrl+C to copy (click to resume typing).
    .selectable()
    // Click a file path in the output to open it in the editor.
    .on_click_offset(move |off| state.term_open_link_at(id_sig.get_untracked(), off))
    .style(|s| s.padding(8.0));

    // Background-colour rectangles (drawn behind the text), since the text
    // layout engine only supports foreground colour.
    let bg_layer = dyn_stack(
        move || {
            state.term.tick.get();
            let runs = state.term_runs_of(id_sig.get());
            let mut rects: Vec<(usize, usize, usize, u8, u8, u8)> = Vec::new();
            for (li, line) in runs.iter().enumerate() {
                let mut col = 0usize;
                for (seg, _fg, bg) in line {
                    let w = seg.chars().count();
                    if let Some((r, g, b)) = bg {
                        rects.push((li, col, w, *r, *g, *b));
                    }
                    col += w;
                }
            }
            rects.into_iter().enumerate().collect::<Vec<_>>()
        },
        |(i, it)| crate::row_key::row_key(*i, it),
        move |(_, (li, col, w, r, g, b))| {
            let (cw, lh) = char_size();
            empty().style(move |s| {
                s.absolute()
                    .inset_left(8.0 + col as f64 * cw)
                    .inset_top(8.0 + li as f64 * lh)
                    .width(w as f64 * cw)
                    .height(lh)
                    .background(Color::from_rgb8(r, g, b))
            })
        },
    )
    .style(|s| s.absolute().inset(0.0));

    let cursor_block = empty().style(move |s| {
        state.term.tick.get();
        let (cw, lh) = char_size();
        match state.term_cursor_of(id_sig.get()) {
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

    let body = stack((bg_layer, content, cursor_block)).style(|s| s.size_full());

    scroll(body)
        .style(|s| {
            s.size_full()
                .flex_grow(1.0_f32)
                .background(theme::bg_deep())
        })
        .on_resize(move |rect| {
            let (cw, lh) = char_size();
            let cols = (((rect.width() - 16.0) / cw).floor() as i64).max(20) as usize;
            let rows = (((rect.height() - 16.0) / lh).floor() as i64).max(5) as usize;
            state.resize_term_pane(pane_idx, rows, cols);
        })
        .on_event_stop(EventListener::PointerWheel, move |e| {
            if let Event::PointerWheel(pe) = e {
                let dy = pe.delta.y;
                if dy != 0.0 {
                    let lines = ((dy.abs() / 24.0).ceil() as usize).max(1);
                    // Wheel up (negative dy) scrolls into the scrollback
                    // history — or, in a full-screen program, is its arrows.
                    state.term_wheel(id_sig.get_untracked(), dy < 0.0, lines);
                }
            }
        })
        .keyboard_navigable()
        .request_focus(move || {
            state.term.open.get();
            state.term.split.get();
        })
        .context_menu(move || {
            let id = id_sig.get_untracked();
            Menu::new("")
                .entry(MenuItem::new("Paste").action(move || {
                    if let Some(id) = id {
                        state.term_paste_to(id);
                    }
                }))
                .entry(MenuItem::new("Copy screen").action(move || {
                    if let Some(id) = id {
                        state.term_copy_screen(id);
                    }
                }))
        })
        .on_event_cont(EventListener::FocusGained, move |_| {
            state.term.focused.set(true);
            state.term.focus_pane.set(pane_idx);
        })
        .on_event_cont(EventListener::FocusLost, move |_| {
            state.term.focused.set(false)
        })
        .on_event(EventListener::KeyDown, move |e| {
            if let Event::KeyDown(ke) = e {
                if is_paste(ke) {
                    if let Some(id) = id_sig.get_untracked() {
                        state.term_paste_to(id);
                    }
                    return EventPropagation::Stop;
                }
                let id = id_sig.get_untracked();
                let full_screen = state.term_alt_screen(id);
                if (ke.modifiers.meta() || (is_function_key(&ke.key.logical_key) && !full_screen))
                    && handle_shortcut(
                        state,
                        &ke.key.logical_key,
                        Some(&ke.key.physical_key),
                        ke.modifiers,
                    )
                {
                    return EventPropagation::Stop;
                }
                if let Some(bytes) = key_to_bytes(ke, state.term_app_cursor(id)) {
                    if let Some(id) = id {
                        // Typing snaps the view back to the live bottom.
                        state.term_scroll_bottom(Some(id));
                        state.term_input_to(id, &bytes);
                    }
                    return EventPropagation::Stop;
                }
            }
            EventPropagation::Continue
        })
}

pub fn terminal_panel(state: AppState) -> impl IntoView {
    let panes = dyn_container(
        move || state.term.split.get(),
        move |split| {
            if split {
                stack((
                    term_pane(state, 0).style(|s| {
                        s.flex_grow(1.0_f32)
                            .height_full()
                            .border_right(1.0)
                            .border_color(theme::border())
                    }),
                    term_pane(state, 1).style(|s| s.flex_grow(1.0_f32).height_full()),
                ))
                .style(|s| s.flex_row().size_full())
                .into_any()
            } else {
                term_pane(state, 0).style(|s| s.size_full()).into_any()
            }
        },
    )
    .style(|s| s.flex_grow(1.0_f32).width_full());

    stack((term_resize_handle(state), terminal_tabs(state), panes)).style(move |s| {
        let s = s
            .flex_col()
            .width_full()
            .height(state.term.height.get())
            .border_top(1.0)
            .border_color(theme::border());
        if state.term.open.get() {
            s
        } else {
            s.hide()
        }
    })
}

/// A thin horizontal handle along the top edge of the terminal panel that
/// drag-resizes its height. Mirrors the side-panel handle but on the Y axis.
fn term_resize_handle(state: AppState) -> impl IntoView {
    let drag_start: floem::reactive::RwSignal<Option<f64>> = floem::reactive::RwSignal::new(None);
    let view = empty();
    let id = floem::View::id(&view);
    view.on_event_stop(EventListener::PointerDown, move |e| {
        id.request_active();
        if let Event::PointerDown(pe) = e {
            drag_start.set(Some(pe.pos.y));
        }
    })
    .on_event_stop(EventListener::PointerMove, move |e| {
        if let Event::PointerMove(pe) = e {
            if let Some(start) = drag_start.get_untracked() {
                let delta = pe.pos.y - start;
                let cur = state.term.height.get_untracked();
                // Dragging up (negative delta) makes the panel taller.
                state.term.height.set((cur - delta).clamp(120.0, 900.0));
            }
        }
    })
    .on_event_stop(EventListener::PointerUp, move |_| drag_start.set(None))
    .style(|s| {
        s.height(6.0)
            .width_full()
            .cursor(floem::style::CursorStyle::RowResize)
            .hover(|s| s.background(theme::accent()))
    })
}

/// The terminal rename prompt overlay.
pub fn term_rename_prompt(state: AppState) -> impl IntoView {
    let input = text_input(state.term.rename_input)
        .on_enter(move || state.confirm_term_rename())
        .style(|s| {
            theme::input_colors(s)
                .width(280.0)
                .height(30.0)
                .padding_horiz(8.0)
                .border(1.0)
                .border_radius(4.0)
        })
        .request_focus(move || {
            state.term.rename_id.get();
        })
        .on_key_down(
            Key::Named(NamedKey::Escape),
            |_| true,
            move |_| state.term.rename_id.set(None),
        );

    let box_ = stack((
        label(|| "Rename terminal:".to_string())
            .style(|s| s.color(theme::fg_dim()).font_size(12.0)),
        input,
    ))
    .style(|s| {
        s.flex_col()
            .gap(8.0)
            .padding(14.0)
            .background(theme::bg_panel())
            .border(1.0)
            .border_color(theme::border())
            .border_radius(8.0)
    });

    container(box_)
        .style(move |s| {
            let s = s
                .absolute()
                .inset(0.0)
                .size_full()
                .justify_center()
                .padding_top(120.0);
            if state.term.rename_id.get().is_some() {
                s
            } else {
                s.hide()
            }
        })
        .on_click_stop(move |_| state.term.rename_id.set(None))
}
