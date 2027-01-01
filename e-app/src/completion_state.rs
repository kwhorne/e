//! LSP-driven completion, hover, signature help and go-to-definition, plus the
//! Laravel/Livewire/Inertia-aware completion glue.
//!
//! Extracted from the former `state.rs` god-module (fields stay on `AppState`);
//! same pattern as [`crate::debug`] / [`crate::runtime`].

use std::sync::Arc;

use floem::ext_event::create_ext_action;
use floem::kurbo::Point;
use floem::reactive::{SignalGet, SignalUpdate, SignalWith};
use floem::views::editor::core::buffer::rope_text::RopeText;
use floem::views::editor::core::cursor::{Cursor, CursorMode};
use floem::views::editor::core::editor::EditType;
use floem::views::editor::core::selection::Selection;
use floem::views::editor::core::xi_rope::Rope;
use floem::views::editor::text::Document;

use e_core::language::Language;
use e_lsp::{path_to_uri, SignatureInfo};
use lsp_types::{CompletionItem, CompletionTextEdit, InsertTextFormat, TextEdit};
use serde_json::{json, Value};

use crate::laravel::{self, LaravelData};
use crate::state::{dedup_by_label, fan_out, is_word_char, word_start, AppState, Buffer};
use crate::{builtin_completion, framework_completion, snippets};

/// Sentinel `buffer_id` marking the completion popup as owned by the SQL console
/// (which is not a real editor buffer), so its accept path edits the console doc.
pub(crate) const CONSOLE_COMP_ID: u64 = u64::MAX;

/// Where `range` of the text `then` is in `now`, when all that was typed in
/// between is in one place outside it; `None` when it was typed inside it.
fn carried(then: &str, now: &str, range: (usize, usize)) -> Option<(usize, usize)> {
    let (a, b) = (then.as_bytes(), now.as_bytes());
    let same = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if same == a.len() && same == b.len() {
        return Some(range);
    }
    let rest = a.len().min(b.len()) - same;
    let tail = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(rest)
        .take_while(|(x, y)| x == y)
        .count();
    let (s, e) = range;
    if e <= same {
        Some(range)
    } else if s >= a.len() - tail {
        let moved = |o: usize| o + b.len() - a.len();
        Some((moved(s), moved(e)))
    } else {
        None
    }
}

/// Where `p`, a position in the text `before` a completion went in at
/// `insert_start`, is now that what follows has moved by `delta` bytes.
fn moved_offset(before: &Rope, p: lsp_types::Position, insert_start: usize, delta: isize) -> usize {
    let line = (p.line as usize).min(before.last_line());
    let start = before.offset_of_line(line);
    // On its line, and never past the line's own end.
    let o = (start + p.character as usize).min(before.line_end_offset(line, true));
    if o >= insert_start {
        (o as isize + delta).max(0) as usize
    } else {
        o
    }
}

impl AppState {
    // ---- Completion & hover --------------------------------------------

    /// After an edit in a PHP buffer, decide whether to (re)trigger completion.
    pub fn autocomplete_after_edit(&self, buffer_id: u64) {
        // The edit was a completion being accepted, not typing.
        // So is the import it brings, as long as the caret stays put.
        if let Some((bid, at)) = self.completion.accepted_at.get_untracked() {
            let caret = self
                .buffer_by_id(buffer_id)
                .and_then(|b| b.editor.get_untracked())
                .map(|e| e.cursor.get_untracked().offset());
            if bid == buffer_id && caret == Some(at) {
                return;
            }
            self.completion.accepted_at.set(None);
        }
        // Laravel helper strings take priority over generic PHP completion.
        if self.try_laravel_completion(buffer_id) {
            return;
        }
        // Schema-aware completion inside raw SQL strings (DB::select("…"), …).
        if self.try_sql_completion(buffer_id) {
            return;
        }
        let Some(buf) = self.buffer_by_id(buffer_id) else {
            return;
        };
        let Some(editor) = buf.editor.get_untracked() else {
            return;
        };
        let offset = editor.cursor.get_untracked().offset();
        // Only the two characters before the caret matter here; slice just
        // those out of the rope instead of copying the whole document (and
        // then all of it again as a `Vec<char>`) on every keystroke.
        let rope = buf.doc.text();
        let upto = offset.min(rope.len());
        let from = (upto.saturating_sub(8)..=upto)
            .find(|&i| rope.is_codepoint_boundary(i))
            .unwrap_or(upto);
        let tail = rope.slice_to_cow(from..upto);
        let mut back = tail.chars().rev();
        let last = back.next();
        let prev = back.next();

        // Signature help on call punctuation.
        match last {
            Some('(') | Some(',') => self.request_signature_help(buffer_id),
            Some(')') => self.close_signature(),
            _ => {}
        }

        // A word goes on; `->` and `::` always ask; any other character asks
        // when a server for the file lists it as one of its own triggers
        // (`.` for most languages, `<` in HTML, `$` and `\` for PHP…).
        let trigger = match last {
            Some(c) if is_word_char(c) => true,
            Some('>') if prev == Some('-') => true,
            Some(':') if prev == Some(':') => true,
            Some(c) => self
                .lsp_clients_for(buf.file.language)
                .iter()
                .any(|client| client.completion_triggers().contains(&c)),
            None => false,
        };

        if trigger {
            self.request_completion(buffer_id);
        } else {
            self.close_completion();
        }
    }

    /// Schema-aware completion when the cursor is inside a raw-SQL string in PHP:
    /// table names after FROM/JOIN/…, column names elsewhere, from the live DB
    /// schema cache. Returns whether it presented completions.
    pub(crate) fn try_sql_completion(&self, buffer_id: u64) -> bool {
        let Some(buf) = self.buffer_by_id(buffer_id) else {
            return false;
        };
        if buf.file.language != Language::Php || buf.large {
            return false;
        }
        // Finding the SQL string parses the whole file; with no schema to
        // complete from (no database connected) there is nothing to find.
        let schema = self.db.schema_cache.get_untracked();
        if schema.is_empty() {
            return false;
        }
        let Some(editor) = buf.editor.get_untracked() else {
            return false;
        };
        let cursor = editor.cursor.get_untracked();
        let offset = cursor.offset();
        let text = buf.doc.text().to_string();
        let Some((rs, re)) = e_core::syntax::php_sql_range_at(&text, offset) else {
            return false;
        };
        if offset < rs || offset > re || re > text.len() {
            return false;
        }
        let Some((typed, items)) =
            crate::sql_complete::complete(&text[rs..re], offset - rs, &schema)
        else {
            return false;
        };
        let start = offset - typed;

        let (_, below) = editor.points_of_offset(start, cursor.affinity);
        let vp = editor.viewport.get_untracked();
        let win = buf.win_origin.get_untracked();
        let comp = self.completion;
        comp.anchor
            .set(Point::new(win.x + below.x - vp.x0, win.y + below.y - vp.y0));
        comp.buffer_id.set(Some(buffer_id));
        comp.start_offset.set(start);
        comp.items.set(items);
        comp.selected.set(0);
        comp.open.set(true);
        true
    }

