<div align="center">

<img src="icons/e-512.png" alt="e" width="120" height="120">

**The editor for the rest of us**

A fast, native code editor written in Rust — with first-class PHP/Laravel support,
a built-in terminal, and an integrated AI agent panel.

</div>

---

## Overview

`e` is a lightweight, GPU-accelerated code editor built from scratch in Rust. It
pairs a responsive native UI with the tooling developers expect day to day —
tree-sitter syntax highlighting, Language Server Protocol support, fuzzy file
navigation, an integrated terminal, and a right-hand panel that runs CLI coding
agents (Elyra, Claude Code, Codex, …) right next to your code. The UI is
GPU-accelerated and reactive, with a focus on staying fast and out of your way.

The editor targets the modern web stack out of the box — **PHP, Laravel, Blade,
Vue, Svelte, Tailwind/CSS** — alongside general-purpose languages.

## Screenshots

<div align="center">

![A Blade view with Flux UI components and Tailwind classes](docs/images/editor.png)

*Editing a Laravel Blade view — Flux UI components, Tailwind classes, tabs, breadcrumbs.*

![The welcome screen with the file explorer and shortcut cheat sheet](docs/images/welcome.png)

*The welcome screen: file explorer with type icons, and the keyboard shortcut cheat sheet.*

</div>

## Features

