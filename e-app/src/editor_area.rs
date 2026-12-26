//! The central editor area: one or two panes, each showing its active buffer.
//! Hidden editors stay alive so every tab keeps its cursor and scroll.

use std::rc::Rc;

use floem::event::{EventListener, EventPropagation};
use floem::reactive::{RwSignal, SignalGet, SignalUpdate, SignalWith};
use floem::views::editor::command::{Command, CommandExecuted};
use floem::views::editor::core::buffer::rope_text::RopeText;
use floem::views::editor::core::command::{EditCommand, MoveCommand};
use floem::views::editor::core::cursor::{Cursor, CursorMode};
use floem::views::editor::core::selection::Selection;
use floem::views::editor::keypress::default_key_handler;
use floem::views::editor::keypress::key::KeyInput;
use floem::views::editor::text::Document;
use floem::views::{
    container, dyn_container, dyn_stack, empty, label, stack, stack_from_iter, text_editor_keys,
    Decorators,
};
use floem::IntoView;

use crate::app::handle_shortcut;

use crate::state::AppState;
use crate::styling::SyntaxStyling;
use crate::theme;

/// One shortcut row in the welcome cheatsheet: key chip + description.
fn cheat(key: &'static str, desc: &'static str) -> impl IntoView {
    stack((
        label(move || key.to_string()).style(|s| {
            s.width(64.0)
                .justify_end()
                .font_family(theme::mono_family())
                .font_size(12.0)
                .color(theme::fg())
        }),
        label(move || desc.to_string()).style(|s| s.color(theme::fg_dim()).font_size(13.0)),
    ))
    .style(|s| s.items_center().gap(16.0).height(26.0))
}

/// The empty-state welcome screen with the key shortcuts.
/// A minimalist, transparent rendition of the app glyph (three "lines of code"
/// with a cursor) built from shapes, so it sits cleanly on the welcome canvas
/// without an icon background and adapts to the theme.
fn welcome_glyph() -> impl IntoView {
    use floem::views::empty;
    let cursor_blue = floem::peniko::Color::from_rgb8(0x38, 0xbd, 0xf8);
    let dot = || {
        empty().style(|s| {
            s.width(7.0)
                .height(7.0)
                .border_radius(4.0)
                .background(theme::fg_dim())
        })
    };
    let bar = |w: f64| {
        empty().style(move |s| {
            s.width(w)
                .height(8.0)
                .border_radius(4.0)
                .background(theme::fg())
        })
    };
    let row = |w: f64, cursor: bool| {
        let mut items = vec![dot().into_any(), bar(w).into_any()];
        if cursor {
            items.push(
                empty()
                    .style(move |s| {
                        s.width(5.0)
                            .height(16.0)
                            .border_radius(2.5)
                            .background(cursor_blue)
                    })
                    .into_any(),
            );
        }
        floem::views::stack_from_iter(items).style(|s| s.flex_row().items_center().gap(10.0))
    };
    stack((row(64.0, false), row(38.0, true), row(52.0, false)))
        .style(|s| s.flex_col().gap(11.0).margin_bottom(16.0).items_start())
}

/// A clickable list of recently-opened projects (Zed-style), shown on the
/// welcome screen so a fresh launch offers somewhere to go.
fn recent_projects_view(state: AppState) -> impl IntoView {
    let projects = crate::config::recent_projects();
    if projects.is_empty() {
        return empty().into_any();
    }
    let rows = projects.into_iter().take(8).map(move |p| {
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| p.to_string_lossy().into_owned());
        let path_str = p.display().to_string();
        let open = p.clone();
        stack((
            label(move || name.clone()).style(|s| s.color(theme::fg()).font_size(13.0)),
            label(move || path_str.clone()).style(|s| s.color(theme::fg_dim()).font_size(11.0)),
        ))
        .style(|s| {
            s.flex_col()
                .gap(1.0)
                .width(360.0)
                .padding_horiz(10.0)
                .padding_vert(6.0)
                .border_radius(6.0)
                .cursor(floem::style::CursorStyle::Pointer)
                .hover(|s| s.background(theme::bg_hover()))
        })
        .on_click_stop(move |_| state.open_project(open.clone()))
        .into_any()
    });
    stack((
        label(|| "Recent projects".to_string()).style(|s| {
            s.color(theme::fg_dim())
                .font_size(11.0)
                .margin_bottom(6.0)
                .margin_left(10.0)
        }),
        stack_from_iter(rows).style(|s| s.flex_col().gap(2.0)),
    ))
    .style(|s| s.flex_col().items_start().margin_bottom(28.0))
    .into_any()
}