    /// Schema-aware completion for the standalone SQL console. Triggered on
    /// typing in the console; the whole document is SQL. Closes the popup when
    /// there's nothing to offer.
    pub(crate) fn console_sql_completion(&self) {
        let comp = self.completion;
        let close_if_ours = || {
            if comp.buffer_id.get_untracked() == Some(CONSOLE_COMP_ID) {
                comp.open.set(false);
            }
        };
        let (Some(editor), Some(doc)) = (
            self.db.console_editor.get_untracked(),
            self.db.console_doc.get_untracked(),
        ) else {
            return;
        };
        let cursor = editor.cursor.get_untracked();
        let offset = cursor.offset();
        let text = doc.text().to_string();
        if offset > text.len() {
            close_if_ours();
            return;
        }
        // The schema of the database the console runs against, not the
        // project's `.env` one.
        let Some(schema) = self.db_console_schema().filter(|s| !s.is_empty()) else {
            close_if_ours();
            return;
        };
        let Some((typed, items)) = crate::sql_complete::complete(&text, offset, &schema) else {
            close_if_ours();
            return;
        };
        let start = offset - typed;
        let (_, below) = editor.points_of_offset(start, cursor.affinity);
        let vp = editor.viewport.get_untracked();
        let win = self.db.console_win.get_untracked();
        comp.anchor
            .set(Point::new(win.x + below.x - vp.x0, win.y + below.y - vp.y0));
        comp.buffer_id.set(Some(CONSOLE_COMP_ID));
        comp.start_offset.set(start);
        comp.items.set(items);
        comp.selected.set(0);
        comp.open.set(true);
    }

    /// Accept the selected console completion into the console document.
    /// Returns false if the popup isn't the console's (so callers fall through).
    pub(crate) fn accept_console_completion(&self) -> bool {
        let comp = self.completion;
        if !comp.open.get_untracked() || comp.buffer_id.get_untracked() != Some(CONSOLE_COMP_ID) {
            return false;
        }
        let items = comp.items.get_untracked();
        if items.is_empty() {
            return false;
        }
        let sel = comp.selected.get_untracked().min(items.len() - 1);
        let insert = items[sel]
            .insert_text
            .clone()
            .unwrap_or_else(|| items[sel].label.clone());
        let (Some(editor), Some(doc)) = (
            self.db.console_editor.get_untracked(),
            self.db.console_doc.get_untracked(),
        ) else {
            return false;
        };
        let end = editor.cursor.get_untracked().offset();
        let start = comp.start_offset.get_untracked().min(end);
        comp.open.set(false);
        doc.edit_single(
            Selection::region(start, end),
            &insert,
            EditType::InsertChars,
        );
        let pos = start + insert.len();
        editor.cursor.set(Cursor::new(
            CursorMode::Insert(Selection::caret(pos)),
            None,
            None,
        ));
        true
    }

