//! Central command dispatch. Every editor action is a named command, invoked
//! both from keybindings ([`crate::keymap`]) and the command palette. This is
//! the single place that maps a command id to its effect.

use floem::reactive::{SignalGet, SignalUpdate, SignalWith};

use crate::state::AppState;

/// Run the command with id `id`. Returns `true` if it was a known command.
pub fn dispatch(state: AppState, id: &str) -> bool {
    match id {
        // Navigation & palettes.
        "goto-file" => state.ui.palette_open.update(|o| *o = !*o),
        "command-palette" => state.cmd.open.set(true),
        "recent" => state.open_recent(),
        "open-folder" => state.open_project_dialog(),
        "open-file" => state.open_file_dialog(),
        "add-folder" => state.add_workspace_folder(),
        "laravel-refresh" => state.load_laravel(),
        "symbols" => state.open_symbol_search(),
        "search" => state.open_global_search(),
        "find" => state.open_find(),
        "replace" => state.open_replace(),
        "goto-line" => state.open_goto_line(),
        "nav-back" => state.nav_back(),
        "nav-forward" => state.nav_forward(),

        // Editing.
        "new-file" => state.new_untitled(),
        "save" => state.save_active(),
        "save-as" => state.save_active_as(),
        "format" => state.format_active(),
        "rename" => state.open_rename(),
        "comment" => state.toggle_comment(),
        "move-line-up" => state.move_line_up(),
        "move-line-down" => state.move_line_down(),
        "duplicate-line" => state.duplicate_line(),
        "delete-line" => state.delete_line(),
        "indent" => state.indent_lines(),
        "outdent" => state.outdent_lines(),
        "select-next-occurrence" => state.select_next_occurrence(),
        "select-all-occurrences" => state.select_all_occurrences(),
        "add-cursor-above" => state.add_cursor_above(),
        "add-cursor-below" => state.add_cursor_below(),
        "compare-file" => state.compare_with_file(),
        "code-actions" => state.request_code_actions(),
        "completion" => {
            if let Some(id) = state.focused_active_id() {
                state.request_completion(id);
            }
        }

        // Language features.
        "hover" => state.request_hover(),
        "definition" => state.goto_definition(),
        "references" => state.request_references(),

        // Tasks & tests.
        "run-task" => state.open_task_palette(),
        "artisan" => state.open_artisan_palette(),
        "laravel-menu" => state.cmd.open_with("Laravel: "),
        "new-model" => state.open_model_wizard(false),
        "new-pivot" => state.open_model_wizard(true),
        "new-class" => state.open_artisan_palette_with("make:"),
        "route-search" => state.open_route_search(),
        "unused-views" => state.find_unused_views(),
        "trust-project" => state.trust_project(),
        "restrict-project" => state.restrict_project(),
        "project-rules" => state.open_project_rules(),
        "check-project-rules" => state.check_project_rules(),
        "install-intelephense" => state.install_lsp_by_id("intelephense"),
        "install-laravel-lsp" => state.install_lsp_by_id("laravel-lsp"),
        "eloquent-helper" => state.generate_eloquent_helper(),
        "run-test" => state.run_test(),
        "stop-tests" => state.tdd_stop(),
        "tdd-run" => {
            state.tests.open.set(true);
            state.run_tests();
        }

        // Git.
        "source-control" => state.toggle_git_panel(),
        "diff" => state.toggle_diff(),

        // Panels & view.
        "toggle-sidebar" => state.ui.sidebar_open.update(|o| *o = !*o),
        "split" => state.toggle_split(),
        "focus-other-pane" => state.focus_other_pane(),
        "terminal" | "toggle-terminal" => state.toggle_terminal(),
        "new-terminal" => state.new_terminal(),
        "split-terminal" => state.split_terminal(),
        "agent" | "toggle-agent" => state.toggle_agent(),
        "toggle-cascade" => state.toggle_cascade(),
        "cascade-new-session" => state.native_agent_new_session(),
        "toggle-database" => state.toggle_db_panel(),
        "run-sql" => state.run_at_caret(),
        "evaluate" => state.evaluate_at_caret(),
        "explain-sql" => state.explain_at_caret(),
        "explain-eloquent" => state.evaluate_explained(),
        "suggest-index" => state.suggest_index_under_cursor(),
        "tinker" => state.toggle_tinker(),
        "tinker-selection" => state.run_tinker_selection(),
        "laravel-map" => state.toggle_laravel_map(),
        "agent-log" => state.toggle_agent_log(),
        "agent-send-selection" => state.send_selection_to_agent(),
        "move-class" => state.open_move_class(),
        "session-review" => state.toggle_review(),
        "review-pull-request" => state.review_pick_pull(),
        "review-measure-evidence" => state.review_measure_evidence(),
        "run-tests" => state.toggle_tdd(),
        "run-test-at-cursor" => state.run_test_at_cursor(),
        "laravel-log" => state.toggle_laravel_log(),
        "runtime" => state.toggle_runtime(),
        "migrations" => state.toggle_migrations(),
        "grove-mail" => state.toggle_grove_panel(crate::grove_state::GroveTab::Mail),
        "grove-hooks" => state.toggle_grove_panel(crate::grove_state::GroveTab::Hooks),
        "schema-diff" => state.compute_schema_diff(),
        "relations" => state.toggle_relations(),
        "event-graph" => state.toggle_event_graph(),
        "props-contract" => state.compute_contract(),
        "related-files" => state.show_related_files(),
        "generate-rules" => state.generate_validation_rules(),
        "generate-model" => state.generate_model_from_table(),
        "livewire-companion" => state.livewire_companion(),
        "debug" => state.debug_start(),
        "debug-panel" => state.toggle_debug_panel(),
        "debug-toggle-breakpoint" => state.debug_toggle_breakpoint(),
        "git-peek-change" => {
            state.peek_hunk_at_caret();
        }
        "git-stage-change" => {
            if state.peek_hunk_at_caret() {
                state.stage_hunk();
            }
        }
        "git-unstage-change" => {
            if state.peek_hunk_at_caret() {
                state.unstage_hunk();
            }
        }
        "git-revert-change" => {
            if state.peek_hunk_at_caret() {
                state.revert_hunk();
            }
        }
        "debug-step-over" => state.debug_step_over(),
        "debug-step-into" => state.debug_step_into(),
        "debug-step-out" => state.debug_step_out(),
        "debug-stop" => state.debug_stop(),
        "undo-tree" => state.toggle_undo_tree(),
        "semantic-search" => state.toggle_semantic_search(),
        "emmet-expand" => {
            state.try_emmet_expand();
        }
        "restart-agent" => state.restart_agent(),
        "markdown" => state.toggle_md_preview(),
        "md-bold" => state.markdown_bold(),
        "md-italic" => state.markdown_italic(),
        "md-code" => state.markdown_code(),
        "md-link" => state.markdown_link(),
        "md-task" => state.markdown_toggle_task(),
        "md-format-table" => state.markdown_format_table(),
        "theme" => state.toggle_theme(),
        "zoom-in" => state.zoom(1),
        "zoom-out" => state.zoom(-1),
        "zoom-reset" => state.zoom_reset(),
        "word-wrap" => state.toggle_word_wrap(),

        // App.
        "settings" => state.ui.settings_open.set(true),
        "settings-json" => state.open_settings(),
        "about" => state.ui.about_open.set(true),
        "check-updates" => state.check_for_updates(true),
        "install-cli" => state.install_cli(),

        // Closing.
        "close" => close_focused(state),
        "close-tab" => {
            if let Some(id) = state.focused_active_id() {
                state.close(id);
            }
        }
        "close-overlays" => close_overlays(state),

        _ => return false,
    }
    true
}