fn welcome(state: AppState) -> impl IntoView {
    // The shortcut rows form a left-aligned block...
    let col1 = stack((
        cheat("⌘P", "Find file"),
        cheat("⌘E", "Recent files"),
        cheat("⌘O", "Open folder/project"),
        cheat("⇧⌘P", "Command palette"),
        cheat("⇧⌘F", "Search in files"),
        cheat("⇧⌘O", "Go to symbol"),
        cheat("⌘F", "Find in file"),
        cheat("⌥⌘F", "Replace in file"),
        cheat("⌃G", "Go to line"),
    ))
    .style(|s| s.flex_col().items_start().gap(8.0));

    let col2 = stack((
        cheat("⌘/", "Toggle comment"),
        cheat("⌘T", "Toggle terminal"),
        cheat("⌘L", "Toggle agent panel"),
        cheat("⌘1", "Toggle sidebar"),
        cheat("⌘2", "Source control"),
        cheat("⌘3", "Toggle database"),
        cheat("⌘\\", "Split editor"),
        cheat("F12", "Go to definition"),
        cheat("F8", "Light / dark theme"),
    ))
    .style(|s| s.flex_col().items_start().gap(8.0));

    let cheats = stack((col1, col2)).style(|s| s.flex_row().gap(40.0));

    // ...which is centred as a whole, with the title centred above it.
    stack((
        welcome_glyph(),
        label(|| "The editor for the rest of us".to_string())
            .style(|s| s.color(theme::fg_dim()).font_size(13.0).margin_bottom(22.0)),
        recent_projects_view(state),
        cheats,
    ))
    .style(|s| s.flex_col().items_center())
}

/// One pane: a stack of all buffers, only this pane's active one visible.
/// The enclosing scope lines for `top_line`, using indentation: each ancestor
/// line has strictly smaller indentation. Outermost first.
///
/// `line(i)` reads one line, so this walks back from `top_line` through the
/// rope instead of copying the file — it runs on every scroll frame. The walk
/// gives up after a few thousand lines rather than scan a huge file to its top.
fn scope_headers<S: AsRef<str>>(
    line_count: usize,
    top_line: usize,
    line: impl Fn(usize) -> S,
) -> Vec<(usize, String)> {
    const MAX_LOOK_BACK: usize = 5000;
    if top_line == 0 || top_line >= line_count {
        return Vec::new();
    }
    let indent = |l: &str| l.len() - l.trim_start().len();
    let top = line(top_line);
    let mut min_indent = if top.as_ref().trim().is_empty() {
        usize::MAX
    } else {
        indent(top.as_ref())
    };
    let mut headers = Vec::new();
    for i in (top_line.saturating_sub(MAX_LOOK_BACK)..top_line).rev() {
        let l = line(i);
        let l = l.as_ref().trim_end_matches(['\n', '\r']);
        let trimmed = l.trim();
        if trimmed.is_empty() {
            continue;
        }
        let ind = indent(l);
        if ind < min_indent && (l.trim_end().ends_with('{') || trimmed.ends_with(':')) {
            headers.push((i, l.trim_end().to_string()));
            min_indent = ind;
            if ind == 0 {
                break;
            }
        } else if ind < min_indent {
            min_indent = ind;
        }
    }
    headers.reverse();
    headers.truncate(4);
    headers
}