    pub fn request_completion(&self, buffer_id: u64) {
        if self.try_laravel_completion(buffer_id) {
            return;
        }
        let Some(buf) = self.buffer_by_id(buffer_id) else {
            return;
        };
        let Some(editor) = buf.editor.get_untracked() else {
            return;
        };

        let cursor = editor.cursor.get_untracked();
        let offset = cursor.offset();
        let (line, col) = editor.offset_to_line_col(offset);

        let text = buf.doc.text().to_string();

        // Framework-aware completion (Flux UI, Livewire, Tailwind, Vue, Svelte)
        // takes priority and replaces the whole multi-segment token.
        let upto = offset.min(text.len());
        let line_start = text[..upto].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let line_before = &text[line_start..upto];

        // Livewire: `wire:model="…"` completes from the component's public props.
        if let Some(partial) = crate::livewire::wire_model_partial(line_before) {
            if let Some(items) = self.livewire_property_items(&buf, &partial) {
                let comp = self.completion;
                let fstart = offset.saturating_sub(partial.len());
                let (_, below) = editor.points_of_offset(fstart, cursor.affinity);
                let vp = editor.viewport.get_untracked();
                let win = buf.win_origin.get_untracked();
                let anchor = Point::new(win.x + below.x - vp.x0, win.y + below.y - vp.y0);
                comp.buffer_id.set(Some(buffer_id));
                comp.start_offset.set(fstart);
                comp.anchor.set(anchor);
                comp.items.set(items);
                comp.selected.set(0);
                comp.open.set(true);
                return;
            }
        }

        // Inertia: `Inertia::render('…')` completes from existing page components.
        if let Some(partial) = crate::inertia::render_partial(line_before) {
            let pages = crate::inertia::list_pages(&self.root.get_untracked());
            let lower = partial.to_lowercase();
            let items: Vec<lsp_types::CompletionItem> = pages
                .into_iter()
                .filter(|p| lower.is_empty() || p.to_lowercase().contains(&lower))
                .map(|p| lsp_types::CompletionItem {
                    label: p.clone(),
                    insert_text: Some(p.clone()),
                    kind: Some(lsp_types::CompletionItemKind::FILE),
                    detail: Some("Inertia page".to_string()),
                    ..Default::default()
                })
                .collect();
            if !items.is_empty() {
                let comp = self.completion;
                let fstart = offset.saturating_sub(partial.len());
                let (_, below) = editor.points_of_offset(fstart, cursor.affinity);
                let vp = editor.viewport.get_untracked();
                let win = buf.win_origin.get_untracked();
                let anchor = Point::new(win.x + below.x - vp.x0, win.y + below.y - vp.y0);
                comp.buffer_id.set(Some(buffer_id));
                comp.start_offset.set(fstart);
                comp.anchor.set(anchor);
                comp.items.set(items);
                comp.selected.set(0);
                comp.open.set(true);
                return;
            }
        }

        // Ziggy: `route('…')` in JS completes from the Laravel route table.
        if matches!(
            buf.file.language,
            Language::TypeScript
                | Language::Tsx
                | Language::JavaScript
                | Language::Vue
                | Language::Svelte
        ) {
            if let Some(partial) = crate::inertia::route_partial(line_before) {
                if let Some(data) = self.project.laravel.get_untracked() {
                    let lower = partial.to_lowercase();
                    let items: Vec<lsp_types::CompletionItem> = data
                        .routes
                        .iter()
                        .filter(|r| {
                            !r.name.is_empty()
                                && (lower.is_empty() || r.name.to_lowercase().contains(&lower))
                        })
                        .map(|r| lsp_types::CompletionItem {
                            label: r.name.clone(),
                            insert_text: Some(r.name.clone()),
                            kind: Some(lsp_types::CompletionItemKind::FUNCTION),
                            detail: Some(format!("{} {}", r.methods, r.uri)),
                            ..Default::default()
                        })
                        .collect();
                    if !items.is_empty() {
                        let comp = self.completion;
                        let fstart = offset.saturating_sub(partial.len());
                        let (_, below) = editor.points_of_offset(fstart, cursor.affinity);
                        let vp = editor.viewport.get_untracked();
                        let win = buf.win_origin.get_untracked();
                        let anchor = Point::new(win.x + below.x - vp.x0, win.y + below.y - vp.y0);
                        comp.buffer_id.set(Some(buffer_id));
                        comp.start_offset.set(fstart);
                        comp.anchor.set(anchor);
                        comp.items.set(items);
                        comp.selected.set(0);
                        comp.open.set(true);
                        return;
                    }
                }
            }
        }

        // Inertia shared props: `$page.props.…` from HandleInertiaRequests::share().
        if matches!(
            buf.file.language,
            Language::TypeScript
                | Language::Tsx
                | Language::JavaScript
                | Language::Vue
                | Language::Svelte
        ) {
            if let Some(partial) = crate::inertia::props_partial(line_before) {
                let lower = partial.to_lowercase();
                let items: Vec<lsp_types::CompletionItem> =
                    crate::inertia::shared_props(&self.root.get_untracked())
                        .into_iter()
                        .filter(|p| p.to_lowercase().starts_with(&lower))
                        .map(|p| lsp_types::CompletionItem {
                            label: p.clone(),
                            insert_text: Some(p.clone()),
                            kind: Some(lsp_types::CompletionItemKind::FIELD),
                            detail: Some("Inertia shared prop".to_string()),
                            ..Default::default()
                        })
                        .collect();
                if !items.is_empty() {
                    let comp = self.completion;
                    let fstart = offset.saturating_sub(partial.len());
                    let (_, below) = editor.points_of_offset(fstart, cursor.affinity);
                    let vp = editor.viewport.get_untracked();
                    let win = buf.win_origin.get_untracked();
                    let anchor = Point::new(win.x + below.x - vp.x0, win.y + below.y - vp.y0);
                    comp.buffer_id.set(Some(buffer_id));
                    comp.start_offset.set(fstart);
                    comp.anchor.set(anchor);
                    comp.items.set(items);
                    comp.selected.set(0);
                    comp.open.set(true);
                    return;
                }
            }
        }

        // Laravel query builder: column names inside `where('…')`, `orderBy()`,
        // `select()`, … and relationship names inside `with()`, `whereHas()`.
        if matches!(buf.file.language, Language::Php | Language::Blade) {
            if let Some(ctx) = crate::querycomplete::context(line_before) {
                let root = self.root.get_untracked();
                if let Some(target) = crate::querycomplete::resolve_target(&text, offset, &root) {
                    let lower = ctx.partial.to_lowercase();
                    let items: Vec<lsp_types::CompletionItem> = if ctx.relation {
                        target
                            .model
                            .as_ref()
                            .map(|m| crate::relations::relation_names(&root, m))
                            .unwrap_or_default()
                            .into_iter()
                            .filter(|r| lower.is_empty() || r.to_lowercase().starts_with(&lower))
                            .map(|r| lsp_types::CompletionItem {
                                label: r.clone(),
                                insert_text: Some(r),
                                kind: Some(lsp_types::CompletionItemKind::REFERENCE),
                                detail: Some("relation".to_string()),
                                ..Default::default()
                            })
                            .collect()
                    } else {
                        self.db.schema_cache.with_untracked(|schema| {
                            schema
                                .get(&target.table)
                                .map(|cols| {
                                    cols.iter()
                                        .filter(|c| {
                                            lower.is_empty()
                                                || c.name.to_lowercase().starts_with(&lower)
                                        })
                                        .map(|c| lsp_types::CompletionItem {
                                            label: c.name.clone(),
                                            insert_text: Some(c.name.clone()),
                                            kind: Some(lsp_types::CompletionItemKind::FIELD),
                                            detail: Some(format!(
                                                "{} · {}",
                                                c.data_type, target.table
                                            )),
                                            ..Default::default()
                                        })
                                        .collect()
                                })
                                .unwrap_or_default()
                        })
                    };
                    if !items.is_empty() {
                        let comp = self.completion;
                        let fstart = offset.saturating_sub(ctx.partial.len());
                        let (_, below) = editor.points_of_offset(fstart, cursor.affinity);
                        let vp = editor.viewport.get_untracked();
                        let win = buf.win_origin.get_untracked();
                        let anchor = Point::new(win.x + below.x - vp.x0, win.y + below.y - vp.y0);
                        comp.buffer_id.set(Some(buffer_id));
                        comp.start_offset.set(fstart);
                        comp.anchor.set(anchor);
                        comp.items.set(items);
                        comp.selected.set(0);
                        comp.open.set(true);
                        return;
                    }
                }
            }
        }

        // Gate/policy abilities inside `can()`/`authorize()`/`@can`/`Gate::allows()`.
        if matches!(buf.file.language, Language::Php | Language::Blade) {
            if let Some(partial) =
                crate::inertia::call_string_partial(line_before, crate::policies::CALLS)
            {
                let root = self.root.get_untracked();
                let lower = partial.to_lowercase();
                let items: Vec<lsp_types::CompletionItem> = crate::policies::abilities(&root)
                    .into_iter()
                    .filter(|(n, _, _)| lower.is_empty() || n.to_lowercase().starts_with(&lower))
                    .map(|(n, _, _)| lsp_types::CompletionItem {
                        label: n.clone(),
                        insert_text: Some(n),
                        kind: Some(lsp_types::CompletionItemKind::VALUE),
                        detail: Some("ability".to_string()),
                        ..Default::default()
                    })
                    .collect();
                if !items.is_empty() {
                    let comp = self.completion;
                    let fstart = offset.saturating_sub(partial.len());
                    let (_, below) = editor.points_of_offset(fstart, cursor.affinity);
                    let vp = editor.viewport.get_untracked();
                    let win = buf.win_origin.get_untracked();
                    let anchor = Point::new(win.x + below.x - vp.x0, win.y + below.y - vp.y0);
                    comp.buffer_id.set(Some(buffer_id));
                    comp.start_offset.set(fstart);
                    comp.anchor.set(anchor);
                    comp.items.set(items);
                    comp.selected.set(0);
                    comp.open.set(true);
                    return;
                }
            }
        }

        // Validation rule names inside `validate([…])` / FormRequest `rules()`,
        // and the tables and columns `exists:` / `unique:` name, from the live schema.
        if matches!(buf.file.language, Language::Php | Language::Blade) {
            if let Some(ctx) = crate::validation::param_context(line_before) {
                let schema = self.db.schema_cache.get_untracked();
                let (partial, names): (String, Vec<(String, String)>) = match ctx {
                    crate::validation::ParamCtx::Table { partial } => {
                        let mut tables: Vec<String> = schema.keys().cloned().collect();
                        tables.sort();
                        (
                            partial,
                            tables
                                .into_iter()
                                .map(|t| (t, "table".to_string()))
                                .collect(),
                        )
                    }
                    crate::validation::ParamCtx::Column { table, partial } => (
                        partial,
                        schema
                            .get(&table)
                            .map(|cols| {
                                cols.iter()
                                    .map(|c| (c.name.clone(), format!("{} · {table}", c.data_type)))
                                    .collect()
                            })
                            .unwrap_or_default(),
                    ),
                };
                let items: Vec<lsp_types::CompletionItem> = names
                    .into_iter()
                    .filter(|(n, _)| n.starts_with(&partial))
                    .map(|(n, detail)| lsp_types::CompletionItem {
                        label: n.clone(),
                        insert_text: Some(n),
                        kind: Some(lsp_types::CompletionItemKind::FIELD),
                        detail: Some(detail),
                        ..Default::default()
                    })
                    .collect();
                if !items.is_empty() {
                    let fstart = offset.saturating_sub(partial.len());
                    self.show_string_completions(&buf, &editor, buffer_id, fstart, items);
                    return;
                }
            }
            if let Some(partial) = crate::validation::rule_partial(line_before)
                .filter(|_| crate::validation::in_rules_context(&text[..upto]))
            {
                let items: Vec<lsp_types::CompletionItem> = crate::validation::rule_names(&partial)
                    .into_iter()
                    .map(|r| lsp_types::CompletionItem {
                        label: r.to_string(),
                        insert_text: Some(r.to_string()),
                        kind: Some(lsp_types::CompletionItemKind::KEYWORD),
                        detail: Some("validation rule".to_string()),
                        ..Default::default()
                    })
                    .collect();
                if !items.is_empty() {
                    let comp = self.completion;
                    let fstart = offset.saturating_sub(partial.len());
                    let (_, below) = editor.points_of_offset(fstart, cursor.affinity);
                    let vp = editor.viewport.get_untracked();
                    let win = buf.win_origin.get_untracked();
                    let anchor = Point::new(win.x + below.x - vp.x0, win.y + below.y - vp.y0);
                    comp.buffer_id.set(Some(buffer_id));
                    comp.start_offset.set(fstart);
                    comp.anchor.set(anchor);
                    comp.items.set(items);
                    comp.selected.set(0);
                    comp.open.set(true);
                    return;
                }
            }
        }

        if let Some((rep, items)) =
            framework_completion::completions(buf.file.language, line_before)
        {
            let comp = self.completion;
            let fstart = offset.saturating_sub(rep);
            let (_, below) = editor.points_of_offset(fstart, cursor.affinity);
            let vp = editor.viewport.get_untracked();
            let win = buf.win_origin.get_untracked();
            let anchor = Point::new(win.x + below.x - vp.x0, win.y + below.y - vp.y0);
            comp.buffer_id.set(Some(buffer_id));
            comp.start_offset.set(fstart);
            comp.anchor.set(anchor);
            comp.items.set(items);
            comp.selected.set(0);
            comp.open.set(true);
            return;
        }

        let start = word_start(&text, offset);
        let word = text[start..offset.min(text.len())].to_string();

        // Anchor the popup at the start of the replaced word.
        let (_, below) = editor.points_of_offset(start, cursor.affinity);
        let vp = editor.viewport.get_untracked();
        let win = buf.win_origin.get_untracked();
        let anchor = Point::new(win.x + below.x - vp.x0, win.y + below.y - vp.y0);

        let comp = self.completion;
        comp.buffer_id.set(Some(buffer_id));
        comp.start_offset.set(start);
        comp.anchor.set(anchor);

        // Snippets are a table lookup — offered once a word is begun, not after
        // `->` or `.`, where only members make sense. The built-ins — keywords,
        // every word in the buffer, and Eloquent columns (which reads the
        // model's class file for its table) — scan the whole document, so with
        // a language server in play they run on the request thread alongside it.
        let snippet_items = if word.is_empty() {
            Vec::new()
        } else {
            snippets::completion_items(buf.file.language, &word)
        };
        // The character just typed, when it isn't part of a word: servers that
        // list it among their triggers are told so.
        let typed = text[..offset.min(text.len())]
            .chars()
            .next_back()
            .filter(|c| !is_word_char(*c));
        let lsp_word = word.clone();
        let language = buf.file.language;
        let root = self.root.get_untracked();
        let schema = self.db.schema_cache.get_untracked();
        let file = buf.file.path.clone();
        let builtin = move |text: &str| {
            let mut items = builtin_completion::items(language, &word, text);
            if let Some((_, cols)) =
                crate::eloquent::complete(language, text, offset, &root, file.as_deref(), &schema)
            {
                items.extend(cols);
            }
            items
        };

        let show = move |items: Vec<lsp_types::CompletionItem>| {
            let items = dedup_by_label(items);
            if items.is_empty() {
                comp.open.set(false);
            } else {
                comp.items.set(items);
                comp.asked_at.set(offset);
                comp.selected.set(0);
                comp.open.set(true);
            }
        };

        // A new generation: whatever an earlier, slower request returns from
        // now on is stale and must not replace what this keystroke shows.
        let gen = comp.gen.get_untracked() + 1;
        comp.gen.set(gen);

        let clients = self.lsp_all_for_active();
        match (clients.is_empty(), buf.uri.clone()) {
            (false, Some(uri)) => {
                type Items = Vec<lsp_types::CompletionItem>;
                let send =
                    create_ext_action(self.cx, move |(lsp, builtin_items): (Items, Items)| {
                        if comp.gen.get_untracked() != gen {
                            return;
                        }
                        let mut items = snippet_items;
                        items.extend(lsp);
                        items.extend(builtin_items);
                        show(items);
                    });
                std::thread::spawn(move || {
                    let builtin_items = builtin(&text);
                    // Merge every server's suggestions (intelephense + laravel-lsp),
                    // asked in parallel, remembering which one offered each:
                    // resolving an item later (for its `use` import) has to go
                    // back to the same server.
                    let per_server = fan_out(&clients, |client| {
                        let trigger = typed.filter(|c| client.completion_triggers().contains(c));
                        client
                            .completion_triggered(&uri, line as u32, col as u32, trigger)
                            .unwrap_or_default()
                            .into_iter()
                            .map(|it| tag_source(it, client.name()))
                            .collect::<Vec<_>>()
                    });
                    let lsp = rank_server_items(&lsp_word, per_server.into_iter().flatten());
                    send((lsp, builtin_items));
                });
            }
            _ => {
                let mut items = snippet_items;
                items.extend(builtin(&text));
                show(items);
            }
        }
    }