/// Context-aware close (⌘W): agent panel, then terminal, then the active tab.
fn close_focused(state: AppState) {
    // The database results overlay (and its edit popup) take priority.
    if state.db.edit.get().is_some() {
        state.db_cancel_edit();
    } else if state.db.result_open.get() {
        state.close_db_result();
    } else if state.agent.focused.get() {
        state.close_agent();
    } else if state.term.focused.get() {
        if let Some(id) = state.focused_term_id() {
            state.close_terminal(id);
        }
    } else if let Some(id) = state.focused_active_id() {
        state.close(id);
    }
}

/// Dismiss every open overlay (Escape).
fn close_overlays(state: AppState) {
    if state.ui.confirm.with_untracked(Option::is_some) {
        state.confirm_cancel();
        return;
    }
    if state.agent.edit.get().is_some() {
        state.agent_edit_cancel();
        return;
    }
    if state.agent.log_open.get() {
        state.agent.log_open.set(false);
        return;
    }
    if state.tests.open.get() {
        state.tests.open.set(false);
        return;
    }
    if state.req.open.get() {
        state.close_request();
        return;
    }
    if state.log.open.get() {
        state.log.open.set(false);
        return;
    }
    if state.runtime.open.get() {
        state.runtime.open.set(false);
        return;
    }
    if state.grove.panel_open.get() {
        state.grove.panel_open.set(false);
        return;
    }
    if state.migrations.open.get() {
        state.migrations.open.set(false);
        return;
    }
    if state.artisan.open.get() {
        state.artisan_back();
        return;
    }
    if state.views.schema_diff_open.get() {
        state.views.schema_diff_open.set(false);
        return;
    }
    if state.views.rel_open.get() {
        state.views.rel_open.set(false);
        return;
    }
    if state.views.event_open.get() {
        state.views.event_open.set(false);
        return;
    }
    if state.views.contract_open.get() {
        state.views.contract_open.set(false);
        return;
    }
    if state.views.related_open.get() {
        state.views.related_open.set(false);
        return;
    }
    if state.editor.undo_open.get() {
        state.editor.undo_open.set(false);
        return;
    }
    if state.sem.open.get() {
        state.sem.open.set(false);
        return;
    }
    if state.debug.open.get() {
        state.debug.open.set(false);
        return;
    }
    if state.db.edit.get().is_some() {
        state.db_cancel_edit();
        return;
    }
    if state.tinker.open.get() {
        state.tinker.open.set(false);
        return;
    }
    if state.model_wizard.open.get() {
        state.model_wizard.open.set(false);
        return;
    }
    if state.views.map_open.get() {
        state.views.map_open.set(false);
        return;
    }
    state.close_db_result();
    state.close_completion();
    state.clear_ghost();
    state.close_hover();
    state.close_hunk_peek();
    state.close_signature();
    state.picker.open.set(false);
    state.ui.palette_open.set(false);
    state.cmd.open.set(false);
    // The Markdown preview is a pane, not an overlay: it stays until its
    // switch (or ⌘⇧M) turns it off.
    state.editor.diff_open.set(false);
    state.ui.about_open.set(false);
    state.close_find();
    state.close_rename();
    state.close_goto_line();
    state.cancel_close();
    state.close_recent();
    state.task.open.set(false);
    state.ui.settings_open.set(false);
}