- **Tree-sitter syntax highlighting** for 12+ languages, with file-type icons in the explorer
- **Language Server Protocol** — diagnostics, completion, hover, go-to-definition,
  find references, document & workspace symbols, formatting, rename, code actions,
  signature help and **inlay hints**. A language can run **several servers at
  once** — in a Laravel project PHP gets Intelephense *and* the official
  [`laravel/lsp`](https://github.com/laravel/lsp), with their answers merged
- **Step debugging** — breakpoints, call stack, variables and step controls via
  the Debug Adapter Protocol: PHP/Xdebug (with [Grove](https://elyracode.com/grove)), plus JavaScript/TypeScript and Rust/C/C++
- **Framework-aware completion** — Flux UI (`<flux:…>`), Livewire (`wire:`),
  Tailwind classes, Vue/Svelte directives, and Laravel helpers (`route()`,
  `view()`, `config()`, `env()`)
- **Built-in completion** — keywords and buffer words, with or without a language server
- **Inline AI completion** — optional grey "ghost text" from a local Ollama code model, `Tab` to accept (fully local, opt-in)
- **Multi-root workspaces**, **drag & drop** files to open, **select all occurrences** (`⌘⇧L`)
- **Search** (`⌘P`) — one dialog with tabs for files, symbols, actions and text; fuzzy matching that reads word boundaries, so `oc` finds `OrderController.php`. Also **command palette** (`⌘⇧P`) and **recent files** (`⌘E`)
- **Open another project** (`⌘O`), **new file** (`⌘N`), **go to line** (`⌃G`)
- **Find & Replace** (`⌘F` / `⌥⌘F`) with case, whole-word and regex; **workspace search & replace** (`⌘⇧F`) that honours your `.gitignore` and previews every file it would rewrite before touching disk
- **Source Control panel** (`⌘2`) — stage, commit, push/pull, branch switcher, commit history, stash, blame, merge-conflict resolution
- **Agent session review** (`⌘⌥V`) — when an agent changes 50 files, review the changeset locally instead of on GitHub: risk-ranked (migrations/config/auth first, lockfiles/tests last), **automated flags** (leftover `dd(`, hardcoded secrets, interpolated raw SQL, destructive migrations, deleted authorization checks), sign off file by file, ask the agent why, revert a single file — then a **ship gate** (reviewed? tests green? flags?) and **Commit & PR** that branches, commits in logical groups and opens the PR via `gh`
- **Database panel** (`⌘3`) — a full database IDE: browse & query MySQL, PostgreSQL, SQLite and ClickHouse; a real **SQL console** (highlighting, schema completion, multi-statement result tabs, query history, `:params`); **transactional editing** (stage → Submit/Revert) with production-aware safety rails; environment labels, pagination, value/JSON viewer; export CSV/JSON/SQL & CSV import; EXPLAIN + agent index migrations; views, DDL, schema relationships, snapshots, cross-table search. Passwords live in the OS keychain, never in a config file
- **Inline SQL in PHP** — SQL strings are syntax-highlighted; **run under cursor** (`⌘↵`), **EXPLAIN** (`⌥⌘↵`) flags full scans / missing indexes, and *Suggest Index* asks the agent for a migration
- **Laravel intelligence** — completion, hover and go-to-definition for `route()`, `view()`, `config()`, `env()`, `__()` and `<x-…>` components, sourced from your project
- **Laravel code generation** — `⌘⇧,` opens the Laravel menu; **New Eloquent Model** (`⌘⇧N`) turns a typed spec (fields, types, defaults, relations) into the model, migration, factory, seeder, form requests, controller, JSON resource and policy in one go; **New Pivot Table**; **Route Search** (`⌘⇧R`); **Find Unused Views**
- **Eloquent completion** — `$model->` suggests real table columns from the live database schema, merged with the language server
- **Eloquent relationship graph** (`⌘⌥R`) — models vs. live foreign keys, flagging relations with no backing FK
- **Inertia awareness** — `Inertia::render()` resolves to the page component (goto, completion, and in the map); Ziggy `route()` and shared props complete on the JS side
- **Props contract** (`⌘⌥C`) — reconciles controller props with the page component, infers TypeScript types from the render call + live schema, flags mismatches both ways, and generates TypeScript interfaces
- **Livewire refactoring** — class-based, Livewire 4 single/multi-file and Volt components: `wire:model` completion, `⌘⌥J` view↔class, and `F2` renames a property across the class *and* the view
- **Laravel keys** — Find Usages and Rename for route names, views and translation keys, across PHP, Blade and JS
- **Never loses work** — unsaved edits survive a quit or a crash (hot exit), saves are atomic, and auto-save never writes over a change made on disk
- **Query-builder completion** — column names in `where()`/`orderBy()`/`select()` and relations in `with()`/`whereHas()` from the live schema, with unknown columns flagged
- **Code intelligence** — validation-rule completion, gate/policy go-to, "generate model from table" and "generate validation rules from table" from the live schema, event dispatch graph (`⌘⌥G`), and related-files hopping (`⌘⌥E`)
- **Runtime insight** (`⌘⌥I`) — a Telescope-style panel capturing every dev request via Clockwork: queries with N+1 warnings, cache, mails, events
- **Architecture map** (`⌘⌥M`) — route → controller → view flow; **request-replay** hits your running app (Grove or custom URL) and shows the response plus the SQL it ran, with N+1 detection
- **Laravel log tail** (`⌘⌥L`) with clickable stack frames, **schema diff** (migrations vs live DB), and a **Tinker scratchpad** (`⌘⌥T`)
- **Semantic search** (`⌘⌥K`) — "describe what you're looking for", ranked locally (Ollama when available, lexical fallback otherwise — nothing leaves your machine)
- **Visual undo tree** (`⌘⌥U`) — branching history that keeps edits a linear undo would discard, with click-to-jump time travel persisted across sessions
- **Sticky scroll**, **drag-to-reorder & pinnable tabs**, **user-defined snippets**
- **Task runner** (`⌘⇧B`) — npm/Composer/Cargo/Go/artisan/Make tasks and tests
- **Graphical settings** (`⌘,`) and **customizable keybindings**
- **Integrated terminal** (`⌘T`) — PTY-backed with ANSI colour, multiple tabs, rename and split
- **AI agent panel** (`⌘L`) — run Elyra, Claude Code, Codex or any CLI agent in an embedded terminal beside your code, or turn on **Elyra Cascade**: Elyra as a chat panel with session history, a model picker across Anthropic, OpenAI, Gemini and Grok (API keys in Settings, kept in the Keychain), Code/Ask modes and streaming markdown. All agents share deep editor co-op: reviewable `propose_edit` diffs, a risk-ranked **session review** (`⌘⌥V`), an autonomous TDD loop (`⌘⇧T`), and an activity timeline (`⌘⌥A`)
- **Editing essentials** — comment toggle (`⌘/`), line move/duplicate/delete, indent, multi-cursor (`⌘⇧D`), column editing (`⌥⌘↑/↓`), auto-closing brackets
- **Refactoring** — **rename** (`F2`) through the language server, previewing every site before it writes; **Move Class** that follows PSR-4 and rewrites every `use` and fully-qualified reference; **code actions** (`⌘.`) for LSP quick fixes and extract variable/method; **compare** the active file with any other file; **EditorConfig** support
- **Split editor** (`⌘\`), **resizable & swappable panels**, **zoom** (`⌘±`), **word wrap** (`⌥Z`)
- **Navigation history** (`⌃-` / `⌃⇧-`), **breadcrumbs**, **outline**, **inline diagnostics**, **bracket matching**
- **Markdown** — live preview beside the editor (`⌘⇧M`) that scrolls line by line with it, with tables, task lists you can tick, callouts, images and clickable links; lists continue on Enter, `⌘B`/`⌘I`/`⌘K` for bold, italic and links — **seven themes** — Dark, Light, Tokyo Night, Darcula, Material, Nord, Palenight — in Settings, `F8` for dark ↔ light
- **Auto-save**, **format & trim on save**, **unsaved-change & external-edit handling**
- **Session persistence**, **workspace problems panel**
- **Built-in auto-updater** — detects new GitHub releases, shows the changelog, and installs in place

## Supported languages

Rust · Python · JavaScript · TypeScript · Go · C / C++ · JSON · PHP · HTML · CSS · Blade · Vue · Svelte

Language servers are launched automatically when available on your `PATH`:

| Language        | Server                |
| --------------- | --------------------- |
| PHP             | Intelephense **+ laravel/lsp** (Laravel projects) |
| Blade           | laravel/lsp (Laravel projects) |
| Rust            | rust-analyzer         |
| C / C++         | clangd                |
| TypeScript / JS | typescript-language-server |
| Go              | gopls                 |
| Python          | pyright               |

## AI agents

The right-hand **Agent panel** (`⌘L`) runs a coding agent beside your open
project. **Elyra**, Claude Code, Codex and any other CLI agent run in an embedded
terminal, or — with **Settings → Agents → Elyra Cascade** on — as a chat panel
with session history, a model picker and Code/Ask modes ([details](docs/agents.md#elyra-cascade)). Switch agents from the panel header, and
configure them in your global settings (`⌘,`):

```jsonc
{
  "agents": {
    "default": "elyra",
    "list": [
      { "id": "elyra",  "name": "Elyra",      "command": "elyra",  "cwd": "" },
      { "id": "claude", "name": "Claude Code", "command": "claude", "cwd": "" },
      { "id": "codex",  "name": "Codex",       "command": "codex",  "cwd": "" }
    ]
  }
}
```

- `command` is run through your login shell (`$SHELL -lc "<command>"`), so your
  full environment (PATH, nvm, …) is available.
- `cwd` defaults to the current workspace root when left empty.
- The default agent is **Elyra**; your selection is saved automatically.

The agent also gets a local Unix socket (`$E_EDITOR_SOCK`) for genuine editor
co-op: it can read your context and diagnostics, reuse the running language
server, query the database through the editor's connection (consent-gated), and
**propose edits you review hunk-by-hunk** before anything is written. See
[AI Agents](docs/agents.md).

## Keyboard shortcuts

> On macOS the modifier is `⌘`; on Linux/Windows use `Ctrl`.

A selection — see [the full list](docs/keyboard-shortcuts.md).

| Shortcut   | Action                       | Shortcut | Action |
| ---------- | ---------------------------- | -------- | ------ |
| `⌘P`       | Search (files/symbols/…)     | `⌘N`     | New file |
| `⌘E`       | Recent files                 | `⌘O`     | Open folder / project |
| `⌘⇧P`      | Command palette              | `⌘,`     | Open settings |
| `⌘F` / `⌥⌘F` | Find / Replace in file     | `⌘⇧F`    | Search in files |
| `⌘⇧O`      | Go to symbol                 | `⌃G`     | Go to line |
| `⌘S`       | Save (Save As for new files) | `⌘W`     | Close tab / terminal / agent |
| `⌘/`       | Toggle comment               | `⌘D`     | Duplicate line |
| `⌘⇧D`      | Add cursor at next match     | `⌘\`     | Split editor |
| `⌘1`       | Toggle sidebar               | `⌘2`     | Source Control |
| `⌘3`       | Toggle database              | `⌘⇧B`    | Task runner |
| `⌘T`       | Toggle terminal              | `⌘L`     | Toggle agent panel |
| `⌘⌥K`      | Semantic search              | `⌘⌥U`    | Undo tree |
| `⌘⌥M`      | Laravel architecture map     | `⌘⌥L`    | Laravel log tail |
| `⌘⌥R`      | Eloquent relationship graph  | `⌘⇧L`    | Select all occurrences |
| `⌘⌥C`      | Inertia props contract       | `⌘⌥J`    | Livewire view ↔ class |
| `⌘⌥G`      | Event dispatch graph         | `⌘⌥E`    | Related files |
| `⌘⌥I`      | Runtime insight (Clockwork)  | `⌘⌥A`    | Agent timeline |
| `⌘⌥T`      | Tinker scratchpad            | `⌘⇧T`    | Autonomous TDD |
| `⌘⇧,`      | Laravel menu                 | `⌘⇧N`    | New Eloquent Model |
| `⌘⇧R`      | Route search                 | `⌘⇧A`    | Artisan command |
| `⌘=` / `⌘-`| Zoom in / out                | `⌥Z`     | Toggle word wrap |
| `⌃-` / `⌃⇧-` | Go back / forward          | `⌘⇧M`    | Markdown preview |
| `F12`      | Go to definition             | `⇧F12`   | Find references |
| `F2`       | Rename                       | `F8`     | Dark ↔ light theme |

## Documentation

Online documentation: **<https://elyracode.com/docs/e>**

Full user documentation also lives in [`docs/`](docs/README.md):

- [Installation](docs/installation.md) · [Getting started](docs/getting-started.md) · [Keyboard shortcuts](docs/keyboard-shortcuts.md)
- [Editing](docs/editing.md) · [Find & Replace](docs/find-and-replace.md) · [Navigation](docs/navigation.md)
- [Languages & LSP](docs/languages-and-lsp.md) · [Debugging](docs/debugging.md) · [Laravel](docs/laravel.md) · [Inertia / VILT](docs/inertia.md)
- [Source Control](docs/source-control.md) · [Database](docs/database.md) · [Terminal](docs/terminal.md)
- [AI Agents](docs/agents.md) · [Agent Workspace Sync](docs/agent-sync.md)
- [Configuration](docs/configuration.md) · [Updating](docs/updating.md) · [Troubleshooting](docs/troubleshooting.md)

## Getting started

### Requirements

- [Rust](https://rustup.rs) 1.87 or newer
- A language server on your `PATH` for any language you want LSP features for
  (e.g. `intelephense`, `rust-analyzer`, `clangd`)
- **Linux:** the system libraries listed under
  [Linux build dependencies](docs/installation.md#linux-build-dependencies)
  (Wayland/X11 + Vulkan, and D-Bus for the keyring), and a Vulkan driver at runtime

Pre-built releases are published for **macOS** (Apple Silicon + Intel) and
**Linux** (x86_64 + arm64) on the
[Releases page](https://github.com/kwhorne/e/releases).

### Build & run

```sh
# Clone and build
git clone <repo-url> e
cd e
cargo build --release

# Run on a directory or file
cargo run --release -- path/to/project
```

On macOS, use the helper script to build, wrap the binary in a `.app` bundle and
bring the window to the front:

```sh
./scripts/run.sh path/to/project
```

To produce a distributable macOS app bundle or a DMG installer:

```sh
./scripts/bundle-macos.sh              # e.app bundle
./scripts/bundle-dmg.sh --universal    # e-<version>-universal.dmg
```

The DMG contains `e.app` and an `Applications` symlink — open it and drag the
app into Applications. See [docs/installation.md](docs/installation.md) for
code-signing and notarization.

## Updating

`e` checks GitHub for a newer release on startup. When one is available, a
notice appears in the bottom-right corner with the changelog and an **Update
now** button — clicking it downloads the latest build for your platform and
replaces the running binary in place; restart `e` to finish.

You can also trigger a check manually from the command palette (`⌘⇧P` →
**Check for Updates**).

## Configuration

Global settings live in `~/.config/e/config.json` (open it with `⌘,`):

```jsonc
{
  "dark": true,
  "font_size": 14,
  "tab_width": 4,
  "format_on_save": true,
  "trim_on_save": true,
  "autosave": true,
  "indent_guides": true,
  "agents": { /* see "AI agents" above */ }
}
```

## Architecture

`e` is a Cargo workspace of focused crates:

| Crate       | Responsibility                                                       |
| ----------- | -------------------------------------------------------------------- |
| `e-core`    | GUI-agnostic core: file I/O, language detection, incremental tree-sitter highlighting, undo tree, git diff, markdown |
| `e-laravel` | Laravel project intelligence with no UI: routes, views, Eloquent, Livewire, Inertia, lints, key usages, code generation |
| `e-lsp`     | Multi-server Language Server Protocol client                         |
| `e-dap`     | Debug Adapter Protocol client (step debugging over stdio & TCP)      |
| `e-db`      | Database access for the Database panel (MySQL/MariaDB, PostgreSQL, SQLite, SSH tunnels) |
| `e-term`    | PTY-backed terminal with a minimal VT100 screen model                |
| `e-agent`   | Native client for AI coding agents                                   |
| `e-verify`  | Measurement core of the "verify the fix" loop                        |
| `e-review`  | Session changeset review                                             |
| `e-app`     | The UI — editor, panels, palettes, theming, state                    |
| `e`         | The binary entry point                                               |

Run the test suite with:

```sh
cargo test --workspace
```

## Acknowledgements

Thanks to the maintainers of tree-sitter, the language servers, and the wider
Rust ecosystem that make `e` possible.

## License

Licensed under the [MIT License](LICENSE).

---

<div align="center">

**e** — The editor for the rest of us

Made with ♥ by [Knut W. Horne](https://kwhorne.com)

</div>