    pub fn move_completion(&self, delta: i64) {
        let comp = self.completion;
        let len = comp.items.with(|i| i.len());
        if len == 0 {
            return;
        }
        let cur = comp.selected.get_untracked() as i64;
        let next = (cur + delta).clamp(0, len as i64 - 1) as usize;
        comp.selected.set(next);
    }

    pub fn close_completion(&self) {
        // Bump the generation too, so a request still in flight can't reopen
        // the popup the user just dismissed (or typed past).
        self.completion.gen.update(|g| *g += 1);
        if self.completion.open.get_untracked() {
            self.completion.open.set(false);
        }
    }

    /// Insert the selected completion. Returns true if something was inserted.
    pub fn accept_completion(&self) -> bool {
        let comp = self.completion;
        if !comp.open.get_untracked() {
            return false;
        }
        let items = comp.items.get_untracked();
        if items.is_empty() {
            return false;
        }
        let sel = comp.selected.get_untracked().min(items.len() - 1);
        let item = &items[sel];
        let is_snippet = item.detail.as_deref() == Some("snippet");
        let insert = item
            .insert_text
            .clone()
            .unwrap_or_else(|| item.label.clone());
        let label = item.label.clone();

        let Some(bid) = comp.buffer_id.get_untracked() else {
            return false;
        };
        let Some(buf) = self.buffer_by_id(bid) else {
            return false;
        };
        let Some(editor) = buf.editor.get_untracked() else {
            return false;
        };

        let end = editor.cursor.get_untracked().offset();
        let start = comp.start_offset.get_untracked().min(end);
        comp.open.set(false);

        if is_snippet {
            if let Some(body) = snippets::body(buf.file.language, &label) {
                self.insert_snippet(&buf, start, end, &body);
                return true;
            }
        }

        // The server's own edit range beats our word start when it has one: it
        // knows exactly what it meant to replace (`$this->na` and friends). Its
        // end was measured from the caret when it was asked; what it reached
        // past the caret then (the rest of a word completed in the middle) is
        // past the caret now.
        let asked_at = comp.asked_at.get_untracked();
        let (start, end, insert) = match &item.text_edit {
            Some(CompletionTextEdit::Edit(e)) => {
                let s = editor
                    .offset_of_line_col(
                        e.range.start.line as usize,
                        e.range.start.character as usize,
                    )
                    .min(end);
                let mut until = end;
                if e.range.end.line == e.range.start.line {
                    let server_end = editor.offset_of_line_col(
                        e.range.end.line as usize,
                        e.range.end.character as usize,
                    );
                    // Counted on from the caret within its line (which
                    // also keeps it on a character boundary).
                    let (l, c) = editor.offset_to_line_col(end);
                    until = editor.offset_of_line_col(l, c + server_end.saturating_sub(asked_at));
                }
                (s, until, e.new_text.clone())
            }
            Some(CompletionTextEdit::InsertAndReplace(e)) => (
                editor
                    .offset_of_line_col(
                        e.insert.start.line as usize,
                        e.insert.start.character as usize,
                    )
                    .min(end),
                end,
                e.new_text.clone(),
            ),
            None => (start, end, insert),
        };
        // What the server's other edits count their lines in.
        let before = buf.doc.text();
        // A server's snippet (`name(${1:arg})`): placeholders and Tab.
        if item.insert_text_format == Some(InsertTextFormat::SNIPPET) {
            let inserted = self.insert_snippet(&buf, start, end, &insert);
            let delta = inserted as isize - (end - start) as isize;
            self.apply_completion_extras(&buf, item.clone(), &before, start, delta);
            return true;
        }
        buf.doc.edit_single(
            Selection::region(start, end),
            &insert,
            EditType::InsertChars,
        );
        // Place the caret at the end of the inserted text (not at the old
        // offset, which would land in the middle of a longer completion).
        let pos = start + insert.len();
        editor.cursor.set(Cursor::new(
            CursorMode::Insert(Selection::caret(pos)),
            None,
            None,
        ));
        self.completion.accepted_at.set(Some((bid, pos)));
        // Imports and the like: attached to the item, or fetched from the
        // server that offered it. Shifted past the text we just inserted.
        let delta = insert.len() as isize - (end - start) as isize;
        self.apply_completion_extras(&buf, item.clone(), &before, start, delta);
        true
    }