/// Sticky-scroll header: shows the enclosing scope lines pinned at the top of
/// the editor as you scroll. Click a line to jump to it.
fn sticky_header(state: AppState, pane_idx: u8) -> impl IntoView {
    let active_sig = if pane_idx == 1 {
        state.editor.active2
    } else {
        state.editor.active
    };

    let headers = move || -> Vec<(usize, String)> {
        if !state.settings.get().sticky_scroll {
            return Vec::new();
        }
        let Some(id) = active_sig.get() else {
            return Vec::new();
        };
        let Some(buf) = state.buffer_by_id(id) else {
            return Vec::new();
        };
        // This pane's editor, not the one the buffer is worked in: with the
        // same file in both panes, each header follows its own scroll.
        let Some(editor) = buf.editor.track_in(pane_idx) else {
            return Vec::new();
        };
        let lh = editor.line_height(0) as f64;
        if lh <= 0.0 {
            return Vec::new();
        }
        let vp = editor.viewport.get();
        let top_line = (vp.y0 / lh).floor() as usize;
        buf.doc.cache_rev().get();
        let rope = buf.doc.rope_text();
        scope_headers(rope.num_lines(), top_line, |i| rope.line_content(i))
    };
    // A memo, so the list and its visibility only update when the headers
    // actually change — not on every scroll frame — and are computed once.
    let headers = floem::reactive::create_memo(move |_| headers());

    dyn_stack(
        move || headers.get().into_iter().enumerate().collect::<Vec<_>>(),
        |(i, h)| (*i, h.0),
        move |(_, (line_idx, text))| {
            label(move || text.clone())
                .style(move |s| {
                    s.width_full()
                        .padding_left(58.0)
                        .padding_right(10.0)
                        .padding_vert(2.0)
                        .font_family(theme::mono_family())
                        .font_size(state.editor.font_size.get() as f32)
                        .color(theme::fg())
                        .text_ellipsis()
                        .cursor(floem::style::CursorStyle::Pointer)
                        .hover(|s| s.background(theme::bg_hover()))
                })
                .on_click_stop(move |_| {
                    // The jump is in this pane, which the click focuses.
                    state.editor.focused.set(pane_idx);
                    state.goto_line(line_idx + 1, 1)
                })
        },
    )
    .style(move |s| {
        let s = s
            .absolute()
            .inset_top(0.0)
            .inset_left(0.0)
            .width_full()
            .flex_col()
            .background(theme::bg_panel())
            .border_bottom(1.0)
            .border_color(theme::border())
            .z_index(5);
        if headers.with(Vec::is_empty) {
            s.hide()
        } else {
            s
        }
    })
}

/// Whether `key` with `mods` is undo (`Some(false)`) or redo
/// (`Some(true)`), as the editor binds them: ⌘Z, ⌘⇧Z and ⌘Y on a Mac,
/// Ctrl elsewhere.
fn undo_key(key: &floem::keyboard::Key, mods: floem::keyboard::Modifiers) -> Option<bool> {
    let primary = if cfg!(target_os = "macos") {
        mods.meta() && !mods.control()
    } else {
        mods.control() && !mods.meta()
    };
    if !primary || mods.alt() {
        return None;
    }
    match key {
        floem::keyboard::Key::Character(c) if c.eq_ignore_ascii_case("z") => Some(mods.shift()),
        floem::keyboard::Key::Character(c) if c.eq_ignore_ascii_case("y") && !mods.shift() => {
            Some(true)
        }
        _ => None,
    }
}

