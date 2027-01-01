//! `e-app` — the GUI layer of the `e` editor, built on Floem.
//!
//! Milepæl 0: open a single file passed on the command line (or a scratch
//! buffer), edit it, and save with Cmd/Ctrl+S. A status bar shows the file
//! name, language and dirty state. Everything else grows from here.

/// `eprintln!`, except that it can't take the editor down. The one in std
/// panics when stderr can't be written (the terminal or pipe behind it is
/// gone, the disk under the log is full), and a panic inside a window callback
/// aborts the process. Defined ahead of the modules, so it is the one they all
/// get.
macro_rules! eprintln {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($arg)*);
    }};
}

mod about;
mod agent_acp;
mod agent_diff;
mod agent_drive;
mod agent_links;
mod agent_native;
mod agent_sync;
mod agent_turn;
mod agent_ui;
mod agent_verify;
mod agent_view;
mod agent_worktree;
mod app;
use e_laravel::artisan;
mod artisan_palette;
mod breadcrumbs;
mod builtin_completion;
mod cascade;
mod caught;
mod cmd_palette;
mod code_action;
mod failed_jobs;
use e_laravel::codegen;
mod commands;
mod completion;
mod completion_state;
mod config;
mod contract_heal;
mod json_layout;
mod sql_complete;
use e_laravel::contract;
mod contract_view;
mod db_console;
mod db_export;
mod db_import;
mod db_state;
mod db_view;
mod debug;
mod debug_view;
mod dialogs;
mod diff_view;
mod editing;
mod editor_area;
mod editor_wait;
use e_laravel::eloquent;
mod eloquent_helper;
mod emmet;
use e_laravel::events;
mod events_view;
mod evidence;
mod file_ops;
mod file_tree;
mod find;
mod fonts;
mod framework_completion;
mod fs_watch;
mod fuzzy;
mod ghost;
mod git_view;
mod grove;
mod grove_state;
mod grove_view;
mod hints_doc;
mod hunk_peek;
mod inline_eval;
use e_laravel::ide_json;
use e_laravel::inertia;
use e_laravel::intentions;
use e_laravel::keys;
mod keymap;
use e_laravel::laravel;
use e_laravel::laravel_lint;
mod laravel_keys;
mod laravel_state;
use e_laravel::livewire;
mod log;
mod lsp_registry;
#[cfg(target_os = "macos")]
mod macos_open;
mod map;
mod markdown_edit;
mod markdown_scroll;
mod markdown_view;
mod migrations;
mod model_wizard;
use e_laravel::move_class;
mod navigation;
mod outline;
mod palette;
use e_laravel::phptools;
mod per_pane;
mod picker;
mod platform;
use e_laravel::policies;
mod problems;
mod project_rules;
use e_laravel::querycomplete;
mod recent;
mod related_view;
use e_laravel::relatedfiles;
use e_laravel::relations;
pub mod cli;
mod relations_view;
mod rename;
mod rename_preview;
mod request;
mod review;
mod review_pulls;
mod review_view;
mod row_key;
mod run_consent;
mod runtime;
mod runtime_lens;
mod runtime_test;
mod runtime_view;
mod schema_diff;
mod search;
mod secrets;
mod semantic;
mod semantic_view;
mod session;
mod settings_view;
pub mod shell_env;
mod snippets;
mod state;
mod status;
mod styling;
mod synthetic_keys;
mod tabs;
mod task_palette;
mod tasks;
mod tdd;
mod tdd_state;
mod terminal_state;
mod terminal_view;
mod test_on_save;
mod test_proc;
mod testrun;
mod theme;
mod tinker;
mod toast;
mod trust;
mod undo_view;
mod update_view;
mod updater;
use e_laravel::validation;
mod verify;
mod verify_view;
mod workspace_search;

pub use app::launch;