    /// Replace `start..end` with a snippet body and put the caret on its
    /// first stop (its placeholder selected); Tab goes on from there. Returns
    /// the length of the text inserted.
    fn insert_snippet(&self, buf: &Buffer, start: usize, end: usize, body: &str) -> usize {
        let Some(editor) = buf.editor.get_untracked() else {
            return 0;
        };
        let indent = {
            let text = buf.doc.text();
            let line_start = text.offset_of_line(text.line_of_offset(start));
            text.slice_to_cow(line_start..start)
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .collect::<String>()
        };
        let expanded = snippets::expand(body, &indent);
        buf.doc.edit_single(
            Selection::region(start, end),
            &expanded.text,
            EditType::InsertChars,
        );
        self.close_completion();
        let len = buf.doc.text().len();
        let session = snippets::Session::start(buf.id, &expanded, start, len);
        let (s, e) = session.as_ref().map(|ses| ses.stops[0]).unwrap_or_else(|| {
            let (s, e) = expanded.stops[0];
            (start + s, start + e)
        });
        editor.cursor.set(Cursor::new(
            CursorMode::Insert(Selection::region(s, e)),
            None,
            None,
        ));
        // Not typing: no popup over the placeholder to take the Tab.
        let caret = editor.cursor.get_untracked().offset();
        self.completion.accepted_at.set(Some((buf.id, caret)));
        self.completion.snippet.set(session);
        expanded.text.len()
    }