fn pane(state: AppState, pane_idx: u8) -> impl IntoView {
    let active_sig: RwSignal<Option<u64>> = if pane_idx == 1 {
        state.editor.active2
    } else {
        state.editor.active
    };

    let editors = dyn_stack(
        move || state.editor.buffers.get(),
        |b| b.id,
        move |b| {
            let id = b.id;
            let win_origin = b.win_origin;
            let is_markdown = b.file.language == e_core::language::Language::Markdown;

            let te = text_editor_keys("", move |editor_sig, kp, mods| {
                // App shortcuts first (the editor otherwise swallows every key).
                if let KeyInput::Keyboard(key, physical) = &kp.key {
                    if handle_shortcut(state, key, Some(physical), mods) {
                        return CommandExecuted::Yes;
                    }
                    // ⌘Z / ⌘⇧Z (Ctrl elsewhere) past the start of this
                    // session's history go on into the saved undo tree.
                    if let Some(redo) = undo_key(key, mods) {
                        if state.history_step(redo) {
                            return CommandExecuted::Yes;
                        }
                    }
                    // Auto-pairing for plain typed brackets/quotes — and on
                    // macOS those typed with ⌥, as `[ ] { }` are on a
                    // Norwegian keyboard (⌥ chords were handled above).
                    if !mods.meta() && !mods.control() && (cfg!(target_os = "macos") || !mods.alt())
                    {
                        match key {
                            floem::keyboard::Key::Character(s) if s.chars().count() == 1 => {
                                let ch = s.chars().next().unwrap();
                                if matches!(
                                    ch,
                                    '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | '`'
                                ) && state.handle_autopair(ch)
                                {
                                    return CommandExecuted::Yes;
                                }
                            }
                            floem::keyboard::Key::Named(floem::keyboard::NamedKey::Backspace)
                                if state.handle_autopair_backspace() =>
                            {
                                return CommandExecuted::Yes;
                            }
                            // In a snippet, Tab and ⇧Tab move between its
                            // stops, even with suggestions up for what was
                            // typed into one (Enter takes a suggestion) —
                            // until the caret leaves the snippet.
                            floem::keyboard::Key::Named(floem::keyboard::NamedKey::Tab)
                                if state.snippet_jump(if mods.shift() { -1 } else { 1 }) =>
                            {
                                return CommandExecuted::Yes;
                            }
                            floem::keyboard::Key::Named(floem::keyboard::NamedKey::Escape) => {
                                state.end_snippet();
                            }
                            floem::keyboard::Key::Named(floem::keyboard::NamedKey::Tab)
                                if state.accept_ghost() =>
                            {
                                return CommandExecuted::Yes;
                            }
                            floem::keyboard::Key::Named(floem::keyboard::NamedKey::Tab)
                                if state.try_emmet_expand() =>
                            {
                                return CommandExecuted::Yes;
                            }
                            _ => {}
                        }
                    }
                }
                default_key_handler(editor_sig)(kp, mods)
            })
            .use_doc(Rc::new(crate::hints_doc::HintsDoc::new(
                b.doc.clone(),
                b.inlay_hints,
                b.ghost,
                state.runtime.lenses,
                b.file.path.clone(),
                b.annotations,
                b.alerts,
                b.evals,
            )) as Rc<dyn Document>)
            .styling(SyntaxStyling::new(
                b.highlights.clone(),
                b.diag_lines.clone(),
                b.git_marks.clone(),
                b.find_marks.clone(),
                b.bracket_marks.clone(),
                b.bp_marks.clone(),
                b.stop_line.clone(),
                b.test_marks.clone(),
                gutter_click(state, b.file.path.clone()),
                state.editor.font_size,
                b.tab_width,
            ))
            .editor_style(move |s| {
                // Prose wraps: a Markdown file reads as a document.
                let wrap = if state.editor.word_wrap.get() || is_markdown {
                    floem::views::editor::text::WrapMethod::EditorWidth
                } else {
                    floem::views::editor::text::WrapMethod::None
                };
                theme::editor_style(s)
                    .indent_guide(state.settings.get().indent_guides)
                    .wrap_method(wrap)
            })
            .style(|s| s.size_full());

            let editor_handle = te.editor().clone();
            // Splitting (or unsplitting) builds the panes' editors afresh:
            // carry the caret over from this pane's last editor, or open the
            // new pane where the other one is.
            if let Some(caret) = b
                .caret
                .get_in(pane_idx)
                .or_else(|| b.caret.get_in(1 - pane_idx.min(1)))
            {
                // The text may have shrunk since that caret was seen.
                let caret = crate::state::clamp_cursor(&caret, &b.doc.text()).unwrap_or(caret);
                editor_handle.cursor.set(caret);
            }
            b.editor.set_in(pane_idx, Some(editor_handle.clone()));
            {
                let cursor = editor_handle.cursor;
                let caret = b.caret;
                floem::reactive::create_effect(move |_| {
                    caret.set_in(pane_idx, Some(cursor.get()));
                });
            }

            // Intercept Up/Down/Enter/Tab to drive the completion popup. This
            // MUST be registered on the inner TextDocument (`b.doc`), not via
            // the builder's `.pre_command()`: that helper downcasts the current
            // doc to `TextDocument`, which fails after `.use_doc(HintsDoc)`, so
            // it silently did nothing — arrow keys and Enter never reached the
            // popup. `run_command` delegates HintsDoc -> b.doc, which dispatches
            // pre-commands keyed by editor id.
            b.doc.add_pre_command(editor_handle.id(), move |pre| {
                // Enter at the end of a list item, task or quote continues it
                // (an empty item ends the list) — unless a completion is up.
                if is_markdown
                    && matches!(pre.cmd, Command::Edit(EditCommand::InsertNewLine))
                    && !state.completion.open.get_untracked()
                    && state.markdown_newline()
                {
                    return CommandExecuted::Yes;
                }
                if state.completion.open.get_untracked() {
                    match pre.cmd {
                        Command::Move(MoveCommand::Down) => {
                            state.move_completion(1);
                            return CommandExecuted::Yes;
                        }
                        Command::Move(MoveCommand::Up) => {
                            state.move_completion(-1);
                            return CommandExecuted::Yes;
                        }
                        Command::Edit(EditCommand::InsertNewLine)
                        | Command::Edit(EditCommand::InsertTab)
                            if state.accept_completion() =>
                        {
                            return CommandExecuted::Yes;
                        }
                        _ => {}
                    }
                }
                CommandExecuted::No
            });

            // Give this editor keyboard focus whenever its buffer becomes the
            // active one (e.g. ⌘N, opening a file, switching tabs), so you can
            // type immediately without clicking into it first. We focus the
            // inner, keyboard-navigable editor view (`editor_view_id`), which is
            // set once that view is built.
            {
                let editor_handle = editor_handle.clone();
                floem::reactive::create_effect(move |_| {
                    let _ = state.editor.focus_pulse.get();
                    let vid = editor_handle.editor_view_id.get();
                    // Only the focused pane's editor takes the keyboard: with
                    // the same file in both panes, both are "active", and the
                    // pane that asked last used to win.
                    if active_sig.get() == Some(id)
                        && state.editor.focused.get() == pane_idx
                        && !state.any_overlay_open()
                    {
                        if let Some(vid) = vid {
                            floem::action::exec_after(
                                std::time::Duration::from_millis(0),
                                move |_| {
                                    // Re-check at fire time: a palette may have
                                    // opened since, and must keep focus.
                                    if !state.any_overlay_open() {
                                        vid.request_focus();
                                    }
                                },
                            );
                        }
                    }
                });
            }

            // Both panes build an editor for a new buffer in the same update;
            // each starts at the goto, which is dropped once both have.
            if let Some((l, c)) = b.pending_goto.get_untracked() {
                let offset = editor_handle.offset_of_line_col(l, c);
                editor_handle.cursor.set(Cursor::new(
                    CursorMode::Insert(Selection::caret(offset)),
                    None,
                    None,
                ));
                let pending = b.pending_goto;
                floem::action::exec_after(std::time::Duration::ZERO, move |_| pending.set(None));
            }

            container(te)
                .on_move(move |point| win_origin.set_in(pane_idx, point))
                .on_event(EventListener::PointerDown, move |_| {
                    state.editor.focused.set(pane_idx);
                    EventPropagation::Continue
                })
                // ⌥-click adds a cursor; a breakpoint is a click left of the
                // line number (the gutter) or F9. ⌥-click did both.
                .style(move |s| {
                    if active_sig.get() == Some(id) {
                        s.size_full()
                    } else {
                        s.hide()
                    }
                })
        },
    )
    .style(|s| s.size_full());

    stack((editors, sticky_header(state, pane_idx))).style(|s| s.size_full())
}

pub fn editor_area(state: AppState) -> impl IntoView {
    dyn_container(
        move || state.editor.split.get(),
        move |split| {
            if split {
                stack((
                    pane(state, 0).style(|s| {
                        s.flex_grow(1.0_f32)
                            .height_full()
                            .border_right(1.0)
                            .border_color(theme::border())
                    }),
                    pane(state, 1).style(|s| s.flex_grow(1.0_f32).height_full()),
                ))
                .style(|s| s.flex_row().size_full().background(theme::bg()))
                .into_any()
            } else {
                let placeholder = container(welcome(state)).style(move |s| {
                    let s = s
                        .absolute()
                        .inset(0.0)
                        .size_full()
                        .items_center()
                        .justify_center();
                    if state.editor.buffers.with(|b| b.is_empty()) {
                        s
                    } else {
                        s.hide()
                    }
                });
                stack((placeholder, pane(state, 0)))
                    .style(|s| s.size_full().background(theme::bg()))
                    .into_any()
            }
        },
    )
    .style(|s| s.size_full())
}

/// What a click in an editor's gutter does: the left lane sets or clears a
/// breakpoint, a test's mark beside the numbers runs that test again, and a
/// change bar by the text opens a peek at that hunk.
fn gutter_click(state: AppState, path: Option<std::path::PathBuf>) -> crate::styling::GutterClick {
    std::rc::Rc::new(move |line, lane| {
        let Some(path) = &path else {
            return false;
        };
        match lane {
            floem::views::editor::gutter::GutterLane::Left => {
                state.debug_toggle_breakpoint_at(path, line);
                true
            }
            floem::views::editor::gutter::GutterLane::Right => state.run_test_at_line(path, line),
            floem::views::editor::gutter::GutterLane::Changes => state.peek_hunk(path, line),
            floem::views::editor::gutter::GutterLane::Numbers => false,
        }
    })
}

/// The editor area: open buffers, which pane shows which, and how text is shown.
///
/// `Copy`, like `AppState`: signals and handles only.
#[derive(Clone, Copy)]
pub struct EditorArea {
    /// All open buffers, in tab order.
    pub buffers: floem::reactive::RwSignal<Vec<crate::state::Buffer>>,
    /// Pane 0's active buffer id.
    pub active: floem::reactive::RwSignal<Option<u64>>,
    /// Pane 1's active buffer id (split view).
    pub active2: floem::reactive::RwSignal<Option<u64>>,
    /// Is the editor split into two panes?
    pub split: floem::reactive::RwSignal<bool>,
    /// Which pane has focus (0 or 1).
    pub focused: floem::reactive::RwSignal<u8>,
    /// Bumped to give the active editor the keyboard again when its tab was
    /// already active (`e --wait` from the terminal, a panel closed).
    pub focus_pulse: floem::reactive::RwSignal<u64>,
    /// Timestamp (ms since epoch) of the last edit, for idle auto-save.
    pub last_edit: floem::reactive::RwSignal<u128>,
    /// Markdown reading-mode preview toggle.
    pub md_preview: floem::reactive::RwSignal<bool>,
    /// What the preview shows, while it is on screen.
    pub md_shown: floem::reactive::RwSignal<Option<crate::markdown_view::Shown>>,
    /// Git diff reading-mode toggle.
    pub diff_open: floem::reactive::RwSignal<bool>,
    /// File-comparison panel: `(left name, right name, diff lines)` when open.
    pub file_diff: floem::reactive::RwSignal<Option<(String, String, Vec<e_core::git::DiffLine>)>>,
    pub undo_open: floem::reactive::RwSignal<bool>,
    /// Bumped whenever the active buffer's undo tree changes (drives the panel).
    pub undo_rev: floem::reactive::RwSignal<u64>,
    /// Generation counter debouncing inline AI-completion requests.
    pub ghost_gen: floem::reactive::RwSignal<u64>,
    /// Buffer id awaiting a close confirmation (unsaved changes).
    pub close_confirm: floem::reactive::RwSignal<Option<u64>>,
    /// Editor font size (reactive, for zoom).
    pub font_size: floem::reactive::RwSignal<usize>,
    /// Whether soft word-wrap is enabled.
    pub word_wrap: floem::reactive::RwSignal<bool>,
    /// Bumped when blame data finishes loading, to refresh the status bar.
    pub blame_rev: floem::reactive::RwSignal<u64>,
}