    /// Tab (`by` 1) or ⇧Tab (-1) in a snippet being filled in: select the
    /// next stop. False when there is no snippet, or the caret has left it —
    /// then Tab is Tab.
    pub fn snippet_jump(&self, by: isize) -> bool {
        let Some(mut session) = self.completion.snippet.get_untracked() else {
            return false;
        };
        let active = self.active_buffer();
        let Some((buf, editor)) = active
            .filter(|b| b.id == session.buffer_id)
            .and_then(|b| Some((b.clone(), b.editor.get_untracked()?)))
        else {
            self.completion.snippet.set(None);
            return false;
        };
        let caret = editor.cursor.get_untracked().offset();
        let len = buf.doc.text().len();
        let Some((s, e)) = session.advance(by, caret, len) else {
            self.completion.snippet.set(None);
            return false;
        };
        self.close_completion();
        editor.cursor.set(Cursor::new(
            CursorMode::Insert(Selection::region(s, e)),
            None,
            None,
        ));
        let done = session.finished();
        self.completion.snippet.set((!done).then_some(session));
        true
    }

    /// Esc, or a click elsewhere: the snippet is done.
    pub fn end_snippet(&self) {
        if self.completion.snippet.with_untracked(Option::is_some) {
            self.completion.snippet.set(None);
        }
    }

    /// Apply a completion's `additionalTextEdits` — typically the `use` import
    /// for a class picked from another namespace. Servers attach them lazily, so
    /// when they're missing the item is resolved with the server that offered it
    /// and the edits land a moment later.
    fn apply_completion_extras(
        &self,
        buf: &Buffer,
        item: CompletionItem,
        before: &Rope,
        insert_start: usize,
        delta: isize,
    ) {
        let (source, item) = untag_source(item);
        if let Some(extra) = item.additional_text_edits.clone().filter(|e| !e.is_empty()) {
            self.apply_additional_edits(buf, &extra, before, insert_start, delta, None);
            return;
        }
        let (Some(source), Some(uri)) = (source, buf.uri.clone()) else {
            return;
        };
        let Some(client) = self
            .lsp_clients_for(buf.file.language)
            .into_iter()
            .find(|c| c.name() == source && c.supports_completion_resolve())
        else {
            return;
        };
        let bid = buf.id;
        let app = *self;
        let before = before.clone();
        // The server may take a moment, and the user goes on typing.
        let then = buf.doc.text();
        self.spawn_bg(
            move || client.resolve_completion(&uri, &item).ok(),
            move |resolved: Option<CompletionItem>| {
                let Some(extra) = resolved
                    .and_then(|r| r.additional_text_edits)
                    .filter(|e| !e.is_empty())
                else {
                    return;
                };
                if let Some(buf) = app.buffer_by_id(bid) {
                    app.apply_additional_edits(
                        &buf,
                        &extra,
                        &before,
                        insert_start,
                        delta,
                        Some(&then),
                    );
                }
            },
        );
    }

    /// Apply edits the server computed *before* our completion insert, so in
    /// the text `before` it: anything at or past `insert_start` has moved by
    /// `delta` bytes since. `then` is the text right after the insert, when
    /// more may have been typed since. Applied
    /// last-first so earlier offsets stay valid, and the caret is carried along
    /// (direct document edits don't move it).
    fn apply_additional_edits(
        &self,
        buf: &Buffer,
        edits: &[TextEdit],
        before: &Rope,
        insert_start: usize,
        delta: isize,
        then: Option<&Rope>,
    ) {
        let Some(editor) = buf.editor.get_untracked() else {
            return;
        };
        let mut offs: Vec<(usize, usize, String)> = edits
            .iter()
            .map(|e| {
                let at = |p: lsp_types::Position| moved_offset(before, p, insert_start, delta);
                let s = at(e.range.start);
                (s, at(e.range.end).max(s), e.new_text.clone())
            })
            .collect();
        if let Some(then) = then {
            let (then, now) = (then.to_string(), buf.doc.text().to_string());
            for (s, e, _) in &mut offs {
                let Some(range) = carried(&then, &now, (*s, *e)) else {
                    Self::notify("The import wasn't added: the text there has changed meanwhile");
                    return;
                };
                (*s, *e) = range;
            }
        }
        let caret = editor.cursor.get_untracked().offset();
        let caret_shift: isize = offs
            .iter()
            .filter(|(s, _, _)| *s < caret)
            .map(|(s, t, text)| text.len() as isize - (t - s) as isize)
            .sum();
        offs.retain(|(s, t, text)| !(s == t && text.is_empty()));
        if !offs.is_empty() {
            crate::state::apply_batch(&buf.doc, offs, EditType::InsertChars);
        }
        if caret_shift != 0 {
            let pos = (caret as isize + caret_shift).max(0) as usize;
            editor.cursor.set(Cursor::new(
                CursorMode::Insert(Selection::caret(pos)),
                None,
                None,
            ));
            // The accepted completion moved down with the import.
            let accepted = self.completion.accepted_at;
            if accepted.get_untracked().is_some_and(|(b, _)| b == buf.id) {
                accepted.set(Some((buf.id, pos)));
            }
        }
    }

    /// Resolve the Laravel helper token under the cursor, if any.
    pub(crate) fn laravel_token(&self) -> Option<(laravel::Helper, String, Arc<LaravelData>)> {
        let data = self.project.laravel.get()?;
        let buf = self.active_buffer()?;
        let editor = buf.editor.get_untracked()?;
        let offset = editor.cursor.get_untracked().offset();
        let text = buf.doc.text().to_string();
        let upto = offset.min(text.len());
        let line_start = text[..upto].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let before = &text[line_start..upto];
        let line_end = text[upto..]
            .find('\n')
            .map(|i| upto + i)
            .unwrap_or(text.len());
        let after = &text[upto..line_end];
        let (helper, token) = laravel::token_at(before, after)?;
        Some((helper, token, data))
    }

    /// Caret on an ability string in `can()`/`authorize()`/`@can`/`Gate::allows()`
    /// jumps to the policy method or `Gate::define()` that declares it.
    fn goto_policy(&self) -> bool {
        let Some(buf) = self.active_buffer() else {
            return false;
        };
        if !matches!(buf.file.language, Language::Php | Language::Blade) {
            return false;
        }
        let Some(editor) = buf.editor.get_untracked() else {
            return false;
        };
        let text = buf.doc.text().to_string();
        let offset = editor.cursor.get_untracked().offset();
        let Some(name) = crate::inertia::call_string_at(&text, offset, crate::policies::CALLS)
        else {
            return false;
        };
        let root = self.root.get_untracked();
        // `can('update', $post)`: the policy for the model in the second
        // argument, when there is one — `update` exists on most policies.
        let policy = crate::policies::model_argument(&text, offset).map(|m| format!("{m}Policy"));
        let all: Vec<_> = crate::policies::abilities(&root)
            .into_iter()
            .filter(|(n, _, _)| *n == name)
            .collect();
        let pick = all
            .iter()
            .find(|(_, file, _)| {
                policy
                    .as_deref()
                    .is_some_and(|p| file.file_stem().is_some_and(|s| s == p))
            })
            .or_else(|| all.first());
        if let Some((_, file, line)) = pick {
            self.jump_to(&path_to_uri(file), *line, 0);
            true
        } else {
            false
        }
    }

    /// Ziggy `route('name')` under the cursor in a JS-family file, plus the
    /// Laravel data — the same route table the PHP side uses.
    fn active_ziggy_route(&self) -> Option<(String, Arc<LaravelData>)> {
        let buf = self.active_buffer()?;
        if !matches!(
            buf.file.language,
            Language::TypeScript
                | Language::Tsx
                | Language::JavaScript
                | Language::Vue
                | Language::Svelte
        ) {
            return None;
        }
        let editor = buf.editor.get_untracked()?;
        let text = buf.doc.text().to_string();
        let offset = editor.cursor.get_untracked().offset();
        let name = crate::inertia::route_at(&text, offset)?;
        let data = self.project.laravel.get()?;
        Some((name, data))
    }

    pub fn request_hover(&self) {
        let Some(buf) = self.active_buffer() else {
            return;
        };
        let Some(editor) = buf.editor.get_untracked() else {
            return;
        };
        let cursor = editor.cursor.get_untracked();
        let offset = cursor.offset();
        let (line, col) = editor.offset_to_line_col(offset);

        let (_, below) = editor.points_of_offset(offset, cursor.affinity);
        let vp = editor.viewport.get_untracked();
        let win = buf.win_origin.get_untracked();
        let anchor = Point::new(win.x + below.x - vp.x0, win.y + below.y - vp.y0);

        let hover = self.hover;
        hover.anchor.set(anchor);

        // Laravel hover takes precedence inside helper strings.
        if let Some((helper, token, data)) = self.laravel_token() {
            if let Some(text) = laravel::hover_text(&data, helper, &token) {
                hover.text.set(text);
                hover.open.set(true);
                return;
            }
        }
        // Ziggy `route('…')` hover on the JS side.
        if let Some((name, data)) = self.active_ziggy_route() {
            if let Some(text) = laravel::hover_text(&data, laravel::Helper::Route, &name) {
                hover.text.set(text);
                hover.open.set(true);
                return;
            }
        }

        let clients = self.lsp_all_for_active();
        let Some(uri) = buf.uri.clone() else {
            return;
        };
        if clients.is_empty() {
            return;
        }
        let send = create_ext_action(self.cx, move |text: Option<String>| match text {
            Some(text) if !text.trim().is_empty() => {
                hover.text.set(text);
                hover.open.set(true);
            }
            _ => hover.open.set(false),
        });
        std::thread::spawn(move || {
            // Every server is asked at once; the first in server order with
            // something to say wins (laravel-lsp comes last, so a framework
            // hover only shows where general PHP has nothing).
            let text = fan_out(&clients, |c| {
                c.hover(&uri, line as u32, col as u32)
                    .ok()
                    .flatten()
                    .filter(|t| !t.trim().is_empty())
            })
            .into_iter()
            .flatten()
            .next();
            send(text);
        });
    }

    pub fn close_hover(&self) {
        if self.hover.open.get_untracked() {
            self.hover.open.set(false);
        }
    }

    pub fn request_signature_help(&self, buffer_id: u64) {
        let Some(buf) = self.buffer_by_id(buffer_id) else {
            return;
        };
        let (Some(client), Some(uri), Some(editor)) = (
            self.lsp_for_active(),
            buf.uri.clone(),
            buf.editor.get_untracked(),
        ) else {
            return;
        };
        let cursor = editor.cursor.get_untracked();
        let offset = cursor.offset();
        let (line, col) = editor.offset_to_line_col(offset);

        // Anchor just above the caret line.
        let (above, _) = editor.points_of_offset(offset, cursor.affinity);
        let vp = editor.viewport.get_untracked();
        let win = buf.win_origin.get_untracked();
        let anchor = Point::new(win.x + above.x - vp.x0, win.y + above.y - vp.y0 - 26.0);

        let sig = self.signature;
        sig.anchor.set(anchor);
        let send = create_ext_action(self.cx, move |info: Option<SignatureInfo>| match info {
            Some(i) => {
                sig.label.set(i.label);
                sig.active
                    .set(i.active.map(|(a, b)| (a as usize, b as usize)));
                sig.open.set(true);
            }
            None => sig.open.set(false),
        });
        std::thread::spawn(move || {
            let info = client
                .signature_help(&uri, line as u32, col as u32)
                .ok()
                .flatten();
            send(info);
        });
    }

    pub fn close_signature(&self) {
        if self.signature.open.get_untracked() {
            self.signature.open.set(false);
        }
    }

    /// Jump to the definition of the symbol under the cursor (LSP).
    pub fn goto_definition(&self) {
        // Livewire: caret on a `wire:model` property jumps to its declaration.
        if self.livewire_goto() {
            return;
        }
        // Livewire: `<livewire:name>` / `@livewire('name')` opens the component.
        if self.goto_livewire_component() {
            return;
        }
        // Inertia: caret on `Inertia::render('Page')` jumps to the component.
        if self.goto_inertia_page() {
            return;
        }
        // Ziggy: caret on `route('name')` in JS jumps to the controller.
        if let Some((name, data)) = self.active_ziggy_route() {
            if let Some((p, l, c)) = laravel::navigate(&data, laravel::Helper::Route, &name) {
                self.jump_to(&path_to_uri(&p), l, c);
                return;
            }
        }
        // Gates/policies: caret on an ability jumps to the policy method.
        if self.goto_policy() {
            return;
        }
        // Events: caret on a dispatched event class jumps to a listener.
        if self.goto_event() {
            return;
        }
        // Laravel navigation first: route -> controller, view -> blade, etc.
        if let Some((helper, token, data)) = self.laravel_token() {
            if let Some((path, line, col)) = laravel::navigate(&data, helper, &token) {
                let uri = path_to_uri(&path);
                self.jump_to(&uri, line, col);
                return;
            }
        }
        let Some(buf) = self.active_buffer() else {
            return;
        };
        let clients = self.lsp_all_for_active();
        let (Some(uri), Some(editor)) = (buf.uri.clone(), buf.editor.get_untracked()) else {
            return;
        };
        if clients.is_empty() {
            return;
        }
        let (line, col) = editor.offset_to_line_col(editor.cursor.get_untracked().offset());
        let app = *self;
        let send = create_ext_action(self.cx, move |loc: Option<(String, u32, u32)>| match loc {
            Some((u, l, c)) => app.jump_to(&u, l as usize, c as usize),
            None => eprintln!("e: no definition found"),
        });
        std::thread::spawn(move || {
            // First server that resolves it wins.
            let loc = clients
                .iter()
                .find_map(|c| c.definition(&uri, line as u32, col as u32).ok().flatten());
            send(loc);
        });
    }
}

/// Remember which server offered an item, inside its `data` — a field that is
/// opaque to us and travels with the item through merging and dedup. Undone by
/// [`untag_source`] before the item goes back to the server.
/// What the servers offered, narrowed to what the word typed so far matches
/// (fuzzily, on each item's `filterText`) and best first. Servers such as
/// rust-analyzer send every member once and leave narrowing to the editor; the
/// popup otherwise kept the whole list as you typed. Ties keep the servers'
/// own ranking (`sortText`).
pub(crate) fn rank_server_items(
    word: &str,
    items: impl IntoIterator<Item = CompletionItem>,
) -> Vec<CompletionItem> {
    let mut scored: Vec<(i32, CompletionItem)> = items
        .into_iter()
        .filter_map(|item| {
            let text = item.filter_text.as_deref().unwrap_or(&item.label);
            let score = crate::fuzzy::match_score(word, text)?.score;
            Some((score, item))
        })
        .collect();
    scored.sort_by(|(sa, a), (sb, b)| {
        let rank = |i: &CompletionItem| i.sort_text.clone().unwrap_or_else(|| i.label.clone());
        sb.cmp(sa).then_with(|| rank(a).cmp(&rank(b)))
    });
    scored.into_iter().map(|(_, item)| item).collect()
}

fn tag_source(mut item: CompletionItem, server: &str) -> CompletionItem {
    item.data = Some(json!({ "e_source": server, "data": item.data }));
    item
}

/// The server an item came from (see [`tag_source`]), and the item with its
/// original `data` restored.
fn untag_source(mut item: CompletionItem) -> (Option<String>, CompletionItem) {
    let source = item
        .data
        .as_ref()
        .and_then(|d| d.get("e_source"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    if source.is_some() {
        let inner = item
            .data
            .take()
            .and_then(|mut d| d.get_mut("data").map(Value::take));
        item.data = inner.filter(|v| !v.is_null());
    }
    (source, item)
}

#[cfg(test)]
mod source_tag_tests {
    use super::*;

    #[test]
    fn tag_roundtrips_and_restores_the_servers_data() {
        let mut item = CompletionItem::new_simple("User".into(), "class".into());
        item.data = Some(json!({ "id": 42 }));
        let tagged = tag_source(item.clone(), "intelephense");
        let (source, back) = untag_source(tagged);
        assert_eq!(source.as_deref(), Some("intelephense"));
        assert_eq!(back.data, Some(json!({ "id": 42 })));
        assert_eq!(back.label, "User");
    }

    #[test]
    fn server_items_narrow_to_the_word_and_keep_the_servers_ranking() {
        let item = |label: &str, sort: &str| CompletionItem {
            label: label.into(),
            sort_text: Some(sort.into()),
            ..Default::default()
        };
        let items = vec![
            item("split_off", "1"),
            item("len", "3"),
            item("is_empty", "2"),
            item("truncate", "0"),
        ];
        let labels = |v: Vec<CompletionItem>| v.into_iter().map(|i| i.label).collect::<Vec<_>>();
        // Nothing typed after the `.`: everything, in the server's order.
        assert_eq!(
            labels(rank_server_items("", items.clone())),
            ["truncate", "split_off", "is_empty", "len"]
        );
        // `le`: what doesn't contain it goes; `len` matches at the start.
        assert_eq!(labels(rank_server_items("le", items.clone())), ["len"]);
        // `filterText` is what's matched, when the server gives one.
        let mut var = item("foo", "0");
        var.filter_text = Some("$foo".into());
        assert_eq!(labels(rank_server_items("$f", vec![var])), ["foo"]);
    }

    #[test]
    fn items_without_data_stay_without_data() {
        let item = CompletionItem::new_simple("foo".into(), "".into());
        let (source, back) = untag_source(tag_source(item, "laravel-lsp"));
        assert_eq!(source.as_deref(), Some("laravel-lsp"));
        assert_eq!(back.data, None);
    }

    #[test]
    fn untagged_items_are_left_alone() {
        let mut item = CompletionItem::new_simple("snippet".into(), "snippet".into());
        item.data = Some(json!({ "theirs": true }));
        let (source, back) = untag_source(item.clone());
        assert_eq!(source, None);
        assert_eq!(back.data, item.data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The server answered after more was typed above the import.
    #[test]
    fn a_late_import_goes_where_its_line_is_now() {
        let before = Rope::from("useSt\n\nimport { a }\n");
        let p = lsp_types::Position {
            line: 2,
            character: 10,
        };
        let o = moved_offset(&before, p, 0, 3);
        let (then, now) = (
            "useState\n\nimport { a }\n",
            "useState(0)\n\nimport { a }\n",
        );
        let want = now.find(" }").unwrap();
        assert_ne!(o, want, "the text has moved on");
        assert_eq!(carried(then, now, (o, o)), Some((want, want)));
        // Typed below it, or not at all: still there.
        assert_eq!(carried(then, &format!("{then}x"), (o, o)), Some((o, o)));
        assert_eq!(carried(then, then, (o, o)), Some((o, o)));
        // Written over: nowhere.
        assert_eq!(carried(then, "useState\n\nconst b\n", (o, o + 2)), None);
        // Letters repeated are not counted twice.
        assert_eq!(carried("aa|", "aaa|", (2, 2)), Some((2, 2)));
    }

    /// Counted in the new text and then moved, an import below the caret was
    /// written three characters too far along.
    #[test]
    fn an_edit_below_a_completion_moves_once() {
        let before = Rope::from("useSt\n\nimport { a }\n");
        let at =
            |line, character| moved_offset(&before, lsp_types::Position { line, character }, 0, 3);
        let after = "useState\n\nimport { a }\n";
        assert_eq!(at(2, 10), after.find(" }").unwrap());
        assert_eq!(at(9, 0), after.len());
        let above = Rope::from("import { a }\n\nuseSt\n");
        let p = lsp_types::Position {
            line: 0,
            character: 10,
        };
        assert_eq!(moved_offset(&above, p, 14, 3), 10);
    }
}
