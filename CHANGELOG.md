# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.45.4] - 2027-01-02

### Fixed

- **`e` no longer ends the zsh it is started from.** Started from a terminal
  outside the app bundle (the archives, on macOS and Linux), `e` asked a login
  shell for its `PATH`, and that shell took the terminal: the one you were
  typing in stopped with "error on TTY read".
- A command an agent runs that asks for a password in the terminal fails and
  says why, where it could wait for good.
- Restoring a PostgreSQL snapshot leaves the tables and views that belong to an
  extension (PostGIS, `pg_stat_statements`) to the extension. PostgreSQL doesn't
  let them be dropped on their own, which stopped the restore.

## [0.45.3] - 2027-01-01

### Fixed

- **Writes hidden from the safety checks on MySQL and MariaDB.** `--` without a
  space after it isn't a comment there, and MariaDB reads what is in
  `/*M! … */` as part of the statement. `e` took both for comments, so a write
  there counted as a read and ran without asking, on production connections too.
- Renaming, going to a definition and completing while the language server is
  still starting use the right column on lines with letters like `ø`, in
  languages whose server counts in bytes (Rust, C).
- The import added with a completion lands right when you go on typing before
  the server has answered. If the text there has changed, it is left out and `e`
  says so.

## [0.45.2] - 2027-01-01

### Fixed

**Files that could be lost**

- Renaming or duplicating a file, or moving a class, never lands on a file that
  is already there, and open tabs follow the file. Changing only the case of a
  class's name no longer deletes it on macOS.
- Deleting a link moves the link to the Trash, not what it points at
  (Laravel's `public/storage`).
- **Revert** in the session review asks first. A file that wasn't there before
  goes to the Trash instead of being deleted.
- Discarding or staging `[id].vue` touches that file only. Git read the name as
  a pattern, and took `i.vue` and `d.vue` with it.
- No checkpoint is made in the middle of a merge, where reverting to it threw
  the merge away.
- Unsaved text of a file that has been deleted comes back in its own tab after
  a restart. It could end up in another untitled tab, or nowhere.
- Replacing in files changes each file once when one workspace folder lies
  inside another.
- Renaming a Livewire property keeps unsaved changes in the open view.

**Editing**

- Moving or duplicating the last line of a file without a final newline keeps
  the lines apart. With several carets, **Delete Line** and **⌘/** act on the
  lines with a caret, not on those between them.
- **Accept Current** leaves out the common ancestor of a diff3 conflict.
- A file with a UTF-8 mark and other bytes in it keeps those bytes when saved,
  and a mark no longer shows line 1 as changed.
- A rename, a quick fix or an agent's edit is refused when the text has changed
  since it was made, rather than landing in the wrong place.
- The import added with a completion lands right when it is below the caret.

**Database**

- **A console run is one connection**, so `BEGIN … ROLLBACK` does what it says on
  MySQL and SQLite: each statement used to be committed by itself. A transaction
  left open at the end is rolled back, and `e` says so.
- A run stops at the first statement that fails. `CREATE TRIGGER` and
  `CREATE PROCEDURE` with a `BEGIN … END` body run as one statement.
- Explaining several statements at once is refused: the second one was run, on
  read-only connections too.
- On PostgreSQL, **Submit** no longer commits a transaction left open in the
  console, and a statement still waiting when you press Cancel isn't run.
- `INSERT … RETURNING`, `VALUES` and `CALL` show the rows they return.
- CSV files in Windows-1252 and values like `5" pipe` import right. Binary values
  too long to show are no longer exported as `INSERT`s with a placeholder.
- Searching all data and the history finds `%`, `_` and `\` as written. Filters
  work on binary keys. Two connections through different SSH hosts are no longer
  taken for one.

**Agents and the terminal**

- A second proposed edit or query waits for the first. It used to take its place
  on the card while the first one's changes were still shown.
- A new session stops the old one, and the next prompt goes to the new one. An
  agent that isn't installed or stops says so, and switching agents ends the old
  one with everything it started.
- An agent waits for your answer however long it takes. After five minutes it was
  told that nothing happened, and could ask for the same command again.
- A large paste, or a program that doesn't read its input, no longer makes the
  window hang.
- A language server or debugger keeps going after a line that isn't UTF-8.

## [0.45.1] - 2027-01-01

### Fixed

- The agent socket's `key` and `click` answer once the window has handled them,
  also when it is slow about it, so what is asked next finds what they did.

## [0.45.0] - 2027-01-01

### Added

- **Colours for Makefiles.** Targets, variables and conditionals, with the
  commands under a target coloured as the shell script they are. `GNUmakefile`
  and `.mk` files are recognised too.

## [0.44.0] - 2027-01-01

### Added

- **Colours for TOML and shell scripts.** Tables, keys and values in TOML;
  commands, keywords, options and variables in `.sh`, `.bash` and `.zsh` files,
  inside strings too. Both also in Markdown's code blocks; a `console` block,
  which is mostly output, stays plain.

## [0.43.0] - 2027-01-01

### Removed

- **Intel Macs.** The app and the archives are for Apple Silicon only, which
  makes the download about half the size. The DMG is now
  `e-<version>-aarch64.dmg`.

### Added

- **Colours for YAML and `.env` files.** Docker Compose, GitHub workflows and the
  like, YAML blocks and front matter in Markdown, and `.env` with its
  `.env.example` and `.env.testing`: names, values, comments and `${OTHER}`
  inside a value. `⌘/` comments lines in both. AI completion stays away from
  `.env` files.

## [0.42.1] - 2027-01-01

### Deprecated

- **This is the last version for Intel Macs.** Later ones are for Apple Silicon.
  On an Intel Mac, e says so when a newer version is out instead of installing
  one that can't start.

### Fixed

- **A slip in `config.json` no longer costs you your settings.** With a comma
  too many in the file, e took it for empty, and the next setting it saved
  (opening a project was enough) replaced everything in it. The file is now left
  as it is, and a message says which line is wrong. The same goes for saved
  database connections, queries and API keys, and all of them are written so
  that a crash or a full disk midway leaves the old file.
- **e no longer crashes when it can't write its log**, as when the terminal it
  was started from with `--foreground` is gone.

### Security

- Dependencies updated, SQLite and the updater's download library to new major
  versions among them: no known vulnerabilities are left in what e is built from,
  and a weekly check looks for new ones. Building e needs Rust 1.89.

## [0.42.0] - 2026-12-26

### Changed

- **The editor follows the Markdown preview too.** Scroll the preview, or follow
  a link in it, and the editor goes to the same line; its caret stays where it
  was, and typing goes back there. The preview no longer keeps a place of its
  own while the editor is somewhere else.

## [0.41.1] - 2026-12-26

### Changed

- **e is built with a pinned Rust, 1.101.0**, the same in CI, in the releases
  and on your own machine: rustup reads it from `rust-toolchain.toml`. Nothing
  in the editor itself has changed since 0.41.0.

## [0.41.0] - 2026-12-26

### Added

- **Addresses in the text are links in the Markdown preview**: `https://…` and
  `www.…`, without the full stop or the parenthesis after them.
- **Enter in the middle of a Markdown list item, task or quote splits it**: what
  comes after the caret gets a marker of its own.

## [0.40.0] - 2026-12-26

### Added

- **Links to headings work in the Markdown preview.** `[text](#a-heading)` goes
  there, by the names GitHub uses, and `other.md#a-heading` opens the file at
  the heading.
- **Footnotes in the Markdown preview.** `[^1]` is a small number that goes to
  the note, which is at the end with a link back.
- **`<details>` folds in the Markdown preview**, under its `<summary>`. A link to
  something inside opens it.

## [0.39.0] - 2026-12-26

### Added

- **Markdown: Format Table** in the command palette lines up the table the
  caret is in: the pipes under one another, each cell on its column's side,
  short rows filled in. The caret stays in its cell.

## [0.38.0] - 2026-12-26

### Added

- **Task boxes in the Markdown preview can be clicked.** The `[ ]` or `[x]` in
  the text changes with them, `⌘Z` undoes it, and the preview stays where you
  had scrolled it.

### Changed

- **The Markdown preview follows the editor line by line**: the text at the top
  of the editor is at the top of the preview. It went by how far down the file
  you were, which drifted wherever an image, a table or a code block is drawn
  taller or shorter than it is written.

### Fixed

- **`↓` and `↑` go through wrapped lines row by row.** After `⌘↑`, Home, End or
  `⌘↓` the caret stayed on the first wrapped line it came to, and from the end
  of a wrapped row `↓` skipped the next one.

## [0.37.0] - 2026-12-26

### Added

- **Callouts in the Markdown preview.** `> [!NOTE]`, `[!TIP]`, `[!IMPORTANT]`,
  `[!WARNING]` and `[!CAUTION]` show their name and colour instead of the tag.
- **Table columns are aligned in the Markdown preview** as `:--`, `:-:` and
  `--:` say.

### Fixed

- **`⌘B` or `⌘I` twice on a word takes the markers off again.** The second
  press didn't see the markers just outside the selection: `**word**` became
  `****word****`, and `_word_` turned bold.
- **Enter in a fenced code block no longer continues a list.** After `- x` in a
  ` ```yaml ` block it added another `- `.
- **The Markdown preview shows YAML front matter as a block of its own**, not
  as a rule and a heading.
- **Images in table cells stay in the table** in the Markdown preview, with the
  text around them.
- **Line breaks are kept in the Markdown preview**: `<br>`, two trailing spaces
  and a trailing `\`.
- **Lists, code, images and nested quotes inside a quote stay inside it** in
  the Markdown preview.

## [0.36.0] - 2026-12-09

### Added

- **Markdown is coloured in the editor.** Headings in bold, `**strong**` bold
  and `*emphasis*` italic, code spans, links, list bullets, task boxes,
  quotes, tables and raw HTML; fenced code blocks in the language their fence
  names (` ```php ` with or without `<?php`, ` ```blade `, ` ```rust `,
  ` ```go `, …), also inside lists and quotes.
- **A Preview on/off switch** at the right of the breadcrumb bar for Markdown
  files, beside `⌘⇧M`. The preview now colours fenced code in its language,
  strikes `~~text~~` through instead of slanting it, keeps the full stop after
  an inline image with its sentence, and shows HTML `<img>` tags (a README's
  centred logo) at the width they ask for.
- **Indentation per file.** Enter, Tab and `⌘]` insert what the file uses:
  the `.editorconfig`'s `indent_style`/`indent_size`, else what the content
  already has, else the language's convention (tabs for Go), else `tab_width`
  spaces. The status bar shows it (`Tabs`, `Spaces: 2`) instead of always the
  setting.

### Fixed

- **Go: function names, calls and methods are coloured as functions.**
  `handler`, `make`, `s.Find()` and `fmt.Println` came out as plain variables
  and properties, as the catch-all patterns at the end of Go's query painted
  over the specific ones. The same for calls through struct fields in C/C++.
- **Go: Enter after `{` in a tab-indented file no longer mixes in spaces**
  (it added four spaces after the tabs).
- **`Esc` no longer closes the Markdown preview**; it is a pane, turned off by
  its switch or `⌘⇧M`.

## [0.35.1] - 2026-12-09

### Fixed

- **Colouring off the UI thread no longer costs twice the CPU.** Each
  re-colouring started a thread of its own, which first had to build the
  language's queries — 25 ms for a 47 KB Blade view that then takes 6 ms
  to colour. It now runs on one thread kept for the purpose, one job at a
  time, skipping any a later keystroke has made stale. Typing the same line,
  CPU per keystroke: Blade 32 → 17 ms, JavaScript 21 → 14 ms, about where
  0.34.2 was, with the UI thread as light as in 0.35.0. The colours land
  sooner after typing stops, too.
- **An ordinary PHP file no longer drops to full re-colouring.** Two slow
  keystrokes in a row sent a file there for good, and closing a statement in
  100 KB of PHP is three (14, 9 and 7 ms); so did deleting everything and
  undoing it. Now it takes five of the last six keystrokes, and big edits —
  a paste, an undo of one — aren't counted. A file that's slow on every
  keystroke still moves, after five instead of two. In that PHP file, CPU
  per keystroke went from 27 ms back to 11.
- **The cache of highlighted Blade and Vue fragments is bounded in size**,
  not just in number: on the long-lived colouring thread, typing in a big
  `@php` block could otherwise keep thousands of large fragments.

## [0.35.0] - 2026-12-09

### Changed

- **Typing is faster in Blade, JavaScript, TypeScript, HTML and Vue files.**
  These are coloured by re-reading the whole file on every keystroke, and
  that ran on the UI thread for files up to 64 KB. Now it does so only up to
  16 KB, and beyond that off the UI thread, while the colours on screen move
  with each edit so they stay on their text. Measured per keystroke: a
  48 KB Blade view 5.6 ms → 0.6 ms, 23 KB of JavaScript 3.0 ms → 0.4 ms.
- **The git change markers are worked out off the UI thread**, once typing
  pauses (80 ms), and move with the lines meanwhile. The diff against HEAD
  cost up to 4 ms a keystroke in a 100 KB file that differs a lot from HEAD.
- **A file where incremental colouring turns slow moves to the full path.**
  Where a line is the whole file (minified JSON: 10 ms a keystroke at
  100 KB) or nothing parses (44 ms a keystroke in a broken 100 KB PHP file),
  two slow keystrokes in a row send it off the UI thread for good — the broken
  file went from 44 ms to 0.9 ms a keystroke.

### Added

- `E_PERF=1` logs what each edit costs on the UI thread, for reporting slow
  typing (see Troubleshooting).

## [0.34.2] - 2026-12-07

### Fixed

- **`⌘Z` no longer goes forward in time after typing in the saved history.**
  Having stepped back into the saved history with `⌘Z`, typing something and
  then pressing `⌘Z` a few times undid the typing and then went *forward*
  again, re-doing the steps you had just undone (`one` → type ` four` → `⌘Z`
  → `one` → `⌘Z` → `one two`). `⌘Z` now undoes the typing and goes on back
  through the saved history from where you were. The same goes for `⌘Z`
  after a jump in the Undo Tree panel: it now steps back from the step you
  jumped to, instead of undoing the jump.

## [0.34.1] - 2026-12-07

### Fixed

- **`⌘Z` works after a restart.** The undo history saved with each file was
  restored, but `⌘Z` only used the editor's own history, which starts empty
  when the file is opened. Now, once the current session has nothing left to
  undo, `⌘Z` steps back through the saved history and `⌘⇧Z` forward again,
  until you type.
- **The saved history keeps up with the file.** It is written when the file
  is saved, as well as while you type (at most every 1.5 s), so the last
  edits before a quit are no longer missing from it.
- **A jump in the Undo Tree changes only what differs** and puts the caret
  there. It used to replace the whole text, which sent the caret and the view
  to the top. Typing after a jump is its own `⌘Z` step, not merged into the
  jump.
- **The Undo Tree panel does no work while it is closed** (it walked up to
  500 steps on every keystroke). The ● for the current step now follows you;
  it used to stay on the step that was current when the panel was first
  drawn.
- **A panic on a background thread no longer takes the editor down with
  it.** Language servers, debuggers, agents and database connections share
  state behind locks, and every later use of a lock held by a thread that
  panicked was a crash of its own. They now carry on with that state.

## [0.34.0] - 2026-12-07

### Fixed

- **The diff view no longer runs `git` on every keystroke.** It read HEAD's
  copy of the file with a `git show` on the UI thread each time the text
  changed; it now uses the copy the editor already keeps.
- **Merge conflicts have a list of their own** in Source Control, marked `!`,
  with **+** to mark one resolved. They showed up twice, in both Staged and
  Changes, with the same `U` as an untracked file, and Discard on them failed.
- **Discarding an untracked file works**: it moves the file to the Trash,
  after asking. `git checkout` has nothing to restore it from, so it always
  failed.
- **The branch menu works on a detached HEAD.** It listed `(HEAD detached at
  …)` as a branch, which couldn't be checked out.
- **Snapshots of large databases** stream to disk instead of being held in
  memory first, and a failed dump leaves no half snapshot behind.
- **A restore that reports many errors no longer hangs.** `mysql`/`psql`
  stopped reading the dump once their error output filled up, while `e`
  waited for them to read it.
- **The console reads SQL the way the connected database does.** A
  PostgreSQL function body in `$$ … $$` is one statement, JSONB's `#>` and
  `#>>` are operators instead of comments, and `\` is an ordinary character in
  PostgreSQL and SQLite strings — each of which split statements in the wrong
  place or found `:params` that weren't there. MySQL keeps `#` comments and
  `\'` in strings.
- **Binary values are shown and written back as their bytes.** A
  `BINARY(16)` UUID or a SQLite blob shows as `\x0123…`. Editing a row keyed
  by one now reaches that row, and Undo can put such a row back. A value over
  64 bytes shows its size and a hash of its content, so the conflict check
  still notices when it changes. Before, every 16-byte blob read as
  `<16 bytes>`, and MySQL binary values were mangled into text.
- **Fractional seconds are kept** in MySQL `DATETIME(6)` and `TIME(6)`
  values, so a row keyed by one is found and a change within the second is
  noticed.
- **The result grid builds only the rows in view.** A page of a thousand rows
  was twenty thousand cells, all of them laid out and restyled on every
  click. A JOIN with two columns of one name (`id`) shows both headers.
- **Move Class rewrites only what names the class.** Renaming a class in the
  move used to rename `$Order`, `$this->Order` and `'Order'` in strings too.
  Strings are now left alone, as the docs promised. A group import
  (`use App\Models\{Order, User}`) is split. Files that import the class
  follow a rename by its short name. Classes in its old namespace that used
  it without an import get one, and so does the moved class for the
  neighbours it used.
- **Evaluate says what it rolls back**: "database writes rolled back", not
  "writes". The docs list what it can't stop: MySQL DDL and `TRUNCATE`, an
  explicit `DB::commit()`, cache and Redis writes, immediate broadcasts, and
  HTTP sent without Laravel's client.

## [0.33.0] - 2026-12-07

### Fixed

- **Full-screen programs work in the terminal.** It now runs on a complete
  xterm emulator (the `vt100` crate): `vim`, `less`, `htop` and `git log`'s
  pager draw on the alternate screen, and when they quit the screen they
  covered comes back and their output stays out of the scrollback. Scroll
  regions, application cursor keys and inverse video work too.
- **Resizing the panel no longer loses the prompt.** Shrinking it moves the
  top lines into the scrollback and growing it brings them back; before,
  shrinking cut lines off the bottom, where the prompt is.
- **Split panes each get their own width.** Both shells were told the
  width of the whole panel, so lines in a split ran off the right edge.
- **Keys reach programs as xterm sends them**: Shift/Ctrl/Alt with the
  arrows, Home, End, Page Up/Down, Insert, Delete and F1–F12, Shift+Tab,
  `Ctrl+Space`, `Ctrl+[`, `⌥←`/`⌥→` a word at a time, Alt as Meta on Linux
  and Windows. Home and End move to the start and end of a zsh prompt (they
  did nothing there).
- **F-keys go to a full-screen program** (`htop`'s `F10`) while it runs, and
  stay the editor's at a shell prompt.
- **The mouse wheel scrolls `less`, `man` and `vim`** instead of the
  scrollback behind them.
- **The terminal answers programs' queries** for the cursor position and
  device attributes, which it ignored.
- **Closing a terminal ends its shell** (`SIGHUP` to its process group, then
  reaped) instead of leaving it running in the background.
- **fish users get their PATH.** The login shell's PATH was read as
  `"$PATH"`, which fish joins with spaces, so every tool looked missing.
- The terminal tab is named after the shell (`zsh 1`, `fish 1`).

## [0.32.0] - 2026-12-07

### Fixed

- **Completion opens on `.` and `->`.** Completion looked at the character
  before the one just typed (the caret moves past it only after the edit is
  handled), so `.` and `->` never opened the popup by themselves, `.` left the
  previous word's list standing, and the server was asked one character
  behind. It now asks where the caret is.
- **Completion opens on the server's own trigger characters** — `.` for Rust,
  TypeScript, Python and Go, `<` in HTML, `$`, `\` and `/` for PHP — and tells
  the server which one was typed.
- **The popup narrows as you type.** Servers that send their whole list once
  (rust-analyzer) and leave the narrowing to the editor kept showing all of
  it; the list is now matched fuzzily against what's typed, in the server's
  own order. Snippets aren't offered after `.` or `->`, where only members fit.
- **A completion whose edit reaches past the caret** replaces up to where the
  server said, instead of leaving the rest of the word behind it.
- **Code actions a server fills in only when picked** (`codeAction/resolve`)
  are resolved and applied; before, they did nothing. An action with both an
  edit and a command now runs both, and one with nothing to do says so.
- **Workspace edits that create, rename or delete files** (a Rust module
  moved by rename, a file a quick fix adds) do that, in the order the server
  gave; a deleted file goes to the Trash. `documentChanges` wins over
  `changes` when a server sends both, and files that aren't open are written
  atomically.
- **Language servers hear about files changed on disk**
  (`workspace/didChangeWatchedFiles`): a class created by `artisan make:`, an
  agent or a `git checkout` is known to Intelephense straight away, not after
  a restart.

### Added

- **Snippets with placeholders.** `${1:name}`, `${1|a,b|}` and `$0` work in
  the built-in snippets, your own, and the servers' completions (a function's
  arguments): the first placeholder is selected, `Tab` goes to the next and
  `⇧Tab` back. Before, the raw `${1:foo}` text was inserted.

## [0.31.3] - 2026-12-07

### Fixed

- **Saving keeps a CRLF file CRLF.** Trimming trailing whitespace took the
  `\r` of every line, so ⌘S turned a Windows file into LF. The final newline
  added is the file's own, and `insert_final_newline = false` in
  `.editorconfig` is now respected by the trim too.
- **Lines and columns from links land where they say.** `e --wait file`, the
  file links in agent and terminal output, review's "open file" and the diff
  in an agent card put the caret a line and a column too far; paths with `#`,
  `?` or `%` in them now open too.
- **`e --wait` for a new file** (`e --wait notes.md`) opens it empty instead of
  refusing. A file that was already open (the last commit's
  `COMMIT_EDITMSG`) is read again from disk, and the editor takes the keyboard
  from the terminal even when its tab was already the active one.
- **The agent panel gives the keyboard back.** Closing it returns focus to the
  editor, and opening it no longer takes the focus from a palette or dialog
  opened in the meantime.
- **Norwegian and other non-ASCII text:**
  - Go to line with a column on a line with `æ`, `ø` or `å` could put the
    caret inside a character, and the next edit crashed.
  - Copy and cut in text fields copied the wrong part of a selection with
    such letters; paste over a selection put the cursor in the wrong place.
  - Find with *Match case* off now finds `Ø` for `ø`, and *Whole word* no
    longer matches `foo` in `blåfoo`.
  - A rename preview no longer crashes on a position inside a character.
- **⌘/, ⌘[ ⌘] and ⌃⇧- on a Norwegian Mac.** A shortcut named by its symbol
  now works however the layout types it: ⌘⇧7 is ⌘/ (toggle comment), ⌘⌥8 is
  ⌘[ (outdent), ⌃⇧- (⌃_) goes forward.
- **⌥-click only adds a cursor.** It also toggled a breakpoint; breakpoints
  are a click left of the line number, or F9.

## [0.31.2] - 2026-12-07

### Fixed

- **Typing a bracket or quote no longer types it twice.** With auto-pairing on
  (the default), `(` gave `(()`, `"` gave three quotes, and typing `)` over a
  `)` gave `))`: a key the editor had handled was then typed as well. ⌥Z (word
  wrap) no longer puts an `Ω` in the file.
- **⌥ characters in every text field.** On a Norwegian, German or other
  European Mac keyboard `{ } [ ] | @ $ \` are typed with ⌥, and the search,
  replace, ⌘P, rename, settings and database fields dropped them. In the
  editor, brackets typed with ⌥ are auto-paired too.
- **Lists show what they hold.** Search hits, code actions, the outline, the
  debugger's frames and variables, hunk peeks, diffs and 20 other lists kept
  a row's old text, and its old click target, when the list changed under it.
- **Workspace search stays open when you use it.** A click on the Replace
  field, Aa, Replace All or a ⌘P source tab closed the overlay; now only a
  click outside it does, and typing goes back to the search field.
- **e-verify calls a route that stopped answering broken**, not faster: no
  response (a crash, a refused connection) is fast and runs no queries.
- **A pull request's review can't land in another one.** Switching pull
  request, or back to the session, while one was still loading let the slow
  one overwrite what was shown — Revert and Ship included — and the new one
  never loaded.
- **Cascade stays fast in a long chat.** Every token streamed diffed every
  edit card's files again and rebuilt their views; now that happens when an
  edit lands.
- **The migration dry run only runs on a local database.** It refuses a
  production app or a database on another host, with the same guard as
  inline evaluation, and only runs in a trusted project.
- **No database connection behind your back.** The column cache e reads on
  opening a project now waits for the project to be trusted, and leaves a
  database that looks like production alone.
- **Installing the `e` command** passes the app's path to the administrator
  prompt as an argument, so a quote in the path can't break the root shell
  command; off macOS it says what to run.
- **A failed update keeps the old app.** When the new app couldn't be put in
  place and the old one couldn't be put back, the old one was deleted with the
  staging folder.
- **JUnit reports**: a test's `name` was read from `classname` when that came
  first (Vitest, Jest, pytest, JUnit 5).
- **Windows: links open without cmd.** `cmd /C start` read `&`, `|` and `%` in
  a URL as its own.
- Text fields no longer start another cursor-blink timer each time they are
  drawn.

## [0.31.1] - 2026-11-22

### Fixed

- **The agent panel takes the keyboard when it opens.** Opening it (⌘L),
  switching agent or restarting one left the keys with the editor until the
  panel was clicked, so a ↓ in Claude Code's "do you trust this folder?" never
  reached it, and the Enter that followed answered *No, exit*.
- **An agent that has exited says so.** The panel shows "<agent> has exited",
  and Enter (or ⟳) starts it again, instead of a dead screen.
- **A launch from the Dock or Finder no longer opens `/`.** With no last
  project, e opened the folder it was started in, which from the Dock is the
  filesystem root; it opens the home folder now, and `/` is never reopened as
  the last project.

## [0.31.0] - 2026-11-21

### Added

- **`e --wait`** (`-w`): opens a file and returns once its tab is closed, for
  `GIT_EDITOR`, `EDITOR` and the like. In e's own terminal they are set to it,
  so `git commit`, `git rebase -i` and `crontab -e` open their file in a tab of
  the same window instead of vim in the terminal. `e <file>` in that terminal
  opens the file in the same window, too. `"terminal_editor": false` turns it
  off.
- **Review a pull request in the editor.** **Pull requests** in the review
  panel (or *Review: Pull Requests (GitHub)…*) lists the repository's open pull
  requests with their checks and review state. A click reviews one the way a
  session is reviewed: GitHub's diff, ranked by risk and flagged by the same
  checks and the project's rules, with its files read as the pull request has
  them. There is no checkout: its commits are fetched without touching a branch.
  **Open on GitHub** and **Check out** are there when you want them. It uses
  the GitHub CLI (`gh`).

### Changed

- **Cascade uses the agent's name.** With Claude Code, Codex or another ACP
  agent, the panel's tab and empty state show that agent's name, not Elyra's.
  The "Add an API key" hint is only shown for Elyra, the one agent that uses
  those keys.

## [0.30.0] - 2026-11-21

### Added

- **Tool cards in Cascade open to the whole output.** A card with more than
  its eight-line preview has a **▸**; a click on its first line shows all of
  it, and another closes it again.
- **Edits show what they changed.** A tool call that edits a file shows a small
  coloured diff on its card: the lines taken out and put in, with a line of
  context, under the file's name and counts. Click the name to open the file
  at the change. This works for ACP agents' diffs and for Elyra's `edit`.
- **Model and mode for ACP agents.** Claude Code, Codex and the other ACP
  agents get a chip in the composer for each setting they offer for the
  session, such as the model, the mode (*Plan*, *Accept edits*…) or the
  thinking level. The chips appear when the panel opens, before the first
  message. The model and thinking level are remembered per agent; the mode is
  chosen each session.

- **`e --help`** (`-h`) lists the options instead of opening a window.

### Fixed

- **`e -- -V` opens the file `-V`.** After `--` every argument is a path,
  where before `--version` was looked for anywhere on the line.
- **Snapshots of a database with no host or user set** leave `--host` and
  the user flag off, so `mysqldump` and `pg_dump` use the local socket and
  the OS user rather than an empty value.
- **A ClickHouse connection added without a port** is recognised as the one
  in `.env` on 8123, as MySQL and PostgreSQL ones already were.
- **Windows: `PATH` is read and written with `;`**, and Composer's global
  `vendor/bin` there (`%APPDATA%\Composer\vendor\bin`) is found too.

## [0.29.2] - 2026-11-20

### Fixed

- **laravel-lsp showed "click to install" though it was installed.**
  `composer global require` puts it in Composer's `vendor/bin`, which isn't
  on `PATH` unless the shell adds it. `e` now looks there too, after
  everything the shell put on `PATH`.

## [0.29.1] - 2026-11-20

### Added

- **`e --version`** prints the version and exits.
- **Right-click in an agent's terminal** offers Paste and Copy screen, as
  the terminal does.

### Fixed

- **The macOS app of 0.22.0–0.29.0 was 0.21.0 inside.** The build put the
  new program where `CARGO_TARGET_DIR` said and packed the one in `target/`,
  so the `.dmg` and the `.app.zip` the updater installs had 0.29.0 on the
  label and 0.21.0 running — which kept finding 0.29.0 "available". The
  build scripts follow `CARGO_TARGET_DIR` and stop unless the program is the
  version being built; the updater checks the program too, not only the
  label. Linux and the `.tar.gz` archives, built by CI, were right.
- **Editing a connection while the add form was open** showed the empty form
  instead of the connection's values.
- **Seed** wasn't offered on the app's database when it was added with the
  host or port left out.
- **A snapshot refuses** a database given as a `postgresql://` address and a
  host or user that starts with `-`.

## [0.29.0] - 2026-11-19

### Added

- **Copy from Cascade.** Tool and receipt cards and notices can be selected,
  and right-clicking a tool card copies its whole command or output (the
  card shows a few lines).
- **Copy screen** in the terminal's right-click menu.
- **⌥⌘↵ in the SQL console** explains its own statement.
- **Copy mine** on the conflict banner keeps the values a conflict took off
  the staged changes.

### Fixed

- **⌘V didn't paste into the terminal.** It typed a `v`, and other `⌘`
  chords typed their letter; it now pastes, as does `Ctrl+Shift+V` on Linux
  and Windows and `Shift+Insert`. The same in an agent's terminal.
- **A pasted block ran line by line.** The terminal now follows the shell's
  bracketed-paste mode, so the block lands at the prompt; an escape in the
  pasted text can't end it early.
- **⌘C/⌘V in text fields did nothing with Caps Lock on**, or on a layout
  that puts another letter on those keys.
- **The test runner's JUnit report path wasn't quoted**, so a temporary
  folder with a space or quote in it broke the run.
- **A flaky test of the socket cleanup:** a socket made a moment ago could
  have a time just ahead of the clock and be kept even with no grace.
- **Typing into a NULL cell, or a nullable field of a new row, was thrown
  away** unless NULL was unticked by hand. Typing a value now unticks it.
- **A read-only check could be read past on PostgreSQL**: with an escape
  string (`E'\''`) or `standard_conforming_strings` off, a `#` (XOR to
  PostgreSQL) hid a statement from both readings. A third reading, of such
  a server, must agree too.
- **ROLLBACK was refused** on a read-only connection's console.
- **Restoring a snapshot:** tables made since are dropped first; a database
  behind an SSH tunnel, a read-only connection and a database name that
  isn't one are refused; no `--port=0`; `pg_dump`/`psql` no longer wait for
  a password on a terminal.
- **Editing a connection** left its row in the panel tied to the old one:
  its lock and environment label no longer worked.
- **Changing a row's key and another column** in one Submit lost the other
  change, and its Undo looked for the row by the old key. A row's edits are
  now one statement. A delete checks the row is still as read.
- **A large CSV import froze the editor**: it was read on the UI thread,
  and the confirmation drew every statement. It reads in the background and
  lists the first hundred.
- **Undo ran on whichever connection was active**, not the one written on;
  and the log's rows could show an older entry's text.
- **Seeding** went to the app's database whichever table was shown; it's
  offered there only.
- **A factory lowercased an enum's values** (`ENUM('PAID')`), and could
  break on a column name with a quote; such names are left out, and an
  index migration refuses them.
- **Grove's `.test` and `.localhost` databases started read-only**, though
  labelled local.
- **SQLite's `SCAN CONSTANT ROW`** (and a subquery's scan) showed as a full
  table scan; **ClickHouse search** skipped tables with a UUID column.
- **Cancel** reaches a search's connection, a new run stops the one it
  replaces, and **Follow FK** no longer overrides what was opened while it
  looked.

## [0.28.0] - 2026-11-16

### Added

- **Restore a snapshot.** **⤓** on a local connection is now a menu: take a
  snapshot, or restore one of its snapshots. Restoring asks first and takes
  a snapshot of the database as it is, so it can be undone the same way.
- **Migrate takes a snapshot first** when Grove isn't there to, and an agent
  can ask for one with `db_snapshot`.
- **Undo a deleted row.** The write log's **Undo** now inserts a deleted row
  again, as it was read.
- **Table sizes** beside the row counts in the tree.

### Fixed

- **A SQLite snapshot could miss recent writes.** It was a copy of the file,
  without what's still in the write-ahead log; it's now `VACUUM INTO`, and a
  restore goes through SQLite's backup API.
- **A PostgreSQL snapshot couldn't be restored** over its database: the
  dump didn't drop what it creates. It's now taken with `--clean
  --if-exists`, and replayed in one transaction that stops at an error.
- **Snapshots of two databases with the same name** shared a folder. Each
  database has its own now.
- **Search all data on PostgreSQL** told case apart, and skipped any table
  with a `json` or `uuid` column. It now uses `::text ILIKE`.

## [0.27.0] - 2026-11-15

### Added

- **EXPLAIN shows the plan as a tree.** Each step sits under the one it
  feeds, with its conditions, and full scans are in red. On MySQL and
  PostgreSQL each step has the cost and rows the engine estimates, and the
  step that costs the most on its own is marked. It's read from each
  engine's structured plan: SQLite's `EXPLAIN QUERY PLAN`, MySQL's JSON (in
  both of its layouts) and PostgreSQL's JSON. **Show as table** shows the
  rows `EXPLAIN` gave instead.

### Fixed

- **Two snapshots at once could fail.** The temporary index a turn's
  snapshot is built in was named by the clock, which macOS gives to the
  microsecond, so two in the same microsecond collided on its lock.

## [0.26.0] - 2026-11-15

### Added

- **An index from EXPLAIN, as a migration.** When one index would cover a
  query, the EXPLAIN banner offers **+ Index on … → migration**, and
  **Suggest Index** writes it too: the `=` columns first, then the range or
  sort column, never one the table already has. Outside a Laravel project
  its `CREATE INDEX` is copied. The agent is asked when no single index
  fits.
- **Generate a factory from a table.** **Seed ▾** offers *Generate
  …Factory* when the table has none: each column filled by its name or
  type, a foreign key by its model's factory. It also seeds 10, 100 or
  1,000 rows.
- **Related → lists every table** that points at a row, with how many of its
  rows do, instead of opening the first.
- **Structure shows the DDL**, with its indexes, and **⧉** copies an index's
  `CREATE INDEX`.

### Fixed

- **PostgreSQL's Copy DDL** was rebuilt from the column list: no defaults,
  constraints or indexes, and a composite primary key marked on each of its
  columns. It now comes from the catalog.
- **SQLite's DDL** left out the table's indexes.

## [0.25.0] - 2026-11-15

### Added

- **An import dialog for CSV.** **⬆ CSV** now opens a dialog before
  anything is written:
  - It reads the delimiter from the header (`,`, `;` as Excel writes it, or
    tab) and ignores a byte-order mark.
  - It maps each CSV column to a table column by name, loosely, and lets you
    pick another or skip it.
  - Empty fields go in as NULL or the column's default, and a preview shows
    the first rows.
  - It warns about values that don't fit their column's type, empty values
    headed for a NOT NULL column, and rows with the wrong number of fields,
    each by line.
- **A view's definition** shows in its Structure tab, with **Copy
  definition**. ClickHouse views are listed.
- **Export and copy in every format.** **Export ▾** and **Copy ▾** each
  offer CSV, TSV, JSON, a Markdown table and `INSERT` statements.

### Fixed

- **Exported `INSERT`s could break on MySQL.** A value ending in a backslash
  ended its string early; names weren't quoted. They're now written for the
  connection's database.
- **JSON export sorted the columns** alphabetically, and kept one of two
  columns with the same name. It keeps the result's columns as they are.
- **Structure could show the previous table's columns** in place of the
  next one's, since its rows were kept by position.

## [0.24.0] - 2026-11-15

### Added

- **SQL completion knows aliases and keywords.** After `u.` it offers the
  columns of the table `u` stands for, wherever in the statement the alias
  is defined. Elsewhere it offers the columns of the tables the statement
  names, and SQL keywords, those that fit the clause first. Nothing pops up
  inside strings and comments. The console and SQL in PHP strings share it.
- **A result tab shows its statement** when hovered.
- **Rows staged for deletion are struck through.**
- **JSON opens laid out in the value editor**, keys in their own order and
  numbers as written. Saved unchanged it stays as it was; edited, it goes
  back on one line in the style it was read in. The value viewer no longer
  sorts an object's keys.

### Fixed

- **The completion list showed old items.** Its rows were kept by position,
  so a new list could show the text of the one before it. This affected
  completion everywhere, not only SQL.
- **Console completion ran a keystroke behind**: it read the text before
  the key was applied, so `u.` offered what fit `u`. A space after `FROM`
  now offers the tables too.

## [0.23.0] - 2026-11-15

### Added

- **Submit no longer overwrites a change made meanwhile.** Before writing,
  Submit reads each edited and deleted row again in the same transaction,
  locked, and checks the edited cell still holds the value the grid showed.
  If a row changed or went away, nothing is written: a banner says what each
  such row holds now, those changes are taken off the staged set, the table
  is read again, and the rest stay staged.

## [0.22.0] - 2026-11-15

### Added

- **The confirmation says how many rows a write touches.** Each statement
  shows its rows, counted on the database while the dialog is open (up to
  10,000), and the dialog sums them up. An `UPDATE` or `DELETE` is counted
  by running its `WHERE` as a `SELECT`, which is checked to only read first;
  forms it can't read safely say *rows not counted*.
- **A multi-line value editor.** Double-clicking a cell opens its value in a
  multi-line editor (⌘↵ to stage, Esc to cancel), and a JSON column only
  takes valid JSON.
- **An agent's query names its environment.** The consent dialog shows the
  database's environment in its colour.

### Changed

- **+ Row stages the new row** with the table's other changes instead of
  inserting it at once. It shows in green above the table's rows and is
  inserted on Submit, in the same transaction, or dropped on Revert.
- **The agent socket's `db_schema` and `db_query` use the active
  connection** when none is named, instead of the first one connected; with
  several connected and none active they say so.

### Fixed

- **The connection form showed an empty SSH box** for SQLite and when the
  tunnel was off.
- **The confirmation for a console run said only the flagged statements
  would run** ("Run 1 statement(s)") when the others run with them. It now
  says how many run in all and which need a look.

## [0.21.0] - 2026-11-15

### Added

- **Set a connection's environment by hand.** The connection form has an
  **Environment** row: **Auto** shows the guess, or pick local, staging or
  production. The choice drives the colour, the read-only default and which
  writes ask first; the form warns when local overrides a guess of staging
  or production.
- **Active connection switcher.** A chip under the Database panel's title
  and at the top of the results panel shows the active connection in its
  environment's colour; click it to switch to another, connecting it if
  need be. The console, search, EXPLAIN and relationships all use it.

### Fixed

- **⌗ New query kept a table open on another connection** as the grid's
  table, so paging could load that table from the new connection.
- **The grid could show the previous result's cells** under a new result's
  columns, when switching result tabs or running a query after browsing a
  table: rows were matched by position only.
- **The results title named the table** while a result tab was shown; it now
  names the tab.

## [0.20.2] - 2026-11-15

### Fixed

- **Opening a table closed every result tab**, pinned ones too. Result tabs
  now stay; the table has a tab of its own at the start of the strip that
  brings it back at the page, sort and filter it was left at. A result tab's
  rows are read-only even while a table is open beside it.
- **Search all data, EXPLAIN from the runtime panel, Run/Explain SQL under
  cursor and schema relationships used the first connected database**, not
  the one the panel is showing. They now use the shown one, or the only one
  connected, and ask you to open a table rather than guess when several are.
- **SQL console completion offered the `.env` database's tables**, whatever
  database the console ran against. It now reads the schema of the
  console's own connection, and again after a refresh or reconnect.
- **An EXPLAIN plan opened in the grid as rows of the table last shown**, so
  its cells could be edited as that table's. The plan now has a read-only
  **EXPLAIN** tab, and **Suggest Index → ask the agent** on its banner is a
  button; it was only a label.
- **Result tabs could keep the title of the tab that had been there before**
  after a new run or search.
- **The Database guide promised more than the panel does.** It no longer
  mentions keyword completion in the console, and says that only console
  queries stop at 1000 rows, since tables are read a page at a time.

## [0.20.1] - 2026-11-14

### Security

- **A read-only PostgreSQL connection could be switched to writes.** The
  read-only check skipped quoted names, so
  `SELECT pg_catalog."set_config"('default_transaction_read_only', 'off', false)`
  counted as a plain read. It also misread `$$ … $$` strings and nested
  `/* /* */ */` comments, which could hide a `DELETE`. Quoted names now
  count, calls such as `set_config` and `nextval` are writes however they
  are spelled, and PostgreSQL's quoting and comments are read as PostgreSQL
  reads them.
- **The SSH password helper had a predictable name in `/tmp`.** It is now
  made in a new private folder (0700) and removed afterwards, even when ssh
  fails to start.

- **Opening a folder for the first time could trust it.** On a fresh
  install the trust list is seeded from your recent projects, and the folder
  being opened was added to that list just before. Trust is now decided
  before the folder is recorded as recent.
- **An agent could trust a project by itself.** The agent socket ran palette
  commands (`trust-project`, `run-test`, …), code actions and Cascade's
  controls for any process holding it. These now need UI automation
  (`E_UI_AUTOMATION=1`), like the socket's keys and clicks. The project's
  rules are no longer handed out over the socket (`rules`, `laravel_map`)
  before the project is trusted.
- **Inline evaluation could write outside its scratch copy.** A Storage path
  with `..` (`Storage::delete('../../…')`) reached real files. It is now
  refused. A connection whose remote host is given only in `url` (`DB_URL`)
  is refused like one given in `host`. The run's script and scratch copy
  live in a new private folder that is removed afterwards, even after a
  timeout.
- **Updates name their version and target.** Each release archive also gets
  a signature over a manifest of its version, name and SHA-256, and the
  updater requires it. An older signed archive can no longer be offered as
  a newer one, nor one platform's archive as another's. The signature over
  the bytes alone is still published for clients up to 0.20.0. On macOS the
  code-signing check now names e's bundle identifier, not only the team.
- **Predictable temporary files.** The updater's download folder, a
  replayed request's headers and a test run's JUnit report were written
  under names anyone could guess in the temp dir. In a shared `/tmp`
  another user could put a link there first. Each now gets a new private
  folder (0700) of its own.
- **Test names reached the shell unquoted.** A test name or path with
  `$(…)` or backquotes in it ran as a command when the test was run. They
  are now quoted.

### Fixed

- **Read-only ClickHouse connections couldn't read.** Every limited read
  (browsing a table, counting rows, the console) failed with "Cannot modify
  'max_result_rows' setting in readonly mode". They now use ClickHouse's
  `readonly=2`, which allows the row limit and still refuses writes and DDL.
- **ROLLBACK was refused on a read-only connection.** After an error in a
  transaction on a read-only PostgreSQL connection, nothing could end it.
  ROLLBACK, ABORT and ROLLBACK TO a savepoint now go through, and read-only
  is set again afterwards.
- **A limited PostgreSQL read could run twice.** When a read failed inside
  the row limit e wraps it in, it was run again as written for any error
  in class 42, such as a permission error partway through. A volatile
  function in it then ran twice. Now it is rerun only for errors the
  wrapping itself can cause.
- **Cancel didn't stop the rest of a run.** In a console run of several
  statements, the ones after the cancelled one still ran. **Search all
  data** went on through the remaining tables. Both now stop.
- **A slow answer could land on the wrong table.** A page, a row count or a
  table's columns that arrived after you had moved on to another table
  were shown on that one. They are now dropped.
- **A new password showed as you typed it**, and editing a connection
  dropped its label, so a connection marked production could lose that
  mark. The password field starts hidden, and the label is kept. For MySQL
  over SSH, the TLS hint now says that Verify can't check the host name
  there.

- **Replace All changed files the preview didn't list.** An open tab under
  the project, such as a file in `vendor/` or a `.env`, was replaced and
  saved even though gitignored and hidden files were left out of the
  preview. Only the files the preview listed are changed now, open or not.
  ⌘⇧F also searches tracked dotfiles such as `.github/workflows/*.yml`
  and `.env.example`.
- **Replace in the find bar could use old matches.** After the file had been
  edited, Replace and Replace All acted on where the matches had been,
  which could change the wrong text. They now find again first.
- **A caret could be left past the end of the text.** An edit from
  formatting, the other split pane or outside the editor didn't move the
  carets, and a caret past the end or inside a character could crash e.
  Both panes' carets now follow the edit. The sticky header follows its own
  pane.
- **A test run could hang.** Without a login PATH (in `cargo test`, or after
  a slow shell at startup) the interactive shell a test runs in stopped on
  the terminal and never finished. Runs now start in a session of their
  own. Stop no longer sends SIGKILL to process ids it saw two seconds
  earlier, which may belong to another process by then.
- **Commits went unnoticed in a git worktree.** In a worktree, `.git` is a
  file. Neither the watch nor the fallback polling found the reflog, so a
  commit or checkout made outside e didn't refresh anything. The real git
  folder is now followed. A `.git/logs` or `storage/logs` that doesn't
  exist yet is watched once it appears.


- **Staged changes in the data grid were lost.** Cell edits and row deletes
  waiting for **Submit** were dropped without a word when you went to another
  page, sorted, filtered or opened another table. A console result could even
  show them on the wrong cells. They are now held by each row's primary key
  and stay staged until you submit or revert them, showing again on their
  rows wherever those turn up. The pending-changes bar names the table they
  belong to, and Submit works from anywhere in the panel.
- **+ Row skipped the safety rails.** Inserting a row wrote it at once, with
  no confirmation on staging or production and no entry in the write log.
  On a database that isn't local it now opens the confirmation dialog first,
  as any other write there does, and every insert is logged, with an Undo
  when the primary key was given.
- **Importing a CSV could log a cancelled Submit.** The import recorded
  whatever statements an earlier, cancelled Submit had prepared as if they
  had run, and it cleared the staged changes. The confirmed statements now
  carry their own log entries.


## [0.20.0] - 2026-11-14

### Added

- **Workspace trust.** Opening a folder no longer runs its code. Until you
  trust a project, `e` reads it but doesn't run it:
  - no `php artisan`, Pint, PHPStan, tests, tasks or debugger
  - no language server that loads project code
  - no `.e/rules.toml` handed to an agent as instructions

  A banner says what is held back, and **Trust Project** starts it.
  Projects in your recent list are trusted automatically the first time.
  See [Workspace trust](docs/workspace-trust.md).

- **TLS for database connections.** PostgreSQL always connected without
  TLS, ClickHouse always over plain `http://` and MySQL never used the TLS
  it was built with, so passwords and data crossed the network in the clear.
  Each connection now has a TLS setting:
  - **Auto:** encrypts direct connections to other hosts when the server
    offers it.
  - **Off:** never encrypted.
  - **Require:** always encrypted, the certificate not checked.
  - **Verify:** always encrypted, with the certificate checked, optionally
    against your own CA.

  `DB_SSLMODE` and `MYSQL_ATTR_SSL_CA` are read from `.env`.

### Changed

- **Changes on disk show up as they happen.** `e` used to look for them every
  half second, and every two seconds for the Laravel data and the git
  history. It now watches the project:
  - A file changed in a terminal or by an agent shows at once.
  - A file created or deleted outside `e` appears in or leaves the file tree.
  - A commit or checkout updates the change marks.
  - A new entry in the Laravel log reaches the editor.

  `vendor`, `node_modules`, build output and Laravel's `storage` aren't
  watched, except its logs. Where the watch can't be set up (a full inotify
  limit on Linux, say), `e` keeps looking every half second.
- **An agent's commands wait for your OK.** `run` (a shell command) and
  `tinker` (PHP in your app) over the editor socket used to execute as soon
  as an agent sent them. A card now shows what is about to run:
  - **Run once:** runs it, and the next command asks again.
  - **Allow for this session:** runs it and everything after, so a
    test-fix loop goes on by itself after one click.
  - **Deny:** runs nothing.

  **Ask before agent commands** in Settings → Agents turns the card off.
- **Fewer copies of an open file in memory.** Every language server for a
  file kept its own copy of the text, and so did each edit sent to them. They
  now share one. A file over 1 MB no longer keeps an undo-history tree either:
  it held another full copy and compared the whole file on every keystroke.
  ⌘Z still undoes in such a file; only the history panel is off.

### Fixed

- **Cancel didn't stop a PostgreSQL query.** It freed the console, but the
  query ran on to its end, and the connection stayed busy with it: the next
  query waited behind the one cancelled. Cancel now asks the server to stop
  it, and the connection is free at once. MySQL and ClickHouse queries are
  stopped with `KILL QUERY`, and SQLite statements are interrupted.
- **A large result was read whole before it was cut.** The SQL console shows
  the first 1000 rows, but PostgreSQL handed over every row the statement
  made and ClickHouse sent its whole answer, all held in memory first.
  - **PostgreSQL:** a read is now asked for one row past what's shown.
  - **ClickHouse:** the server stops making rows there, and the answer is
    read row by row.

  Measured on queries of 50 and 500 million rows: 1.2 s and 3 ms.
- **PostgreSQL errors said only “db error”.** The server's own message, with
  its detail and hint, now shows.
- **Replace in workspace wrote over open files.** It rewrote every file on
  disk, so a file open with unsaved edits ended up with a disk conflict, and
  the unsaved text was neither searched nor replaced.
  - **Open files:** search and replace now read the editor's own text.
    Replace changes it in the editor, as one step undo takes back, and saves
    the file again only if it had no unsaved edits.
  - **Encodings:** files in UTF-16 or a legacy encoding were skipped; they
    are now found and written back in their own encoding. A replacement that
    encoding can't hold leaves the file as it was and says so.
  - **Typing a search** runs it once the keys pause, and a search typed past
    stops walking the project.
- **Each test run started an interactive login shell.** Every run of the
  tests, after each save with tests on save, went through `$SHELL -ilc`,
  which reads your profile and rc files again (oh-my-zsh, nvm, a prompt)
  and turns on job control. `e` already takes the login shell's PATH when it
  starts, so a test run now uses a plain `$SHELL -c`: 7 ms instead of 46 ms
  here, and more with a heavier rc file. If the login shell couldn't be asked
  at startup, test runs keep using the login shell.
- **Connecting to a large database held it busy.** The Database panel
  counted every table's rows, one `SELECT COUNT(*)` after another, as soon as
  a connection opened. On a large PostgreSQL or MySQL database that scanned
  table after table for minutes, and the panel's one connection was busy
  all the while. The table tree now shows what the server already knows: one
  catalog query for PostgreSQL's and MySQL's estimates (shown as `≈12.3k`)
  and ClickHouse's own counts. The exact count still comes when you open a
  table.
- **Formatting a file applied its changes one at a time.** A formatter's
  edits, trimming trailing whitespace on save and a completion's extra edits
  (a `use` import, say) each went in as a separate change. Every change
  rebuilt the file's text and redid its syntax tree, git marks and
  language-server update on the UI thread, so a formatter touching 400 lines
  did all of that 400 times. They now go in as one change: in a measurement
  of 2000 edits, 1 ms instead of 124 ms, before any of that work.
- **Inline evaluation could write files.** `⌘↵` rolled back the database
  and faked mail and HTTP, but files written through `Storage` landed on
  disk, so evaluating something that saves an invoice saved it. Writes now
  go to a scratch copy the expression reads back from, on every disk. Real
  files are read and never changed, and the copy is removed afterwards.
- **Updates on Linux are signed.** The updater checked a downloaded archive
  only against the `.sha256` beside it on the same release page, so anyone
  who could change one could change both. Archives are now signed by the
  release workflow with a key whose public half is built into `e`, and an
  archive without a valid signature isn't installed.
- **Stop didn't stop a test run.** Tests ran without e keeping hold of
  them, so a run that hung went on, the Tests panel said “running” for
  good and tests on save waited behind it. Each run now has its own process
  group. **Stop** in the Tests panel, or **Stop Tests** (`⌘⇧P`), ends the
  whole run, PHP and anything it started included. The run then shows as
  stopped, not failed, so the fix-to-green loop doesn't hand it to the agent.
- **Foreign keys in PostgreSQL could point the wrong way.** The query behind
  the Database panel's foreign-key hops matched constraints by name across
  schemas and tables. A table with a namesake in another schema got that
  table's keys too, a key over two columns came back as every pairing of
  them, and keys on tables owned by someone else went missing. Keys now come
  from PostgreSQL's catalog, column by column, for the tables the panel
  shows.
- **A comment could hide a destructive statement in the SQL console.** The
  check that asks before a `DROP`, `TRUNCATE` or a `DELETE`/`UPDATE` without
  `WHERE` read only the first word, so `-- cleanup` on the line above, or a
  `/* … */` in front, let it run on a local database without asking. It now
  reads past comments and strings, and also catches `ALTER TABLE … DROP`, a
  `DELETE` inside a `WITH`, and a `WHERE` that belongs to a subquery rather
  than the statement.
- **A split editor mixed up its two panes.** Both panes kept their editor
  for a file in one place, and the right one won, so in the left pane
  auto-closing brackets, completion, go-to and hover moved the caret in the
  right one. Each pane now has its own editor and caret. Splitting keeps
  your place and opens the new pane there, and **Focus Other Pane** (`⌘⇧P`)
  moves between them from the keyboard.
- **A finished debug session could end the next one.** Each session left an
  event handler behind for good, so a `terminated` that the previous
  adapter sent late (after **Stop**, say) cleared the session just started.
  Each session now owns its handlers and they go when it ends. A debug
  adapter that fails to initialise or launch now says so in the Debug panel
  instead of leaving it at “launching…”.
- **Updating on macOS kept e's signature intact.** The updater used to swap
  the binary inside `e.app` for an unsigned build and rewrite its
  `Info.plist`, which broke the app's code signature, and with it
  Gatekeeper's trust, Keychain access and the permissions granted to `e`.
  It now installs the whole signed, notarized app from the release, and only
  after `codesign` confirms it is sealed by e's Developer ID and is the
  version offered. Updating from 0.19.1 or earlier still goes the old way
  once; the update after that, or installing from the DMG, puts a properly
  signed app back.

## [0.19.1] - 2026-10-31

### Fixed

- **`⌘O` quit the app on macOS 27.2.** `e` stored a setting
  (`NSTreatUnknownArgumentsAsOpen`) in its defaults that macOS's open-panel
  service reads, and since 27.2 the service crashes on it as it launches, so
  every file dialog took `e` down. The setting now lives only in the running
  app, and the stored one is removed at launch. A file dialog the system
  can't open now says so instead of quitting.

## [0.19.0] - 2026-10-30

### Changed

- **Messages show in the window.** What `e` has to tell you shows at the
  bottom right and goes by itself, instead of in macOS Notification Center
  (or `notify-send`) every time. The pointer on a message keeps it, a click
  dismisses it, and a repeat is counted rather than shown twice. While `e`
  isn't the app in front, a message still goes to the desktop as well.

## [0.18.0] - 2026-10-30

### Added

- **Explain an Eloquent query.** In a Laravel project, `⌥⌘↵` on an Eloquent
  chain, outside a SQL string, runs it (rolled back) and asks the database
  for the plan of each select it ran, on the app's own connection. A chain
  that hasn't run yet is explained without running. The end of the line says
  whether every query used an index. Where one scans a whole table, the line
  names the composite index its `where` and `order by` ask for, and `⌘.`
  writes it as a migration.

- **Evaluate an expression where it is written.** In a Laravel project, `⌘↵`
  outside a SQL string evaluates the PHP statement at the caret (or the
  selection) in the booted app. It runs in the file's namespace, with the
  file's imports. The value shows at the end of the line, with the queries it
  ran and its time. `⌘.` there shows it all in the Tinker panel.

  Nothing it does sticks: writes are rolled back, and mail, notifications
  and queued jobs are faked. It refuses to run against an app that boots as
  production, or one whose database isn't on this machine.

### Fixed

- `⌘↵` with the caret after a line's `;` evaluates that line, rather than
  finding nothing.

## [0.17.0] - 2026-10-30

### Added

- **Project rules.** Write the project's own rules in `.e/rules.toml`:
  - what a rule says;
  - the files it covers;
  - a pattern it `forbid`s, or one it `require`s, in each file or each
    public method.

  `e` underlines a file that breaks a rule as you type. Session Review flags
  a change that breaks one where it changed, and an `error` rule blocks the
  ship gate. A new Cascade session's first message starts with the rules.
  Agents can read them, and where the project breaks them, over the socket
  (`rules`, and `laravel_map`). **Project Rules: Open** starts the file;
  **Project Rules: Check Project** lists every place the project breaks a
  rule now.

## [0.16.0] - 2026-10-29

### Added

- **Migrations after a branch switch.** When the project opens and after a
  checkout, pull, merge or reset, a bar above the editor says which
  migrations on the branch haven't run — with **Run migrate** — and which the
  database has from another branch.

- **Failed jobs on their `handle()`.** A queued job, listener, notification
  or mail in the local database's `failed_jobs` table shows in red on the
  class that runs it, with the exception. `⌘.` retries it (`php artisan
  queue:retry`), hands it to the agent with its models and stacktrace, or
  dismisses it; the mark goes when the job leaves the table.

- **`env()` outside `config/`.** A call to `env('…')` in a controller,
  service, route file or template is underlined — it returns `null` once the
  config is cached — and `⌘.` reads it through `config()` instead: the key a
  config file already has for it, or a new entry in `config/services.php`,
  with the variable added to `.env.example` when it's missing there. The agent
  review flags the same call, and a config file reading a variable
  `.env.example` doesn't have.
- **Unstage a hunk.** A peek at a change that is already staged says so, with
  **Unstage** to take that hunk alone out of the index again — also as **Git:
  Unstage Change at Caret**.
- **Tests on save for views.** Saving a Blade template, a Livewire or Volt
  component's view or an Inertia page runs the tests of the controllers and
  components that render it, and the tests that name it (`assertViewIs`,
  `->component(…)`, `Volt::test(…)`).

### Fixed

- **Exceptions with a message over several lines.** A Postgres
  `QueryException` (`… at or near "x"` with `LINE 1:` under it) lost where it
  was thrown and most of its message; it is now read whole.
- **A workspace edit at the very end of a file** — after its last newline —
  was dropped instead of appended.
- **Go to File crashed on some queries.** Typing `ind` with a long migration
  path in the project panicked in a debug build (an overflow walking back the
  match) and could underline the wrong characters in a release one.

## [0.15.2] - 2026-10-28

### Added

- **Stage or revert a change from the keyboard.** **Git: Peek / Stage /
  Revert Change at Caret** in the command palette do what a click on the
  gutter's change bar does.
- **UI flow tests.** `cargo test -p e-app --test ui_flows -- --ignored` runs
  the real app through its everyday flows over the agent socket, and
  `ui_state` now reports the gutter's marks, line-end exceptions, the hunk
  peek and the last run of tests on save.

### Fixed

- **Staging a hunk in a file under a directory.** It went into the index at
  the repository's top (`Order.php` instead of `app/Models/Order.php`).

## [0.15.1] - 2026-10-28

### Added

- **Exceptions on the line that caused them.** An exception the running app
  logs to `storage/logs/laravel.log` shows on the first line of your own code
  it passed through — in red at the end of the line, in Problems and in the
  status bar, which takes you there. It stays with its line as you edit.
  `⌘.` hands it to the agent with its stacktrace, or dismisses it; saving the
  file clears it. Works with Grove,
  Herd, `artisan serve` and Sail.

## [0.15.0] - 2026-10-28

### Added

- **Run the affected tests on save.** With **Settings → Laravel → Run
  affected tests on save** on, saving a PHP file runs, in the background, the
  test files that use its class, are named after it or call its controller's
  routes — a test file runs itself. The gutter's marks update, and the status
  bar says how it went; click it for the output.
- **Stage or revert one hunk from the gutter.** Click a change bar or wedge to
  peek at that hunk: the lines as they were in the last commit, with
  **Stage** (that hunk alone into the index) and **Revert** (the lines back,
  as one undoable edit).

### Changed

- **Worktree sessions without Grove.** **⋯ → New session in a worktree** used
  to refuse a project Grove doesn't serve. Any git project now gets a plain
  git worktree under `~/.config/e/worktrees/`, with `.env` and an SQLite
  database copied over; Grove still gives a worktree its own site and
  database. The shelf lists and takes down both kinds.
- **Runtime lenses beyond `app/`.** A route's controller is found through the
  project's PSR-4 map, so modular and domain-driven apps (`Domain\`,
  `Modules\`) get their lenses too.

### Fixed

- **Change marks after a commit.** The gutter compared against the `HEAD` the
  file had when it was opened, so after a commit its lines stayed marked as
  changed. The marks now catch up when `HEAD` moves, wherever the commit was
  made.
- **Turn snapshots skip big untracked files.** A database dump or build
  artifact left in the tree was hashed into `.git/objects` before and after
  every agent turn. Untracked files over 10 MB now stay out of the snapshot.

## [0.14.1] - 2026-10-28

### Changed

- **Test results survive a restart.** The gutter's tick, cross and dash beside
  each test were gone the next time you opened the project. They are now kept
  per project and come back with it, until the next run replaces them.

### Fixed

- **Breakpoints follow their lines.** A breakpoint stayed on its line number
  while you edited, so adding a line above it left it on the wrong statement.
  It now moves with its line — through typing, pasting, undo and formatting —
  and goes away when its line is deleted. A running debug session gets the new
  lines too.
- **Undoing back to the saved text clears the unsaved mark.** A tab stayed
  marked as changed after you undid every edit, and closing it asked to save
  a file identical to the one on disk. The mark now goes as soon as the text
  matches what was last saved, and comes back on the next change.

## [0.14.0] - 2026-10-28

### Added

- **The gutter shows changes, breakpoints and test results.** Git's marks
  moved out of the text into the gutter, beside it: a bar for added and
  changed lines, and now a wedge where lines were removed. Breakpoints sit left
  of the line numbers; click there to set or clear one. Each test shows how it
  last ended — a tick, a cross, a dash for skipped — beside its declaration,
  kept across runs and following edits; click it to run that test again.
- **Click from the agent socket.** `{"method":"click","x":…,"y":…}` clicks in
  the editor's window, so a test can press buttons and gutter marks.
- **Press keys from the agent socket.** `{"method":"key","keys":["cmd+p","down",
  "enter"]}` presses keys in the editor's window, and `"text"` types; each is a
  real key event, through the keyboard layout and `e`'s key bindings. An agent
  or a test can now work palettes, inputs and shortcuts without Accessibility
  permission or System Events.

## [0.13.2] - 2026-10-27

### Fixed

- **The palettes follow the selection.** Arrowing past the last visible row in
  Go to File, the command palette, symbols and search, tasks, Artisan and
  Recent now scrolls that row into view, whole; the list stayed put before.

## [0.13.1] - 2026-10-27

### Fixed

- **Claude Code's tool cards in Cascade name the file or command.** Its
  adapter sends them after the call starts, and the cards stayed blank; paths
  in edits are shown relative to the project.
- **An agent that isn't signed in says how to sign in**, instead of a bare
  "Authentication required".

## [0.13.0] - 2026-10-27

### Added

- **Drive the editor from the agent socket.** `commands` and `command` run any
  named command; `code_actions` and `apply_code_action` work the `⌘.` menu;
  `dialog` confirms or cancels what is showing; `cascade` does what Cascade's
  controls do; `wait_idle` waits for Elyra's turn; and `ui_state` reads back
  what is on screen, notifications included. An agent — or a test — can now
  use the UI end to end, and see the result, without sending keystrokes.
- **Run Claude Code, Codex, Gemini CLI and other agents in Cascade.** Cascade
  speaks the Agent Client Protocol, so the `⋯` menu's **Agent** section runs
  Claude Code, Codex, Gemini CLI, GitHub Copilot, Cursor, OpenCode, Goose, Qwen
  Code or Kimi CLI — or any ACP agent, through `cascade_custom_command` — in the
  same panel as Elyra: transcript, tool cards, turn receipts with Review and
  Undo, worktree sessions and the context meter. When the agent asks before
  acting, its question is a card in the transcript with its own choices.

## [0.12.0] - 2026-10-27

### Fixed

- **The caret in an empty input sits before the placeholder**, where typing
  starts — in Cascade's composer and the SQL console — not after its text.
- **Tool cards in Cascade fit the panel**; they ran past its right edge.
- **A tool's result no longer shows twice in Cascade**, once in its card and
  again as if Elyra had said it.
- **Cascade follows the reply while Elyra works.** The transcript jumped back
  near the top whenever a reply or a tool's output grew: Floem's scroll takes a
  percentage and was given a fraction. Markdown preview's synced scroll had the
  same mistake.

### Added

- **Elyra in a worktree of its own.** **⋯ → New session in a worktree** in
  Cascade runs Elyra on a new branch beside your checkout, with its own `.env`,
  its own copy of the database and its own Grove site (`grove try`), so its
  migrations and edits stay off your files and your database. A line under the
  tab names the branch, with the way to its site, its code and back; turn
  receipts and the session review measure the worktree. Earlier ones are
  listed in the ⋯ menu, marked once merged, to continue or take down.

- **How full the context is, and what the session cost.** Beside the model
  in Cascade's composer: `42% context · $0.14`, amber past 70% and red past
  90%. A click compacts the context before the next task.

- **What each turn changed, with Undo.** When Elyra finishes a turn in
  Cascade, a card under the reply lists the files it changed with their line
  counts and any review flags. **Review** opens the session review on just
  that turn; **Undo** puts the turn's files back, leaving alone any changed
  again since or open with unsaved edits. The working tree is captured before
  and after the turn as git tree objects, without touching the index, HEAD or
  the stash.

- **Steer or queue while Elyra works.** In Cascade, Enter while Elyra runs
  steers the running work and ⌥Enter queues a message to run next; what
  waits is listed above the input, and a message joins the transcript where
  Elyra takes it up rather than where it was typed. A running tool's card
  shows its latest output as it arrives.

## [0.11.2] - 2026-10-27

### Fixed

- **Carrying a field through no longer offers a second migration.** Applied
  once and asked again, it proposed another migration for the same column,
  because the database lacks the column until the first one has run. A
  migration that adds the column now counts, with a note to run it. The
  preview names a new file before its long path, shows only what `up()` adds,
  and keeps its last line clear of the scrollbar.

## [0.11.1] - 2026-10-26

### Fixed

- **The macOS installer is notarized again.** Apple stopped notarizing for
  the team the DMG was signed with, and the release went on without it, so
  0.10.1's DMG made Gatekeeper warn. The DMG is now signed with Knut Horne's
  Developer ID and notarized on the Mac that cuts the release, and a release
  stops rather than ship one Apple turned down. 0.11.0's DMG was rebuilt this
  way.

## [0.11.0] - 2026-10-26

### Added

- **Carry a field through the stack.** `⌘.` on a form field — `form.phone` on
  an Inertia page, `name="phone"` in a Blade form, `wire:model="phone"` in a
  Livewire view — follows the form to its handler and previews every edit the
  field needs before writing any: the form's state (and its TypeScript
  interface), the validation rule in the FormRequest, `validate()` or
  Livewire `rules()`/`#[Validate]`, the model's `$fillable` and cast, and a
  migration when the live schema lacks the column. The kind of field comes
  from its name and starting value; steps already done are left alone.

- **Vue components coloured throughout.** `<script>` is JavaScript, or
  TypeScript with `lang="ts"`, `<style>` is CSS, and the template's `{{ }}`
  interpolations and directive values (`v-if`, `:class`, `@click`, `v-for`)
  are coloured as expressions, the directives as keywords. `<script>` and
  `<style>` blocks in Blade and HTML are coloured too. A bound `:class` is no
  longer read as Tailwind classes.

- **Semantic search remembers its embeddings.** They are kept in
  `~/.config/e/embeddings/` by chunk text, project and model, so opening a
  project again embeds only what changed rather than every chunk; a build that
  Ollama gave up on partway resumes where it stopped.

- **A test from a request.** 🧪 on a request in the Runtime panel (or `⌘.` on
  a runtime lens) writes the feature test that replays it — Pest or PHPUnit,
  as the project has it — and opens it: the route's models made with their
  factories and owned by the signed-in user, `actingAs` on the route's guard,
  the body with redacted secrets filled in, the status asserted, and with SQL
  capture on, the rows it wrote asserted for the values it sent. A Livewire
  update becomes `Livewire::test()->set()->call()`; a request that failed
  becomes a test that is red until it is fixed. `request_test` on the agent
  socket gives an agent the same test. Tests made from real captures pass in
  the projects they were made in.

- **Unchecked lookups (IDOR).** A controller method behind `auth` that
  turns a route parameter into a model someone owns — `Order $order`,
  `Order::findOrFail($id)` — with nothing checking it is this user's gets a
  warning on its line, a flag in session review when the change touches it,
  and `"unchecked"` on its route in `laravel_map`. Authorization, FormRequests
  that authorize, `can:`/role/signed middleware, scoping to the user, global
  scopes and the controller's own check helpers all count; run over 81 real
  projects it raised 11 warnings in 3.

- **What a migration will do, before it runs.** Open or save a pending
  migration, and the SQL `migrate --pretend` says it will run shows beside
  the line that produces it. Each statement is checked against the data in
  the local database: a `NOT NULL` column without a default on a table with
  rows, `->change()` to `NOT NULL` over NULLs or to a length values exceed,
  a unique index over duplicates, a foreign key rows break, a drop that
  takes data with it — marked on the line, with how many rows. On Postgres
  and SQLite, `⌘.` dry-runs `up()` and `down()` inside a transaction that is
  rolled back.

- **Runtime lenses.** The running app's latest request shows at the end of
  the line of the controller method that served it —
  `⚡ 42 ms · 14 queries · N+1 orders ×12 · 2m ago` — yellow for an N+1 or a
  slow request, red for a server error. `⌘.` on the line opens the request in
  the Runtime panel, or hands it to the agent to fix and measure with
  `verify_route`. Requests come from Grove's timeline (or Clockwork) and are
  matched to their route the way the router would.

- **`laravel_map` on the agent socket.** One request answers what an agent
  otherwise greps for over dozens of calls: the routes, the models with
  their live columns and relationships, Livewire components with their
  properties and actions, Inertia pages with what renders them and the
  props they get, views and Blade components. `include` and `filter` keep
  it small.
- **`verify_route` on the agent socket.** An agent replays a route before
  and after its change and gets the verdict from the same measurement as
  the verify panel and the ship gate: time, queries, N+1, status. The first
  measurement of a URL is the baseline; nothing is stashed.

### Fixed

- **Guest routes no longer count as authenticated.** `RedirectIfAuthenticated`
  — the `guest` middleware — has "auth" in its name, so the Laravel map
  showed 🔒 on guest routes and never warned that a guest write route was
  open.

- **A file the agent opened no longer crashes `e` on its next request.** A
  buffer opened over the agent socket — or from the Finder — had its
  signals owned by the effect that handled the request, so the next request
  disposed them and the next read of one panicked. Buffers are now created
  in the app's scope, and socket requests are handled there.
- **The agent sees what `e` found, not only what the language servers
  did.** `diagnostics`, `context` and `wait_diagnostics` left out `e`'s own
  findings: unknown columns, missing views and keys, PHPStan.

- **Tinker runs no longer overwrite each other.** The Tinker panel and the
  agent socket wrote the code to a temp file named after the process, so
  two runs at once could run each other's code; the code now goes in on
  stdin. A run that hangs is given up on after 60 seconds, and the
  "No entry for terminal type" lines some PHP builds print are dropped.
- **Grove's SQL capture no longer reads as "no queries".** With capture off,
  or when it caught only the connection's `use`/`SET NAMES` and none of the
  app's statements, the verify panel and the ship gate reported zero
  queries and no N+1 as if measured. They now say queries weren't visible.
- **Timing noise is no longer a verdict.** Two replays of an unchanged route
  differ by 10% easily, and a 5% margin called that improved or regressed.
  A change now has to be over 15% and 10 ms.
- **An Inertia page rendered without props no longer borrows another
  method's.** `Inertia::render('Dashboard')` took the props from the next
  array anywhere further down the controller.
- Replays running at the same time (request panel, verify, agent) no longer
  share a header file.
- **Different queries are no longer counted as one N+1.** Query shapes
  dropped quoted identifiers along with values, so `` select * from `orders`
  where `id` = 1 `` and the same against `users` grouped together — and
  Laravel quotes every identifier.

## [0.10.1] - 2026-10-10

### Fixed

- **`e .` no longer opens instances without end.** AppKit hands an app's
  launch arguments back to it as "open" requests, so each window received
  its own folder as a folder to open — in another instance, which got its
  folder back the same way. A window now ignores a request to open the
  project it already has, and launch arguments are no longer replayed at
  all. Since 0.9.23.
- **`e` from the terminal launches through the app bundle again.** Started
  through the `/usr/local/bin/e` link, `e` looked for its bundle beside the
  link instead of the app, so it never activated like an app or showed in
  the Dock, and **Install `e` command** run from there could link the
  command to itself.

## [0.10.0] - 2026-10-05

A release about trust and speed: `e` no longer loses unsaved work, typing is
several times cheaper on large files, and the Laravel features tell the truth
— a schema that follows migrations, every route, the right table inside a
closure — and reach Livewire 4, Volt and the string keys no language server
follows.

### Added

- **Livewire 4 single- and multi-file components, and Volt.** A Blade file
  whose `<?php … ?>` block holds `new class extends Component` —
  `⚡counter.blade.php`, a Volt page — is understood as a component:
  `wire:model` and `wire:click` complete from its properties and actions
  (from the buffer, unsaved edits included), go to definition finds a
  property's declaration, and renaming a property updates class and markup
  in one edit. Multi-file `⚡counter/counter.php` + `counter.blade.php` pairs
  too. `<livewire:…>` and `@livewire('…')` complete every component by the
  name Livewire uses — `pages::app.dashboard`, `billing.invoice` — and go to
  definition on one (or on `Route::livewire(…, 'name')`) opens it.
- **Find Usages and Rename for route names, views and translation keys.**
  On `route('users.show')`, `view('users.index')` or `__('auth.failed')`,
  Find Usages lists every use across PHP, Blade and (for routes) Ziggy's JS,
  with the declarations first: `->name('…')`, the view file, the key's line
  in each language. In a Blade view, it answers "who renders this view?".
  Rename rewrites them all through the usual preview, and moves the view's
  file. It refuses what it couldn't do completely: a route name built from
  a group's prefix, or a translation key moving to another file.
- **Blade variables know their model.** `{{ $user->` in a view completes
  the `users` columns when a controller renders it with
  `view('users.show', compact('user'))` and `$user` was type-hinted or
  loaded as one model — also through `['user' => …]`, `->with(…)`,
  `auth()->user()` — and a Livewire view gets its component's typed
  properties.
- **`make:*` from the Artisan palette opens what it made** — the model, and
  its migration, factory and so on when asked for — instead of leaving the
  output in a terminal tab. Other commands still run in a terminal.
- **Go to definition on a class-based `<x-…>` component** opens its class in
  `app/View/Components` when there is no anonymous Blade file.
- **Hot exit.** Unsaved edits to files are backed up with the session while you
  type and put back next launch, so quitting, restarting after an update, or a
  crash no longer loses them. If the file changed on disk while `e` was
  closed, the conflict banner comes up instead of the old edits being written
  over it.
- **Discarding a file's changes in Source Control asks first.** It can't be
  undone, and the button sits next to Stage.

### Fixed

- **Autosave no longer overwrites changes made outside `e`.** It used to write
  over a `git checkout`, Pint or an agent's edit that landed while a buffer had
  unsaved edits. It now leaves those files for the conflict banner, and every
  save checks the disk first rather than waiting for the next poll.
- **Save in the "Save changes?" dialog closes the tab only after the save.**
  With format on save, or Save As for an untitled tab, the tab used to close
  first and the edits were lost; a slow format could also save into whichever
  tab was active by then.
- **Saves are atomic.** Files are written to a temporary file and renamed into
  place, keeping permissions, symlinks and hard links, so a crash or a full
  disk mid-save can't leave a truncated file. The session and undo history are
  written the same way.
- **Failed saves are reported** (Save, autosave, Save As) instead of only being
  logged.
- **Saving keeps the file's encoding.** A UTF-8 BOM is written back, UTF-16
  stays UTF-16, and a file in a legacy encoding that can't hold a character
  you typed refuses to save rather than turning it into `&#…;`.
- **Binary files and files over 64 MB aren't opened as text.** Opening
  `database.sqlite` and typing one key used to be enough for autosave to
  corrupt it.
- **Git operations run in the background.** Push, pull, commit and status no
  longer freeze the window. A failure is reported with git's message, and a
  rejected commit keeps its message.
- **Pint formats in the background.** Saving a PHP file ran Pint on the UI
  thread; it now runs alongside, its result applied if the text didn't change
  meanwhile. A project with Pint is formatted by Pint alone — "nothing to
  change" no longer hands the file to the language server's own style.
- **Artisan and PHP scrapes give up after 30 seconds** instead of holding
  their worker for good when the app hangs booting (a database that doesn't
  answer).
- **Notifications and Move to Trash take any text and path.** A message with
  a backslash (every PHP namespace) failed to show; a path with a quote
  couldn't be trashed, and trashing blocked the window and ignored failure.
  The helpers they start are reaped instead of left as zombies.
- **Links open on Linux too** (pull requests, Markdown links, About), and
  Reveal in Finder opens the file manager there.
- **More file handles:** the open-file limit is raised at launch, so a
  Dock-launched `e` no longer runs out ("Too many open files") starting its
  language servers.
- **Smaller fixes:** an SSH tunnel that fails to come up is stopped rather
  than left holding its port, and a working one's error output is drained so
  it can't stall; the disk-change and Laravel-log polls no longer pile up
  threads on a slow disk; `crash.log` is trimmed; a config value with a
  multi-byte character at position 80 no longer panics the Laravel scrape.
- **The database schema follows migrations.** It was read once at startup, so
  after `migrate` new columns were missing from completion and the column
  lint flagged them. A local database is now checked every ten seconds and
  re-read when its `migrations` table changes — whether the migration ran
  from the Migrations panel, a terminal or Grove — and open PHP files are
  re-linted.
- **Route Search lists unnamed routes**, and the architecture map's
  "unprotected" warning and the review's route attribution count them: an
  unnamed `POST /webhooks/stripe` is exactly the route worth seeing. Routes
  inside `Route::prefix()` groups now open on their definition instead of
  the top of `routes/web.php`.
- **Validation rules are offered only where rules are written** — `rules()`,
  `$rules`, `validate()`, `Validator::make()`, `#[Validate]` — not after any
  `=> '` in a config file or a `create([...])` call.
- **Go to definition:**
  - On an event class it goes to the class, and to a listener only from where
    the event is dispatched (`event(new …)`, `…::dispatch(`).
  - A translation key opens on its line (nested keys and JSON files
    included), in the app's locale, instead of line 1 of whichever language
    came first.
  - `can('update', $post)` opens `PostPolicy::update`, not the first policy
    that has an `update` method.
- **Query-builder closures resolve to the right table.** In
  `User::whereHas('posts', fn ($q) => $q->where('title'))`, `title` was
  completed and linted against `users`; it is now `posts` (dotted relations
  followed), grouped `where(fn …)` stays on the outer table, and a closure
  that can't be resolved is left alone rather than checked against the wrong
  table.
- **Table names singularise consistently.** Three copies disagreed
  (`statuses` → `statuse` in one, `houses` → `hous` in another); there is
  now one.

### Changed

- **The Laravel intelligence is its own crate, `e-laravel`,** with no UI: its
  tests build and run without the GUI stack, and the corpus job checks it
  against real projects pinned to fixed commits.
- **A release is tagged only once CI has passed on its commit**
  (`scripts/release.sh` waits for it). CI jobs have time limits.

### Performance

- **The undo history stores edits, not copies of the file.** Each step used to
  hold the whole file — up to 500 of them — and the lot was rewritten to disk
  on the UI thread every 1.5 s while typing. Now only the current text is
  whole; histories on disk shrink accordingly (a 2.9 MB one became 58 KB),
  are written in the background, and are forgotten after two months without
  an edit. Existing histories are converted on load.
- **Moving the caret no longer re-lays out every visible line.** The matching-
  bracket highlight invalidated the whole layout cache on each caret move;
  it now does so only when the highlight changes.
- **Sticky scroll reads the lines it needs** instead of copying the file on
  every scroll frame, and updates only when the headers change.
- **Quick Open ranks once per keystroke** (it ranked the file list four times,
  and twice per arrow key), and text search waits for a pause in typing.
- **Smaller per-keystroke costs:** SQL completion no longer parses the file
  when no database schema is loaded, inlay hints aren't cloned per line, and
  the breadcrumb and unsaved marker don't re-render on every edit.
- **The window opens before the restored tabs are loaded.** Only the tab on
  screen (two, with the split) opens at launch; the rest follow one at a
  time once the window is up, in their saved order. Each used to be read,
  highlighted and diffed against git before the first frame. Opening any
  file no longer waits for `git show HEAD:` either: the change markers
  appear when it lands.
- **The file tree lists folders in the background and builds only the rows
  in view.** Every save re-read every expanded folder on the UI thread, and
  expanding `vendor/` built thousands of rows. A folder's icon now follows it
  opening and closing.
- **Blade views with many `{{ }}` type smoothly.** Each echo was a separate
  PHP parse on every keystroke — 34 ms for 600 echoes in a 16 KB view; the
  results are now kept per fragment, so a keystroke costs 2 ms.
- **The Markdown preview re-renders when the text changes and typing
  pauses**, not on every keystroke and caret move.
- **Smaller:** the merge-conflict bar no longer copies the file on every
  caret move, and Problems panel rows no longer show a stale message after
  the list changes beneath them.
- **Release builds use thin LTO; debug builds optimise dependencies**, so
  `scripts/run.sh` is no longer misleadingly slow.
- **Syntax highlighting is incremental** for PHP, Rust, Python, Go, C, JSON
  and CSS files up to 128 KB. The parse tree is kept between keystrokes and
  only the lines whose syntax changed are re-coloured, instead of parsing
  and colouring the whole file again (PHP was parsed twice). Typing a line
  into a Laravel controller went from 3.5 ms to 0.5 ms a keystroke at 18 KB,
  and from 13 ms to 1.9 ms at 70 KB — which also brings files between 64 and
  128 KB back from background highlighting to immediate colours. Colours are
  identical to before for code that parses; checked against the old
  highlighter on 41,000 files and thousands of random edits.

## [0.9.24] - 2026-09-27

### Changed

- **Dropping a folder or file on the window** goes through the same path as a
  Finder open (folder → project, file → editor). Also what kept the Linux
  build's lint green.

## [0.9.23] - 2026-09-27

### Added

- **A Markdown editor.** `⌘⇧M` now opens the preview *beside* the editor,
  live and scroll-synced, instead of over it; it renders tables, task lists,
  numbered lists, strikethrough, local images and clickable links (a URL in
  the browser, a relative `.md` in the editor), with selectable text and Copy
  on code blocks. Markdown files wrap at the editor width. Writing: Enter
  continues lists, tasks and quotes (numbers count on; an empty item ends the
  list), `⌘B`/`⌘I` toggle bold/italic on the selection, `⌘K` makes a link
  (from the clipboard's URL when it has one), `⌘⇧X` toggles a task box.

### Fixed

- **Opening a file from the Finder said "e cannot open files in the
  “Markdown” format".** macOS hands Finder, Dock and `open -a e` documents to
  the app as an event, not an argument, and nothing received it. `e` now
  does: a file opens in the editor, a folder as the project, including the
  one that launched the app.

## [0.9.22] - 2026-09-26

### Added

- **Themes.** Besides `e`'s own Dark and Light: **Tokyo Night**, **Darcula**,
  **Material** (Oceanic), **Nord** and **Palenight**, picked from cards in
  **Settings → Appearance → Theme**. A theme is a whole palette — UI chrome,
  editor background, gutter, cursor, selection and current line, the syntax
  colours, and the error/warning/success colours every panel uses — and the
  window re-themes at once. Saved as `theme` in `config.json`; `F8` switches
  between the dark theme in use and Light. The Light theme's code colours are
  now a light palette (they were the dark one's), and its terminal is light.

### Fixed

- **Tab names vanished while the terminal was open.** With the terminal and
  problems panels open the editor column overflowed and the tab strip was
  squeezed to two thirds of its height, clipping the names away. It no longer
  shrinks.

- **Choose the code font.** **Settings → Editor → Font** lists the fonts
  programmers use — JetBrains Mono, Fira Code, Cascadia Code, Source Code Pro,
  IBM Plex Mono, Hack, Inconsolata, Monaco, Menlo, SF Mono, Consolas, Ubuntu
  Mono, Roboto Mono, DejaVu Sans Mono, Courier New and more — with the ones
  installed selectable and the rest greyed, plus *System monospace* and
  *Other…* for any installed family, and a preview line. The choice applies to
  the editor, the terminal and code in every panel, live, and is `font_family`
  in `config.json`.

- **JetBrains Mono ships with `e`** (SIL Open Font License) and is the default
  code font, so code looks the same on every machine. *System monospace* brings
  back the platform font (Menlo on macOS).

## [0.9.21] - 2026-09-17

### Added

- **Elyra Cascade.** Elyra as a chat panel instead of the terminal, drawn the
  way Devin Local and Windsurf's Cascade draw theirs: a session tab with **＋**
  new session, **◷** this project's earlier sessions (pick one to resume it,
  conversation redrawn), a **⋯** menu and **✕**; an empty state that says
  *Describe your task to Elyra*; the streaming transcript; and a composer card
  with **＋** to attach the active file, the selection or all open files,
  **Code / Ask** mode, a **model chip** listing every model Elyra offers by
  provider with the thinking level, and **↑** send / **■** stop. The model,
  thinking level and mode are remembered. **Settings → Agents → Elyra
  Cascade**, the palette's *Agent: Elyra Cascade on/off*, or the ⋯ menu switch
  between it and the terminal panel; other agents keep the terminal.

- **API keys in Settings.** **Settings → Agents** takes a key for Anthropic,
  OpenAI, Gemini and Grok (xAI). Keys go into the macOS Keychain (elsewhere a
  0600 file), never `config.json`, show masked once saved, and are handed to
  Elyra as its environment variables when Cascade starts it.

### Changed

- The `native_agent` setting is now `cascade` (the old key is still read), and
  the "Native Elyra chat (experimental)" toggle is "Elyra Cascade".

## [0.9.20] - 2026-09-05

### Fixed

- **Started from the Dock, every tool was "not installed".** A GUI launch
  inherits launchd's PATH, not the shell's, so php (Grove's `~/.grove/bin`),
  intelephense (`~/.npm-global/bin`) and laravel-lsp (Composer's `vendor/bin`)
  weren't found: the status bar offered to install servers that were there,
  and `⌘⇧A` said *No Artisan commands*. `e` now asks the login shell for its
  PATH at startup and adopts it. When `php artisan list` does fail, the
  palette says why.

- **New Eloquent Model is `⌘⇧N`** (was `⌘⌥N` in 0.9.19). `⌘⌥N` never
  reached the app on the machine it was reported from — something system-wide
  claims it — while `⌘⇧N` does, and it pairs with `⌘N` (new file).

- **`⌘⇧,` and `⌘⌥N` did nothing.** Two causes. Shortcuts matched only the
  character the key produced — `;` (Norwegian) or `<` (US) for ⇧, — so a chord
  that matches nothing by character is now matched by the physical key, and
  every binding works on every layout. And ⌥N, ⌥E, ⌥U and ⌥I are dead keys on
  macOS: with ⌘ held they started an accent composition and the key event never
  reached the editor, which also silenced `⌘⌥E` (related files), `⌘⌥U` (undo
  tree) and `⌘⌥I` (runtime insight). IME is now off while ⌘ is down, so those
  chords arrive as keys. `E_DEBUG_KEYS=1` logs each chord and what it resolved
  to.

## [0.9.19] - 2026-09-05

### Added

- **The Laravel menu.** `⌘⇧,` opens the command palette filtered to
  `Laravel: ` — code generation, Artisan, route search, the Eloquent helper,
  migrations, the maps and panels in one list, as in Laravel Idea.

- **New Eloquent Model (`⌘⌥N`).** A spec in an editor panel — fields with
  types, `?` for nullable and defaults, `foreignId Customer` for a foreign key
  plus `belongsTo`, relations, options (`id timestamps softDeletes fillable`)
  and `generate:` — with a live preview of the files it implies. `⌘↵` writes
  them all: the model with `$fillable`, `casts()` and relation methods, the
  migration, a factory with fakes from the column types and names, a seeder,
  Store/Update form requests with rules from the fields, a resource controller
  (and/or an API controller returning the JSON resource), the resource and the
  policy. Existing files are left alone; the language servers learn about the
  new ones at once.

- **New Pivot Table.** The same panel with `pivot: Post Tag`: one migration
  with both foreign keys, a composite primary key and timestamps.

- **New Class…** opens the Artisan palette on `make:` — every generator the
  app and its packages declare, with Artisan's usage line as the argument hint.

- **Route Search (`⌘⇧R`).** Every route with method, URI, name and action;
  filter as you type, Enter opens the controller action or the routes-file
  line for a closure.

- **Find Unused Views.** Lists the Blade views nothing references — `view()`,
  Blade directives, `Route::view()`, mailables, layouts, `'view' =>` entries
  and `<x-…>` tags all count; Livewire components, error pages and vendor
  views are skipped as resolved by convention.

- **New Eloquent Model from Database Table** is in the command palette (it was
  only an intention before).

## [0.9.18] - 2026-09-05

### Fixed

- **"Couldn't check for updates … status: 403".** The updater asked the GitHub
  API, whose 60 unauthenticated calls an hour per address a day of restarts
  uses up. The version now comes from the `releases/latest` redirect and the
  notes from `CHANGELOG.md` at the tag, neither rationed; the download uses the
  release's own URL and is verified against the published `.sha256`. The API
  remains only as a fallback, and hitting its limit is reported as such.

- **Installing a language server is a palette command.** *Laravel: Install
  Intelephense* and *Laravel: Install Laravel language server* (`⌘⇧P`) run the
  install and start the server when it appears; if it is installed but down,
  they start it. In a Laravel project the status bar shows a missing PHP server
  before any PHP file is open, and the "not installed" notice names the command.

- **`exit` in the integrated terminal closes the tab** instead of leaving a
  dead prompt. A session whose shell has exited (`exit`, Ctrl-D, a finished
  command) is closed on the next terminal tick; the last one closes the panel.

## [0.9.17] - 2026-09-05

### Fixed

- **Intelephense indexes files up to 5 MB.** Its 1 MB default skipped Composer's
  class map and the model helper Laravel Idea writes to `vendor/_laravel_ide/`
  ("over the maximum file size"). Servers now receive per-server settings over
  `workspace/configuration`, and Intelephense's raise the limit.

- **`e .` no longer holds the terminal, and closing the terminal no longer
  closes `e`.** The command launches the editor detached — through
  LaunchServices when run from the app bundle, else in its own process group —
  and returns at once. What used to print in the terminal (which language
  server started, what couldn't be found) now goes to `~/.config/e/e.log`;
  `e --foreground .` keeps the old behaviour for reading it live.

## [0.9.16] - 2026-09-05

### Changed

- **Run the test at the caret.** `⌘⌥⇧T` runs just the Pest `it()`/`test()`
  or PHPUnit `test_`/`#[Test]` the caret is in, through the TDD panel with
  jump-to-failure; the next run is the whole suite.

- **Missing views and translation keys can be fixed from the picker.** The
  lints' diagnostics carry a code, and the code-action picker offers *Create
  resources/views/…blade.php* (opened once created) and *Add `key` to
  lang/<locale>/file.php* (the file is created when missing).

- **Livewire actions and component names complete.** `wire:click="…"` and the
  other event attributes offer the class's action methods; `<livewire:…>` and
  `@livewire('…')` offer component names from `app/Livewire`.

- **The Eloquent helper types `Model::factory()`** as the model's factory class
  when `database/factories` has one, so factory states complete too.

- **Promote to FormRequest.** With the caret in an inline `validate([…])`, the
  code-action picker creates the FormRequest class from the rules, replaces the
  call with `validated()`, retypes the parameter and adds the import.

- **Notifications on Linux.** `notify-send` carries them; elsewhere than macOS
  and Linux they go to stderr.

- **A Migrations panel.** *Laravel: Migrations* lists every migration with its
  batch and status from `migrate:status`; ▶ Migrate runs what's pending (behind
  a Grove snapshot when it can), ↶ rolls the last batch back, and a click opens
  the migration's file.

- **Agents can wait for diagnostics.** `wait_diagnostics` on the editor socket
  reloads the file the agent wrote (or opens it), waits for every running
  language server to publish again, and answers with the problems — the write →
  check → fix loop without the agent guessing how long to sleep.

## [0.9.15] - 2026-09-05

### Changed

- **The Runtime panel reads Grove, and needs nothing installed in the app.**
  With Grove serving the project, requests come from Grove's own timeline (it
  is the proxy), each one expandable into its causal chain — the SQL it issued
  with `grove sql-capture` on (a toggle in the panel header), the mail it sent,
  and the matching error-log entries. ✨ hands the agent Grove's `explain`
  bundle: the request with credentials redacted, its queries and mail, and the
  stacktrace from `laravel.log`. Clockwork remains the source when Grove isn't
  around.

- **The app URL comes from Grove.** Replay and the Runtime panel used
  `https://<folder>.test`, which was wrong for a site without HTTPS and for a
  folder named differently from its site. Grove's real hostname and scheme are
  used when it serves the project; the setting still overrides.

- **Grove tasks in the task palette.** `grove: dev start` / `stop`, and for a
  MySQL or PostgreSQL project `artisan: migrate (snapshot first)`, which takes
  a `grove db snapshot` before migrating so a bad migration is one restore from
  undone.

- **Verify the fix works without Clockwork.** When the app doesn't expose
  Clockwork, the baseline and re-measure take their query lists from Grove's
  causal chain for the replayed request (with SQL capture on).

- **Grove's mail-catcher and webhook hub, in the editor.** *Grove: Mail
  Catcher* lists what the app sent and shows a message's text; *Grove:
  Webhooks* lists captured deliveries and re-delivers one to your handler on
  the app's own URL. Both hand their selection to the agent.

- **Laravel project data refreshes itself.** Routes, views, config, `.env`
  and translations were scraped once and reloaded only by hand, so a new route
  was "not found" until you remembered *Refresh Project Data*. Saving one of
  those files in `e` reloads at once; a change from outside (`make:controller`,
  `git checkout`) is picked up within a couple of seconds by a fingerprint of
  the files involved. One scrape runs at a time.

- **Missing views, routes and translation keys are underlined as you type.**
  `view('orders.missing')`, `@include` and `@extends` of a view that doesn't
  exist, `route('nope')`, `route('users.show')` without the `{user}` it needs,
  and `__('auth.nope')` with no such key in `lang/` get squiggles from the
  project data `e` already has — checks Intelephense can't make. `.env` shows
  which keys `.env.example` declares and it doesn't set. Off while the official
  Laravel language server runs, which reports the same.

- **Packages teach `e` their string arguments through `ide.json`.** The file
  the Laravel ecosystem already writes for PhpStorm's Laravel Idea is read from
  the project root and every installed package: its `completions` bind route
  names, views, config keys, translation keys, env variables, Blade components,
  validation rules, gates, Inertia pages or a package's own list of strings to
  a function, method or constructor argument. One file per package, instead of
  one feature per package.

- **Laravel refactorings as code actions.** Next to the servers' quick fixes:
  a validation string to an array, a `'Controller@method'` string to
  `[Controller::class, 'method']`, `{{ }}` ↔ `{!! !!}` in Blade, and a
  `scopeActive()` method to a `#[Scope] active()` attribute with its import.
  They show even when no language server runs.

- **An Artisan palette.** `⌘⇧A` lists every command the app declares, `make:`
  first; pick one, type its arguments against the usage line as a hint, and it
  runs in a terminal tab.

- **Eloquent helper code.** *Laravel: Generate Eloquent Helper* writes
  `_ide_helper_models.php` from the live schema and the models' relationships
  and scopes, so Intelephense completes and type-checks `$user->posts`,
  `$order->total` and `User::active()` everywhere. Kept current on schema
  reload once it exists; the servers are told about it at once.

- **`exists:` and `unique:` complete tables and columns** from the live
  schema, in rule strings and in `Rule::exists()` / `Rule::unique()`.

- **Blade component attributes complete** from the component's `@props` or
  class constructor; `@include`, `@extends`, `@each` and `@component` get view
  completion, hover and go to definition like `view()`.

- **Controller actions complete in routes**: `[UserController::class, '`
  offers the controller's public methods.

## [0.9.14] - 2026-09-05

### Changed

- **A missing language server tells you how to install it.** Opening a Blade file
  without `laravel/lsp` printed `could not start laravel-lsp (No such file or
  directory (os error 2))` — an errno for something that is not an error and has a
  one-line fix. It now says which binary is missing, that the Laravel server is
  optional, and the command that installs it, as a notification as well as on
  stderr, so you see it without having launched `e` from a terminal. Once per
  server per session, not once per file. A server that is installed but fails for
  some other reason still reports the real failure.

- **Squiggles, completions and renames land on the right column in Norwegian
  text.** The editor counts columns in UTF-8 bytes; language servers count them
  in UTF-16 units. Nothing converted between the two, so on any line with an
  `æ`, `ø`, `å` or an emoji before the caret, diagnostics were drawn a few
  characters to the right, completion was asked at the wrong spot, and rename
  and formatting wrote at the wrong offset. Every position now crosses the
  boundary through a converter that knows the line's text — open documents from
  the editor's own copy, other files from disk. Servers that can count in
  UTF-8 (rust-analyzer, clangd) are asked to and skip the conversion.

- **Files under `Økonomi/` or `#2 rapport/` get diagnostics.** `file://` URIs
  escaped only spaces, and un-escaped only spaces, so a path with a non-ASCII or
  reserved character was spelled differently by us and by the server, and the
  server's diagnostics never matched the buffer. URIs are now percent-encoded
  properly both ways, and every URI a server sends back is normalised to the
  editor's spelling before it is used as a key.

- **A slow server can't overwrite a newer completion list.** Each request gets
  a generation; a result for an older one is dropped. Closing the popup, or
  typing past it, also invalidates whatever is still in flight.

- **Completing a class from another namespace adds its `use` statement.** The
  server's `additionalTextEdits` — which Intelephense attaches only on
  `completionItem/resolve` — were ignored, as was its `textEdit` range. Both are
  honoured: the item is resolved with the server that offered it, the import
  lands a moment later, and the caret stays on the text you were typing.

- **Servers can talk back.** `workspace/applyEdit` is applied (open buffers
  through the editor, other files on disk), so code actions that run a server
  command work; `window/showMessage` becomes a notification, so "license
  invalid" or "project too large" is no longer silent; `workspace/workspaceFolders`
  is answered; unknown requests get a proper error instead of `null`.

- **A crashed language server comes back, and the status bar says how it is.**
  A server that died was left in place, failing every request for the rest of
  the session. It is now restarted and handed every open document again, up to
  three times, then left down with a notification. The status bar shows each
  server for the active file — running, indexing (with the server's own
  progress), not installed, or crashed — and a click starts what's down. A
  server that isn't installed is installed by that click: its install command
  runs in a terminal tab, and it starts the moment the binary appears on
  `PATH`, with no restart. A server installed by other means while `e` runs is
  picked up on the next file open.

- **Opening the first PHP file no longer freezes the window.** Starting a
  language server waited for its `initialize` reply on the UI thread — up to
  thirty seconds, in series for Intelephense and then laravel-lsp. The handshake
  now runs in the background: opening a file returns at once, edits made while
  the server starts are folded into the document it is handed when it comes up,
  and requests made meanwhile wait for it within their own timeout. In a Laravel
  project both servers start as soon as the project opens, so they are usually
  ready before the first file is. The status bar shows `intelephense …` until
  then.

- **A keystroke sends the server the bytes that changed, not the file.** Every
  edit re-sent the whole document to every server, written to the pipe on the
  UI thread under a lock — so a server slow to read a file larger than the pipe
  buffer stalled typing. Servers that support incremental sync (all the usual
  ones) now get a single range edit computed against the client's mirror of the
  document; the rest still get the full text. All writes go through a writer
  thread, so the editor never waits on a server's stdin.

- **Several servers are asked at once.** Completion, hover and code actions
  asked Intelephense and laravel-lsp one after the other, so the wait was the
  sum of both; it is now the slower of the two. Hover still prefers the general
  PHP server's answer where it has one.

- **A request you have typed past is cancelled.** Completion, hover, signature
  help, inlay hints, symbols and workspace search send `$/cancelRequest` for
  the previous request of the same kind when a new one goes out, and its waiting
  thread is released immediately instead of holding on for up to five seconds.

- **Formatting runs off the UI thread**, including format-on-save, which now
  writes the file once the server's edits are in. If the text changes while the
  server is formatting, the stale result is dropped instead of applied.

- **Closing a window doesn't wait for language servers.** Shutting a server down
  slept on the UI thread for a third of a second per server; the shutdown
  sequence is now sent and a background thread makes sure the process is gone.
  Reading the two characters before the caret to decide whether to complete no
  longer copies the whole document twice per keystroke either.

- **The query-builder lint waits for you to stop typing.** With a live database
  schema, every keystroke in a PHP file re-scanned the whole file for
  `where('column')` calls and, for each one, read the model's class file from
  disk to find its table — on the UI thread. It now runs 300 ms after the last
  edit, on a background thread, and a run the text has moved past is dropped.
  Its squiggles are placed in the editor's own byte columns, so they line up on
  lines with non-ASCII text.

- **Completion's buffer scan runs with the language server, not before it.**
  Collecting the buffer's words and looking up Eloquent columns (another read
  of the model file) happened on the UI thread before the server was even
  asked; both now run on the request thread. The database schema is shared
  behind an `Arc` instead of being copied on every completion, hover and lint.

## [0.9.13] - 2026-08-14

### Changed

- **`⌘P` is one search dialog with tabs.** Files, Symbols, Actions and Text —
  Files by default. `Tab` cycles, `⇧Tab` goes back, or click. Finding a file, a
  symbol, a command and a line of text used to be four overlays behind four
  shortcuts, which meant deciding what you wanted before you started typing.

- **Move a class, and everything that points at it.** *Refactor: Move Class…*
  takes the active file's fully-qualified name, asks for a new one, and shows
  what it would do before doing it: where the file goes, and every other file
  whose `use` or fully-qualified reference changes. PSR-4 decides the
  destination, so `App\Domain\Order` lands in `app/Domain/Order.php` — and a
  namespace with no PSR-4 mapping is refused rather than written somewhere
  Composer will never autoload.

  Matching is whole-name: moving `App\Models\Order` leaves
  `App\Models\OrderItem` alone, and `Legacy\App\Models\Order` is a different
  class. Aliased imports keep their alias, and a leading `\` is preserved.
  Renaming the class in the same move updates its declaration and self-references
  too, without touching a method that happens to share the name.

- **Rename asks the language server, and shows you what it will do.** `F2`
  replaced whole-word matches in the active buffer and wrote them straight in —
  so it renamed inside strings and comments, missed every other file, and gave
  you no way to check before it happened.

  It now asks the language server, which knows which occurrences are the symbol
  and sees the whole workspace, then lists every site as it reads now and as it
  will read. Nothing is written until you confirm. Open buffers are changed
  through the document, so the rename is undoable; the rest are written to disk.

  Where there is no language server, or it declines the rename, the old textual
  behaviour is still there as the fallback.

## [0.9.12] - 2026-08-13

### Added

- **Test failures you can click.** Running the suite reported an exit code and
  left you to find the failure by eye. Where the runner can write JUnit XML —
  `php artisan test`, Pest, PHPUnit, Vitest — the TDD panel (`⌘⇧T`) now lists
  each failure with its first assertion line, and clicking one opens the file at
  the failing line. The toolbar shows `12 passed · 2 failed · 1 skipped`, since
  "the suite failed" and "two of ninety tests failed" are different news.

  Runners that can't produce a report are run exactly as before, with the plain
  output. Nothing is passed a flag it doesn't take.
- **Pint and PHPStan.** The two tools a modern Laravel project's CI enforces,
  which the editor previously knew nothing about. Both are picked up from
  `vendor/bin`, so a project that doesn't use them is unaffected.

  Pint becomes the formatter for PHP where the project ships it, taking
  precedence over the language server — a Laravel project's formatting is
  whatever Pint says it is, and letting Intelephense format to its own taste
  only produces a diff for Pint to undo. `pint.json` is respected.

  PHPStan runs on save over the saved file, and its findings show up as warnings
  next to the language server's, each carrying the rule identifier
  (`variable.undefined`) as its code. It needs a `phpstan.neon`, since that is
  what sets the level and paths. When PHPStan itself fails — a broken config, a
  missing path — the error is reported rather than swallowed, because a run that
  never looked at your code must not read as a clean one.

### Fixed

- **Step debugging now works when PHP runs in a container.** The Xdebug launch
  config sent an empty `pathMappings`, so the adapter had no way to turn the
  `/var/www/html/...` paths Xdebug reports into files on disk — breakpoints
  simply never bound, with no error to explain why. Debugging worked for a native
  `php artisan serve` and not at all under Laravel Sail, which is how a large
  share of Laravel projects run.

  `e` now reads the project's `docker-compose.yml` and maps the bind mount of the
  project root, so a stock Sail setup needs no configuration. Named volumes and
  unrelated mounts are ignored, and `E_PHP_PATH_MAPPINGS` takes a JSON object for
  setups that can't be inferred. A project without a compose file gets no
  mapping, exactly as before.

## [0.9.11] - 2026-08-13

### Added

- **Pull requests can carry measurement instead of description.** The session
  review knew *what* changed and the runtime capture knew what a request
  *costs*; nothing joined them. **Measure routes**, in the ship gate next to
  *Run tests*, works out which routes the changeset actually reaches, replays
  each one with the change and again with your working tree stashed, and puts
  the result in the pull-request body:

  | Route | Status | Time | Queries | N+1 | Verdict |
  | --- | ---: | ---: | ---: | --- | --- |
  | `GET /orders` | 200 | 340 → 95 ms | 42 → 4 | **removed** | improved |
  | `GET /reports` | 200 → 500 | 90 → 5 ms | 4 → 0 | no | **broke** |
  | `PATCH /orders/{order}` | — | — | — | — | not replayed: would write |

  An N+1 you introduced, a route that started failing, and a regression are
  called out as plainly as a win.

  **Attribution is conservative on purpose.** A route is claimed only when a
  controller it dispatches to changed, or when a routes file changed *and* the
  diff mentions that route — editing `routes/web.php` does not make every route
  in the app suspect. Every claim carries the reason it was made, and changed
  files that trace to no route are counted under the table rather than dropped:
  *measured 3 routes* means something different when forty files went untraced.

  **What it will not pretend to know.** Write routes and routes needing URL
  parameters are listed but never replayed — firing a `PATCH` at your app would
  change data, and guessing a parameter would measure a 404 and call it
  evidence. Without Clockwork the query and N+1 columns read *not visible*
  rather than zero, because "we could not see" and "there were none" are
  different claims. Where the changeset carries a migration, the section says so
  outright: stashing restores code but not your database, so the baseline ran
  old code against the new schema.

  **Your uncommitted work** is stashed and restored around the baseline. If the
  restore fails `e` says so and tells you the work is in `git stash`; a clean
  tree is no longer mistaken for lost work. Each pass also waits out PHP's
  opcache, which serves the previous bytecode for a couple of seconds after a
  file changes — without that the baseline silently measures the code that was
  just stashed away, and a change that removed a 25-query N+1 reports as
  `4 → 4 queries, regressed`.

## [0.9.10] - 2026-08-12

### Changed

- **Large files no longer freeze while you type.** Every keystroke re-parsed the
  whole document with tree-sitter and re-diffed it against `HEAD`, synchronously
  on the UI thread. Files over 64 KB now do that work on a worker thread,
  debounced, keeping the previous colours on screen until the new ones land — a
  brief lag instead of a stall. Below 64 KB nothing changes; it stays inline so
  colours never trail the caret.

  The threshold is where it is because the work cannot be made cheap enough to
  keep inline: of the 112 ms a 188 KB Rust file costs, the tree-sitter parse
  alone is 45 ms and the highlight query most of the rest. `cargo test -p e-core
  --test highlight_cost -- --ignored` reproduces the measurements.

### Fixed

- **Typing could abort the editor and lose unsaved work.** A selection whose
  offsets outlived the text they were measured against — after a reload from
  disk, an agent edit or an undo-tree jump — reached the rope's CRDT engine as a
  malformed delta and tripped an assertion. So did two selections in one edit
  call that overlapped each other. Both fire inside a callback that cannot
  unwind, so the process **aborted** rather than panicking, taking unsaved
  changes with it. This was not theoretical; it is in `~/.config/e/crash.log`,
  reached from ordinary keystrokes.

  Edit regions are now clamped to the buffer, and a region overlapping one
  already applied is dropped. Both paths are reproduced and pinned by tests in
  the vendored fork, including a 2000-case sweep of degenerate selections.

- **Syntax highlighting cost grew with the square of the file.** Merging the
  overlay spans (inline SQL in PHP, Tailwind classes in Blade/HTML/Vue) over the
  base grammar's rescanned the overlay list from the front for every base span,
  making it O(base × overlay) — so a PHP file four times the size cost eight
  times as much. The merge now seeks to the first overlay that can apply.
  Measured per keystroke: 312 KB of PHP **2368 ms → 778 ms**, 118 KB of Blade
  **330 ms → 81 ms**, 78 KB of PHP **288 ms → 190 ms**.

- **Workspace Replace All could rewrite your dependencies.** The walker behind
  `⌘⇧F` skipped only dot-entries, `target` and `node_modules`, so a Laravel
  `vendor/`, `storage/` or `public/build/` was fair game — Replace All would
  edit Composer packages and build output. Search and replace now honour
  `.gitignore`, the global gitignore and `.git/info/exclude`. A `vendor/` you
  actually track (like this repo's vendored Floem) stays searchable.
- **Search and Replace All disagreed about what matched.** Search matched
  case-insensitively and reported only the *first* hit per line; replace matched
  case-sensitively and rewrote *every* occurrence. So the list you were shown
  and the edit you got were different sets, and the "replaced in N files" count
  quietly undercounted. Both now run through one walker and one matcher, and the
  results list shows every occurrence. A new **Aa** toggle in the search picker
  governs both at once.
- **Replace All now shows what it will do before it does it** — how many
  matches, in how many files, which files, under which case setting — and writes
  nothing until you confirm. It previously wrote straight to disk with no
  preview and no undo.
- Workspace search hit positions are derived from the original text rather than
  a lowercased copy, so the caret lands correctly on lines whose byte length
  changes under case folding.
- The search query is matched literally, so `$user->name()` finds that text
  instead of being interpreted as a pattern.
- **`~/.config/e` no longer fills up with dead sockets.** Every editor process
  created an `agent-<pid>.sock` for the agent workspace sync and only ever
  removed its own on startup, so one file accumulated per launch, forever (186
  of them on the machine this was found on). Stale sockets are now swept at
  startup. Liveness is decided by whether anything answers on the socket rather
  than by whether the pid is still around, since pids get recycled; sockets
  younger than 30 seconds are left alone so a starting editor can't be caught
  mid-bind.

### Security

- **The agent sync socket was reachable by any local process.** It was named
  `agent-<pid>.sock` in a world-listable `~/.config/e`, with no authentication —
  so anything running on the machine could find it by globbing and call `run`
  (arbitrary shell) or `tinker` (arbitrary PHP). The socket name now carries 96
  bits of randomness, the directory is `0700` and the socket `0600`, and the path
  reaches agents only through `$E_EDITOR_SOCK`. Knowing that the editor is
  running is no longer enough to drive it.

  `run` and `tinker` still execute without a per-call prompt: the autonomous
  test-fix-rerun loop is built on them, and the fix was authenticating the
  channel rather than interrupting a designed workflow. The limits of that are
  now written down in
  [docs/agent-sync.md](docs/agent-sync.md#who-can-talk-to-the-socket), which
  previously claimed "nothing is exposed".

- **Database passwords are no longer kept in a world-readable file.** Passwords,
  SSH passwords and SSH key passphrases were serialised in plaintext into
  `~/.config/e/databases.json`, which was created with the process umask — 0644
  in practice, so any account on the machine could read them. They now go to the
  OS credential store (macOS Keychain; Secret Service on Linux), keyed by a
  stable per-connection id so renaming a connection doesn't orphan its entry.
  `databases.json` keeps only the non-secret fields and is written `0600`; an
  existing file is tightened as soon as `e` reads it, not just when it next
  writes. Where no credential store is reachable, secrets stay in the (0600)
  file and `e` says so. Connections saved by earlier versions keep working and
  migrate on the next save.

  Building on Linux now needs `libdbus-1-dev` — see
  [docs/installation.md](docs/installation.md#linux-build-dependencies).

## [0.9.9] - 2026-08-01

### Added

- **The official Laravel language server.** In a Laravel project, `e` now runs
  [`laravel/lsp`](https://github.com/laravel/lsp) **alongside** Intelephense and
  merges their answers — Intelephense for general PHP, `laravel/lsp` for
  framework awareness: routes, views, translations, config, environment
  variables, assets/Mix, middleware, Inertia, Livewire, auth/policies, container
  bindings and validation rules, with completions, hovers, **diagnostics** (an
  unknown route or missing view is now a squiggle) and **quick fixes**.
  **Blade files get a language server for the first time.**

  Install it once with `composer global require laravel/lsp`. If it isn't
  installed nothing breaks — you keep `e`'s built-in Laravel intelligence. The
  new `laravel_lsp` setting (on by default, restart to apply) switches between
  the two.
- **Multiple language servers per language.** The LSP client can now run several
  servers for one file and combine them: document sync goes to all of them,
  completions and code actions are merged, hover and go-to-definition take the
  first answer, and formatting/rename stay with the primary server.

### Fixed

- **Diagnostics could be silently dropped.** The bridge from the LSP reader
  threads kept only the last message per frame, so diagnostics published close
  together could go missing until the next edit. They now travel through a
  drained queue. (This would have become systematic with two servers publishing
  for the same file.)

## [0.9.8] - 2026-07-28

### Added

Session review (`⌘⌥V`) grew from “read the diff” into the whole path from an
agent's changes to a shipped pull request.

- **Automated review flags.** `e` inspects the diff itself and flags what agents
  tend to leave behind — debug statements (`dd(`, `console.log(`), hardcoded
  secrets, interpolated raw SQL, destructive migration steps, `.env` value
  changes, **deleted authorization checks**, `eval`/`shell_exec`/`unsafe {`,
  skipped or focused tests, weakened safety checks (`rejectUnauthorized: false`,
  `chmod 777`), removed tests and large one-sided deletions, plus `TODO`s and
  blocking `sleep(`s. Findings appear as a coloured dot per file and a list above
  the diff, each with **Ask** to send it straight to the agent. Matching is
  call-aware, so `add(` isn't mistaken for `dd(`.
- **Ship gate.** A verdict bar — **Ready** (all reviewed, tests green, no flags),
  **Notes** (loose ends) or **Needs attention** (failing tests or danger flags) —
  with the reasons spelled out, and **Run tests** to fill in the missing piece.
- **Commit & PR.** Ship the reviewed changeset without leaving the editor: it
  creates a branch derived from what changed, commits in **logical groups in
  dependency order** (`chore(deps)` → `feat(db)` → `chore(config)` →
  `feat(routes)` → `feat(auth)` → `feat` → `test` → `docs` → `ci`) with
  Conventional Commits subjects, pushes, and opens a pull request via `gh` whose
  description carries the summary, the grouped file list and the review evidence
  (files reviewed, test result, flag counts).
- **New sync-socket method `review_summary`** — the agent can hand back its own
  write-up of the session, which becomes the pull-request description.

## [0.9.7] - 2026-07-28

### Added

- **Agent session review** (`⌘⌥V`, or *Review: Session Changes*). After an agent
  changes a pile of files, review the whole changeset **locally** instead of
  pushing and reviewing on GitHub:
  - **Risk-ranked file list** — migrations, `.env`, config, routes, auth and
    dependency manifests surface first; lockfiles, tests and docs sink to the
    bottom. Each file shows a reason badge, `A/M/D/R`, and `+N −M`.
  - **Sign-off flow** with a progress counter (`12/50 reviewed`) and
    **Reviewed →** to tick a file and jump to the next one that needs attention.
  - **Per-file actions** — **Open** (jumps to the first changed line), **Ask why**
    (asks the agent to explain *that* file's change), and **Revert** (deletes the
    file if the session created it, otherwise restores it from `HEAD`).
  - **Summarize** asks the agent to describe the whole changeset and flag
    anything risky.

  The session boundary is a git checkpoint taken when the agent starts. With no
  session recorded it reviews **everything uncommitted**, so it works just as well
  when the agent ran in an external terminal.

## [0.9.6] - 2026-07-24

### Added

- **Selectable terminal & agent output.** Drag across output in the agent panel
  or the integrated terminal to select it, and copy with `⌘C`. A plain click
  still focuses the panel for typing — click again to resume after selecting.
  (Powered by the vendored Floem fork's selectable `rich_text`.)
- **Click-to-open file paths.** A `path`, `path:line` or `path:line:col`
  reference in agent/terminal output is now clickable and opens that file at the
  line in the editor.
- **Send selection to the agent** (`⌘⌥S`, or *Agent: Send Selection to Agent*
  in the command palette). Types a one-line reference to your current file and
  selected lines into the agent — without submitting — so you can add your
  question and let it read the exact spot.
- **“Editor integration” setting** (Settings → Agents, on by default) gates the
  click-to-open and send-selection features.

## [0.9.5] - 2026-07-24

### Added

- **“Verify the fix” loop in the Runtime panel.** Click the ✓ on a captured
  request to take a **baseline** measurement (it checkpoints your working tree,
  replays the request, and records time / query count / N+1). Apply a fix
  (edit code or ask the agent), hit **Measure again**, and get a before/after
  **verdict** — Improved / No change / Regressed / Broke — then **Keep** the change
  or **Discard** it (which reverts to the checkpoint). Backed by the pure,
  unit-tested `e-verify` metrics + `e_core::git` checkpoint/restore.
- **Selectable markdown.** The `.md` reading preview is now selectable — drag
  across headings, bold, inline code and links and copy (`⌘C`) with the
  formatting intact. This is powered by our vendored Floem fork (below), which
  adds text selection to rich text.

### Changed

- **The agent panel (⌘L) uses the terminal by default for every agent,
  including Elyra.** The native RPC-rendered chat panel from 0.9.0 wasn't
  interactive enough on the current text/input views, so every agent now runs in
  the terminal panel out of the box. The native panel is still available as an
  experimental, opt-in toggle — **Settings → Agents → “Native Elyra chat”** (off
  by default).
- **The agent panel opens wider** — `⌘L` now starts at 600px (still resizable
  from 300–900px).
- **Vendored the Floem UI toolkit** into `vendor/floem`. `e` now builds against
  its own copy of Floem instead of a pinned git revision, so we can extend the
  editor/text/input views ourselves (starting with selectable rich text) rather
  than being limited by upstream. See `vendor/floem/FORK.md`.

## [0.9.4] - 2026-07-23

### Fixed

- **“Check for updates” no longer reports “up to date” when the check actually
  failed.** A failed request (e.g. GitHub's unauthenticated rate limit, 60/hr)
  was silently treated as “no update”; it now shows a distinct *Couldn't check
  for updates* notice with a Retry. The silent startup check is also throttled to
  once every 6 hours so frequent restarts don't exhaust the rate limit (a manual
  check always runs).

## [0.9.3] - 2026-07-23

### Added

- **Recent projects on the welcome screen.** The empty-state screen now lists
  your recently-opened projects (most-recent-first) — click one to open it — so a
  fresh launch from the Dock has somewhere to go, Zed-style.

### Changed

- **The agent transcript is now selectable.** You can drag-select and copy
  (`⌘C`) any text in an assistant reply. Block structure (heading sizes, code
  boxes with a Copy button, list bullets) is preserved; inline emphasis within a
  paragraph is rendered as plain text, since floem's selectable text is
  single-style. User messages and reasoning are selectable too.

## [0.9.2] - 2026-07-23

### Fixed

- **Native agent panel did nothing when launched from Finder/Dock.** The agent
  is now started through your login shell (`$SHELL -lc`), so the full `PATH`
  (nvm/npm, Grove's `node`, etc.) is available — a bundled `.app` inherits only a
  minimal `PATH`, so `elyra` (and the `node` its shebang needs) couldn't be found
  by a direct spawn, and prompts silently went nowhere. Your message is now also
  shown immediately, and a clear error appears in the panel if the agent can't be
  started.

## [0.9.1] - 2026-07-19

### Fixed

- **Unsaved “untitled” tabs are no longer lost on quit.** Scratch buffers with
  content are now saved in the workspace session (and backed up periodically
  while you type) and recreated as untitled tabs the next time you open the
  project — no more losing notes because you closed the window without saving.
- **macOS: the app now fully quits when you close the window** — the process and
  its Dock icon no longer linger (floem defaults to *don't exit on close* on
  macOS; `e` is single-window, so it exits).

## [0.9.0] - 2026-07-19

### Added

- **Native agent chat panel (`⌘L`).** Elyra now runs headless over its structured
  RPC protocol (`elyra --mode rpc`) and the conversation is rendered with native
  views instead of the agent's terminal UI inside a PTY — removing the per-frame
  ANSI re-parse that made the panel feel laggy. It brings:
  - **Streaming replies** rendered as formatted **markdown** — headings, lists,
    inline code, fenced code blocks and links, with comfortable line-height.
  - **Tool-call cards** showing the tool, a one-line argument summary, status
    (running / done / error) and a compact result preview.
  - A **multi-line composer** that word-wraps and **auto-grows** with your text
    (up to ~7 lines, then scrolls); **Enter** sends, **Shift+Enter** inserts a
    newline. It is focused automatically when the panel opens.
  - A real **Stop** button (abort), **steering** while the agent is running, and
    **New Chat**.
  - **Copy** buttons on fenced code blocks and under each assistant message.
  - Other agents (Claude Code, Codex) keep the terminal panel. Toggle the native
    panel with the `native_agent` setting (default on).
- **`e-agent` crate** — a small, fully-tested RPC client (a lenient JSONL
  protocol decoder plus a reducer that folds the event stream into a renderable
  conversation) that powers the native panel.
- **Crash logging.** Unhandled panics are appended to `~/.config/e/crash.log`
  (message, location and backtrace) so GUI-only crashes can be diagnosed.

## [0.8.3] - 2026-07-08

### Fixed

- **macOS: “cannot open files in the ‘folder’ format”.** The app bundle now
  declares that it accepts folders, so opening a folder via *Open With → e* (or
  dropping one on the icon) no longer errors. Opening folders from the CLI
  (`e <folder>`) and with `⌘O` already worked.

## [0.8.2] - 2026-07-07

### Added

- **EditorConfig support.** `.editorconfig` is honoured per file: indent size /
  tab width, and `trim_trailing_whitespace` / `insert_final_newline` on save
  (overriding the global On-Save settings). Full glob matching (`*`, `**`, `?`,
  `{…}`) with root-stop and nearest-wins resolution.
- **Compare files.** *Compare Active File With…* (command palette) shows a line
  diff between the current file and any file you pick.
- **Code actions / refactor.** `⌘.` requests LSP code actions (quick fixes,
  extract variable/method, …) at the cursor or selection and applies the chosen
  one — where the language server supports it.

## [0.8.1] - 2026-07-06

### Added

- **Column editing.** `⌥⌘↑` / `⌥⌘↓` add a caret one line above / below at the
  same column, growing a vertical multi-cursor — the keyboard form of column
  selection. Also available from the command palette.

## [0.8.0] - 2026-07-04

A major expansion of the database tools — the full “PhpStorm-parity and beyond”
PRD, phases 1–5. The Database panel (⌘3) is now a complete daily driver.

### SQL console (phase 1)

- **Real editor** with SQL syntax highlighting, **schema-aware completion**
  (tables/columns/keywords), and a draggable resize handle.
- **Multi-statement runs**: `⌘↵` runs the selection or the statement under the
  cursor, `⌘⇧↵` (or Run) runs everything; each statement gets its own
  **result tab** (pinnable).
- **Query history** persisted per project (searchable; click to reload).
- **Named parameters**: `:param` placeholders prompt for values (remembered).
- **Cancellable** runs; duration + row counts shown per run.

### Safe editing (phase 2)

- **Transactional editing**: cell edits and row deletes stage as pending (amber
  cells, red rows) with a **Submit** (one transaction, via a confirmation
  dialog) / **Revert** bar.
- **Environment labels** (local / staging / production) with colour, on each
  connection and the active result.
- **Destructive-statement** and **non-local write** confirmation dialogs.
- **Pagination** with total count + jump-to-page; **value viewer** with JSON
  pretty-printing; explicit NULL handling.

### Data in/out (phase 3)

- **Export** results as CSV / JSON / SQL inserts; **copy** as TSV / Markdown.
- **CSV import** into a table (header mapping, one transaction).
- **Views** in the object tree; **search** the tree.

### Power tools (phase 4)

- **EXPLAIN** findings banner + **EXPLAIN a query straight from the Runtime
  panel**; agent-suggested index migrations.
- **Generate/Copy DDL**; **related rows** via reverse foreign keys; **seed rows**
  through an Eloquent factory.

### Beyond parity (phase 5)

- **Database snapshots** (SQLite copy / mysqldump / pg_dump), local only.
- **Session undo-log** of writes (with generated reverse statements).
- **Schema relationships (ERD)** view; **search a value across all tables**;
  **row counts** in the tree; **generate a migration scaffold** from Structure.

## [0.7.7] - 2026-07-04

### Added

- **SQL console is now a real editor.** The database panel's query box is a
  syntax-highlighted SQL editor (multi-line, monospace) instead of a plain text
  input, and it's **resizable** — drag the handle below it for more room.
- **Schema-aware completion in the console.** As you type SQL, table and column
  names (from the connected database) and keywords are suggested; ⌘↵ runs the
  console. Reuses the inline-SQL engine.

## [0.7.6] - 2026-07-03

### Added

- **Cell value viewer.** Single-click a cell in the data grid to dock a read-only
  inspector at the bottom of the panel showing the full value — JSON objects and
  arrays are pretty-printed. Double-click still edits. (PhpStorm-style.)

### Fixed

- **Laravel settings tab overflowed the dialog.** The content pane sized itself to
  its widest row, pushing toggles and the App URL field off the right edge with a
  horizontal scrollbar; the pane is now pinned to the dialog width.

## [0.7.5] - 2026-07-03

### Fixed

- **Keyboard navigation in the completion popup didn't work.** Up/Down to move
  the selection and Enter/Tab to accept were silently ignored, so completions
  (Flux UI, Livewire, Laravel, LSP, …) could only be taken with the mouse. The
  handler was registered through the editor builder's `.pre_command()`, which
  only attaches to a plain `TextDocument`; because the editor uses a custom
  document wrapper for inlay hints and ghost text, the registration was dropped
  on the floor. It's now registered directly on the backing document, so the
  arrow keys and Enter/Tab drive the popup again — fingers stay on the keyboard.

## [0.7.4] - 2026-07-03

### Added

- **Click to accept a completion.** Completion suggestions can now be inserted
  with the mouse — click a row to select and apply it (previously only Enter/Tab
  worked). Combined with the 0.7.3 crash fix, accepting a suggestion (including
  Flux UI / Livewire / framework completions) now works reliably.

## [0.7.3] - 2026-07-03

### Fixed

- **Crash when editing (pressing Enter, etc.).** Recording an edit into the undo
  tree held a mutable borrow while bumping the revision counter, whose effect
  synchronously re-read the same undo tree — a double borrow that aborted the app
  (“e quit unexpectedly”). The borrow is now released before the update.

## [0.7.2] - 2026-07-03

### Fixed

- **Command palette showed stale results.** The results list keyed its rows on
  position alone, so as you typed, floem reused the view at each slot and left
  the previous labels in place (e.g. typing “che” listed unrelated commands and
  hid “Check for Updates”). Rows are now keyed on the command identity, so the
  list rebuilds correctly as the filter narrows.

### Added

- **Delete rows & foreign-key hopping.** The cell edit dialog now has a **Delete
  row** action (honouring the read-only guard and requiring a primary key) and a
  **Follow FK →** action that jumps to the referenced table filtered to the
  linked value. Backed by new tested `e-db` primitives `insert_row`,
  `delete_row` (with an empty-predicate guard so it can never wipe a table),
  `fk_target` and `rows_where`.
- **Column filters.** **Filter to value** in the cell dialog restricts the data
  view to rows matching that cell (`WHERE col = value` / `IS NULL`), composing
  with sort and pagination. An active filter shows as a chip in the toolbar —
  click it to clear.
- **Insert rows.** A **+ Row** button on the data toolbar opens a dialog with one
  field per column (each with a NULL toggle). Blank, non-NULL columns are omitted
  so database defaults / auto-increment apply. Honours the read-only guard.

## [0.7.1] - 2026-07-03

### Added

- **EXPLAIN + agent index suggestions.** With the cursor in a SQL string,
  **Explain SQL Under Cursor** (`⌥⌘⏎`) runs the engine's EXPLAIN, shows the plan
  in the result panel, and flags full table scans / missing indexes. **Suggest
  Index for SQL Under Cursor** then hands the query + findings to the AI agent,
  which proposes a Laravel migration adding the index — EXPLAIN → diagnosis →
  ready-made migration in one flow (MySQL, PostgreSQL, SQLite).
- **Index view.** The Structure tab now lists a table's indexes (name, unique vs
  plain, and the columns each covers) below its columns — for MySQL, PostgreSQL
  and SQLite. Useful for spotting missing indexes behind slow queries.
- **Database write protection.** Connections that look like production (SSH
  tunnels, non-local hosts, or names containing prod/production/live) default to
  **read-only**, and cell edits to a read-only connection are blocked with a
  warning — guarding against accidental writes to a real server over an SSH
  tunnel. A lock badge (🔒/🔓) on each connection shows and toggles the state.


- **Inline SQL intelligence.** Raw SQL inside PHP (`DB::select("…")`,
  `->whereRaw('…')`, migrations' `DB::statement("…")`, …) is no longer a dead
  string:
  - **Syntax highlighting** via the tree-sitter SQL grammar (detected from the
    PHP parse tree; double- and single-quoted; plain strings untouched).
  - **Schema-aware completion** — typing inside the SQL string suggests table
    names after `FROM`/`JOIN`/`UPDATE`/`INTO` and column names elsewhere, from
    the live database schema cache.
  - **Run the query under the cursor** with `⌘⏎` (or “Database: Run SQL Under
    Cursor”): executes it against a connected database and shows the results in
    the DB result panel.

  Highlighting + schema validation + one-key execution in the same editor —
  without a separate database tool.

### Fixed

- **Command palette (`⌘⇧P`) now actually filters as you type.** The real cause
  wasn't just a stale query (0.7.0) — its query/selection lived on `AppState`
  (a different reactive scope), so the `text_input` and the results list didn't
  stay in sync and the list stayed on the unfiltered set. The palette now uses
  view-local signals like the file finder, so typing filters live.

## [0.7.0] - 2026-07-03

### Fixed

- **Command palette (`⌘⇧P`) felt unresponsive.** It didn't clear the previous
  query on open, so new keystrokes appended to a stale search (e.g. `che`
  became `<old>che`) and matched nothing. It now starts fresh every time —
  typing filters immediately.

### Changed

- **Reopen the last project.** Launching `e` with no path (double-click, Dock,
  bare `e`) now reopens the project you last had open instead of the current
  directory.

### Added

- **Inline AI completion (“ghost text”).** After a short idle in a code file, `e`
  asks a local [Ollama](https://ollama.com) code model (fill-in-the-middle) for
  a one-line continuation and shows it as grey text at the cursor; `Tab` accepts
  it, typing or `Esc` dismisses it. Entirely local and **opt-in** — enable it in
  Settings → Editor (`ai_completion`), with the model set via `E_COMPLETION_MODEL`
  (default `qwen2.5-coder`). Requests are debounced and never block the editor;
  nothing runs unless it's enabled and Ollama is reachable.

## [0.6.9] - 2026-07-03

### Added

- **Linux releases.** Each release now publishes Linux binaries
  (`e-x86_64-unknown-linux-gnu.tar.gz` and `e-aarch64-unknown-linux-gnu.tar.gz`)
  alongside the macOS builds, so the in-app auto-updater works on Linux too. A
  Linux build+test job was added to CI to catch platform breakage early. See
  [installation](docs/installation.md#linux-build-dependencies) for the system
  libraries needed.

## [0.6.8] - 2026-07-03

### Fixed

- **Silent write failures are now surfaced.** A failed disk write during a
  Livewire property rename or an applied agent edit (full/read-only disk) used
  to report success anyway — risking a class and its view drifting out of sync.
  Writes now notify on failure and only report success when the change landed;
  agent edits reply `ok: false` instead of claiming success.
- **Database lock hardening.** A poisoned connection mutex in `e-db` (a thread
  panicking while holding the lock) no longer crashes the whole editor — the
  guard is recovered and the query returns normally or errors cleanly.

### Changed

- Modal overlay panels are registered as one `(open-signal, view)` list, so the
  "is anything open?" guard is derived automatically. Adding a panel is a single
  line and can no longer desync the two lists — the bug class behind the
  0.6.5/0.6.6 unclickable-window regressions.

### Internal

- Split the `state.rs` god-module: cohesive feature clusters now live in their
  own files (`runtime.rs`, `db_state.rs`, `terminal_state.rs`, `laravel_state.rs`,
  `completion_state.rs`, `navigation.rs`, `tdd_state.rs`), each extending
  `AppState` from its own module. Pure moves, no behaviour change; `state.rs` is
  down **~2,245 lines (6,599 → 4,354, −34%)**, leaving mostly irreducible core
  state (the constructor, buffers, LSP, save/format, diagnostics, cursor, tabs).
  A new `AppState::spawn_bg` helper centralises the background-work + UI-marshal
  boilerplate.
- A CI “Parser corpus” job runs the heuristic parsers (routes/views, Eloquent
  relationship + event graphs, Livewire/Inertia props) over real Laravel
  projects (laravel, pingcrm, livewire, laravel-permission), asserting “no
  panic, sane counts” — catching wild-PHP edge cases the happy-path unit tests
  miss.

- **macOS: "e cannot open files of this type".** Opening a file via Finder
  ("Open With → e", double-click, or the Dock) no longer fails — the app bundle
  now declares `e` as a text editor for *all* file types, so `.sql`, `.env`,
  `.log` and anything else are accepted. Files already opened fine by dragging
  onto the window, via `⌘O`, or `e <file>` from the CLI; this removes the OS
  rejection for the Finder path. (Rebuild the app / install the next release;
  macOS may take a moment to refresh its file associations.)

## [0.6.7] - 2026-07-03

### Added

- **`e-dap` crate** — a synchronous Debug Adapter Protocol client (sibling to
  `e-lsp`, same architecture: protocol client in its own crate, background
  reader thread, id-correlated blocking requests). Reuses the identical
  `Content-Length` stdio framing but dispatches on DAP's `request`/`response`/
  `event` shape, correlates responses by `request_seq`, delivers adapter events
  to a handler, and answers reverse requests. Typed helpers cover the full
  step-debugging flow: `initialize`, `launch`/`attach`, `setBreakpoints`,
  `configurationDone`, step controls, `threads`/`stackTrace`/`scopes`/
  `variables`, and `evaluate`. This is the editor half of native debugging;
  paired with Grove's `grove debug on`, PHP/Xdebug works, and JS (`js-debug`) /
  Rust (`codelldb`) come nearly free since the client is adapter-agnostic.
- **Debug panel + step-debugging in the UI.** A new Debug overlay shows session
  status, execution controls (start/continue, step over/into/out, stop), the
  live call stack (click a frame to jump to source), current-frame variables,
  and all breakpoints. Breakpoints show as a red dot in the editor margin, and
  the line execution is paused on is highlighted; stopping auto-jumps to it.
  Keybindings: F5 start/continue, F9 toggle breakpoint on
  the caret line, F10 step over, F11 step into, ⇧F11 step out; all also in the
  command palette (“Debug: …”). The adapter (`vscode-php-debug`) is launched over
  Grove's bundled Node automatically (discovered from Grove's `node-builds.json`,
  falling back to `node` on PATH); the adapter path is auto-detected from
  installed VS Code/Cursor extensions or `E_PHP_DEBUG_ADAPTER`. Pair with
  `grove debug on` and step-debugging PHP works end to end.
- **Multi-language debugging.** `e-dap` now speaks DAP over TCP as well as stdio,
  so beyond PHP (Xdebug) the debugger also drives JavaScript/TypeScript via
  `vscode-js-debug` and Rust/C/C++ via `codelldb` (both DAP servers). The
  adapter is chosen from the active file's language and auto-discovered from
  installed VS Code/Cursor extensions (overridable via `E_JS_DEBUG_ADAPTER`,
  `E_CODELLDB`, `E_DEBUG_PROGRAM`).
- Alt-click in the editor toggles a breakpoint on the clicked line (Floem's
  built-in gutter isn't clickable), and breakpoints set before a file is opened
  now appear when it opens.
- **Settings: Enable Xdebug** (Settings → Laravel, `xdebug` in `config.json`) —
  toggling it runs `grove debug on`/`off` so you can start step-debugging without
  the terminal. On startup the toggle is synced from Grove's real state
  (`grove debug status`). Degrades gracefully when Grove isn't installed.

### Fixed

- Debugging is fully opt-in and never affects the editor when Grove/Xdebug or a
  DAP adapter aren't installed: the adapter is now launched entirely off the UI
  thread, so a missing or slow adapter (including the TCP connect for JS/Rust)
  can't freeze the editor, and missing tools report a clear status instead.

## [0.6.6] - 2026-07-02

### Fixed

- The file explorer and editor were unclickable: an overlay group wrapper
  introduced in 0.6.5 covered the whole window and swallowed every click. It now
  only covers the window when one of its panels is open.
- `⌘P` now finds hidden files (`.env`, `.gitignore`, …); they were excluded from
  the file index.

## [0.6.5] - 2026-07-02

### Added

- **Query-builder completion**: column names inside `where()`, `orderBy()`,
  `select()`, `pluck()`, `value()`, `groupBy()`, … and relationship names inside
  `with()`, `load()`, `whereHas()`, resolved from the model/table and the live
  schema. Unknown columns are flagged inline (`Column emial not found in table
  users`) — something PhpStorm can't do without the database.
- **Related files** (`⌘⌥E`): jump between the model, migration(s), factory,
  seeder, controller, policy, request, resource, and test for the same resource.
- **Validation intelligence**: completion for rule names in `validate([…])` /
  FormRequest `rules()`, plus a command to generate rules from a table's live
  schema (nullability, string lengths, types).
- **Gates & policies**: completion and go-to-definition for abilities in
  `can()`, `authorize()`, `@can`, and `Gate::allows()` → the policy method.
- **Generate model from table**: builds an Eloquent model from the live schema —
  fillable, casts, and relationships inferred from the actual foreign keys.
- **Event dispatch graph** (`⌘⌥G`): events → listeners (from `$listen`,
  `Event::listen`, and auto-discovered `handle()` types), with `F12` on a
  dispatched event jumping to a listener.

### Changed

- The file explorer now shows hidden files (`.env`, `.gitignore`, `.github`, …).
  Only `.git`, `node_modules`, and `target` are hidden.

## [0.6.4] - 2026-07-02

### Added

- **Inertia awareness.** `Inertia::render('Users/Index')` now resolves like
  `view()`: go-to-definition and completion reach the page component under
  `resources/js/Pages`, and the architecture map goes route → controller → page
  component instead of stopping at the controller.
- **Props contract** (`⌘⌥C`): reconciles a page component with the controller
  that renders it — infers TypeScript types from the render call (`User::paginate()`
  → `User[]`, fields from the live schema), flags props sent but unused and props
  used but never sent, and generates TypeScript interfaces expanded from the
  real database schema. Also reconciles `useForm` fields against the matching
  FormRequest's validation rules.
- **Ziggy route intelligence on the JS side**: `route('name')` in
  JS/TS/Vue/Svelte gets completion, hover, and go-to-definition from the same
  Laravel route table the PHP side uses.
- **Shared props**: `HandleInertiaRequests::share()` is parsed so
  `$page.props.auth.user` and friends complete everywhere.
- **Inertia-aware request replay**: the replay renders an Inertia response as an
  explorable props tree (with the component name, click to open) instead of raw
  HTML.
- **Livewire refactoring**: `wire:model` completes from the component class's
  public properties, `⌘⌥J` switches between the view and class, `F12` on a
  property jumps to its declaration, and renaming a property (`F2`) updates both
  the class and every `wire:` reference in the view.
- **Runtime insight** (`⌘⌥I`): a continuous Telescope-style panel that captures
  every request against the dev app via Clockwork — queries with N+1 warnings,
  cache hits/misses, mails, and events — with "Explain with agent" one click
  away. No Telescope or Debugbar needed.

## [0.6.3] - 2026-07-02

### Added

- Eloquent relationship graph (`⌘⌥R`): parses `hasMany`/`belongsTo`/
  `belongsToMany`/`morph*` from your models and cross-checks them against the
  live database's foreign keys — flagging relations that exist in code but have
  no backing FK. Together with the schema diff it shows code, migrations, and the
  actual database in one picture.
- Security lens on the architecture map (`⌘⌥M`): each route shows its middleware
  and a 🔒 / ⚠ badge; state-changing routes with no authentication are flagged,
  and one click asks the agent to suggest protection.
- Generate a Pest test from a request replay: the 🧪 button writes a feature test
  with the path, status, and assertions derived from the actual response, ready
  for the `⌘⇧T` "fix to green" loop.

## [0.6.2] - 2026-07-02

### Changed

- Redesigned the settings dialog (`⌘,`) into a two-pane layout: a category
  sidebar plus a search box that filters settings across every category, with
  hairline row dividers, per-row "restart" badges, and an "Open config.json"
  footer link. Close with `Esc` or the ✕.
- The command palette (`⌘⇧P`) now uses fuzzy, ranked matching instead of a plain
  substring filter — typing `up` surfaces "Check for Updates" and "Move Line Up"
  first, and the selection resets to the best match as you type.

## [0.6.1] - 2026-07-02

### Added

- Semantic search (⌘⌥K): a "describe what you're looking for" mode that ranks
  project locations by meaning. Runs locally — uses a local Ollama embedding
  model when available, with a lexical fallback otherwise.
- Visual undo tree (⌘⌥U): a branching history that preserves edits a linear undo
  would discard, with click-to-jump time travel persisted across sessions.

### Changed

- Release builds are now signed with a Developer ID and notarized by Apple, so
  the DMG opens without Gatekeeper warnings. CI signs automatically when the
  signing secrets are configured (see docs/installation.md).
- Added the missing ⌘3 (Toggle database) shortcut to the welcome screen.

## [0.6.0] - 2026-07-02

### Added

- Schema diff (command palette): compares migrations against the live database
  and flags columns present in one but not the other.
- Eloquent completion from the live database schema: typing `$model->` suggests
  the real table columns (inferred model → table), merged with the language
  server.
- Live `laravel.log` panel (⌘⌥L): tails the log with coloured levels, clickable
  stack frames, and a "Fix with AI" action.
- Request-replay from the architecture map (⌘⌥M): a ▶ button on GET routes hits
  the running app (Grove `https://<folder>.test` by default, configurable via the
  App URL setting) and shows the response plus the SQL queries it ran (via
  Clockwork) with N+1 detection and "Explain with agent".
- Autonomous TDD panel (⌘⇧T): run the test suite with pass/fail status, and a
  "Fix to green" loop where failures are sent to the agent, its proposed edits
  are reviewed, and tests re-run automatically until green (with an iteration
  cap and Stop).
- Agent `propose_edit`: agents propose a new file version and you review it
  hunk-by-hunk (accept/reject each change) before applying — no blind writes.
- Agent timeline (⌘⌥A): an audit log of everything the agent does over the
  socket, and a 🤖 marker in the status bar showing where the agent is looking.

## [0.5.1] - 2026-07-01

### Changed

- The welcome screen shows a minimalist, transparent app glyph instead of the
  boxed icon.
- The Settings dialog (⌘,) has consistent row spacing and a darker backdrop.
- The macOS "About e" menu-bar panel now shows the app icon, version, tagline
  and links (matching the ⌘⇧P About box's content).

## [0.5.0] - 2026-07-01

### Added

- Agent co-op over the sync socket: `lsp_definition`/`lsp_references`/`lsp_hover`/
  `lsp_symbols` (reuse the running language server), `db_schema` (read the
  connected database's schema without exposing credentials), `db_query`
  (agent-proposed queries run only after you approve them in a consent dialog),
  `run` and `tinker` (execute commands/PHP and capture the output — the basis
  for autonomous TDD).
- "Explain with agent" on failed database queries, and a "Fix with AI agent"
  action on problems, both prompt the agent panel directly.
- Laravel Tinker scratchpad (⌘⌥T): run PHP against the app and see the output;
  "Tinker: Run Selection" evaluates the current selection.
- Laravel architecture map (⌘⌥M): an interactive route → controller → view flow
  with clickable cards that jump to the code.

### Changed

- The app icon now appears in the About dialog and the welcome screen, and the
  bundle icon was refreshed.

## [0.4.9] - 2026-06-29

### Added

- AI Agent Workspace Sync: the editor exposes a local socket (`$E_EDITOR_SOCK`)
  so a CLI agent can read editor context (current file, cursor, selection,
  diagnostics) and drive the editor (open a file at a line, focus a panel,
  notify). See docs/agent-sync.md.

## [0.4.8] - 2026-06-29

### Added

- Terminal scrollback (5000 lines): scroll up with the mouse wheel to review
  earlier output; the view stays anchored while output streams and snaps back to
  the bottom when you type.
- Terminal background colours (SGR 40–47/100–107 and 256/true-colour) — `git
  diff`, coloured errors and search tools keep their highlighting.

### Changed

- SSH passwords are no longer written to disk: the askpass helper reads the
  secret from an environment variable that only lives in memory.
- External-change file polling runs off the UI thread, so the editor never stalls
  on slow or network filesystems.
- External reloads honour the file's detected encoding (UTF-16/Windows-1252).

### Fixed

- Language servers now shut down gracefully (shutdown + exit) and their stderr is
  logged instead of discarded, making LSP issues diagnosable.

## [0.4.7] - 2026-06-29

### Added

- The terminal panel (⌘T) is now drag-resizable in height — drag the handle
  along its top edge.

### Fixed

- The agent panel (⌘L) could not find CLI agents installed via nvm
  (`command not found`) when the app was launched from Finder; agents now run
  through an interactive login shell so `.zshrc`/`.bashrc` PATH is available.

## [0.4.6] - 2026-06-29

### Added

- Source Control: a ✨ button suggests a Conventional Commits message
  (type, scope and changed files) generated from your staged changes.

### Changed

- Project links now point to elyracode.com (About dialog, README docs link and
  Cargo metadata).

## [0.4.5] - 2026-06-28

### Added

- Tailwind CSS highlighting inside `class="…"` attributes (Blade, HTML, Vue):
  utility classes, variant prefixes (`sm:`, `dark:`, `hover:`) and arbitrary
  values (`w-[680px]`) are coloured distinctly.

## [0.4.4] - 2026-06-28

### Changed

- Blade syntax highlighting now colours Blade directives, `{{ }}`/`{!! !!}`
  expressions, `{{-- comments --}}` and the embedded PHP inside `@php` blocks and
  echoes — in addition to HTML, attributes and Tailwind classes.

## [0.4.3] - 2026-06-28

### Changed

- The `⌘P` file finder now uses ranked fuzzy matching (file-name and short-path
  matches rank highest, e.g. `wbp` finds `welcome.blade.php`) and builds its
  index in the background, so it opens instantly even on very large folders.

## [0.4.2] - 2026-06-28

### Added

- Emmet abbreviation expansion (Tab) in HTML, Blade, Vue, Svelte and PHP:
  tags, classes, ids, attributes, text, nesting, grouping, multiplication and
  `$` numbering.

### Fixed

- `⌘W` / `Esc` now close the database results overlay (and the cell-edit popup).

## [0.4.1] - 2026-06-28

### Added

- Database: inline cell editing (double-click a cell in a table with a primary
  key), saved queries (per project), ClickHouse support (HTTP interface), and SSH
  tunnels for remote databases.

### Changed

- New application icon.

## [0.4.0] - 2026-06-28

### Added

- Database panel (⌘3): browse and query MySQL/MariaDB, PostgreSQL and SQLite
  databases. Connect from the project's `.env` or manually (with a Test button),
  browse tables with sortable columns, paging, a Data/Structure view and CSV
  export, and run SQL in a results grid (⌘↵ to run, horizontal scroll and arrow
  keys to pan). Right by default; configurable left.
- Laravel features on par with the official VS Code extension: completion, hover
  and go-to-definition for `route()`, `view()`, `config()`, `env()`, `__()`/`trans()`
  and `<x-...>` Blade components, sourced from your project via `php artisan`.
  Auto-enabled in Laravel projects; toggle under Settings → Laravel features.

## [0.3.3] - 2026-06-28

### Added

- Line-ending conversion: click LF/CRLF in the status bar to convert the buffer.
- Non-UTF-8 files now open (BOM detection + Windows-1252 fallback); the detected
  encoding is shown in the status bar and preserved on save.

### Changed

- Large files (>1MB) skip tree-sitter highlighting, git markers, blame, inlay
  hints and bracket matching to stay responsive.

## [0.3.2] - 2026-06-28

### Added

- Multi-root workspaces: "Add Folder to Workspace" adds more root folders; the
  explorer, file finder and search span them all.
- Drag & drop files from Finder into the window to open them (folders open in a
  new window).
- Select all occurrences of the word/selection (⌘⇧L).

## [0.3.1] - 2026-06-28

### Added

- Task runner (`⌘⇧B`): detects npm/yarn/pnpm/bun, Composer, Cargo, Go, Laravel
  artisan, Pest/PHPUnit and Makefile tasks and runs the chosen one in a named
  terminal. "Run Tests" runs the project's test command.
- Customizable keybindings: every action is a named command, rebindable in the
  `keybindings` section of `config.json`.
- Graphical settings page (`⌘,`): toggles and steppers for the common options,
  applied live and persisted to `config.json`. The raw JSON is still available
  via "Open Settings (config.json)".

## [0.3.0] - 2026-06-27

### Added

- Inlay hints: inline type and parameter-name hints from the language server,
  shown as dimmed phantom text. Configurable via `inlay_hints`.
- Sticky scroll: the enclosing scope lines stay pinned at the top of the editor
  as you scroll (indentation-based). Configurable via `sticky_scroll`.
- Workspace replace: the search panel (`⌘⇧F`) now has a Replace row and "Replace
  All".
- Source Control: branch switcher (click the branch name), recent-commit history,
  and stash (Stash / Pop).
- Editor tabs: drag to reorder, and right-click to pin (with Close Others).
- User-defined snippets in the `snippets` section of `config.json`.

## [0.2.6] - 2026-06-27

### Fixed

- After an in-place auto-update, the bundle Info.plist version is rewritten so the
  macOS About panel shows the correct version (previously stale).
- Dev/bundle scripts now stamp the real version from Cargo.toml into Info.plist.

## [0.2.5] - 2026-06-27

### Fixed

- Clicking a command/file in the `⌘P`, `⌘⇧P`, `⌘T` and `⌘E` palettes now runs the
  selection instead of just closing the palette (the close-on-blur fired before
  the click registered).
- The update notice's "What's new" changelog now wraps properly and strips
  markdown noise, instead of overflowing horizontally.

## [0.2.4] - 2026-06-27

### Added

- macOS DMG installer (`scripts/bundle-dmg.sh`, also built per release) — drag
  `e.app` into Applications. Supports universal (arm64 + x86_64) builds and
  optional Developer ID signing/notarization.
- "Install 'e' Command in PATH" command (⌘⇧P) — symlinks `e` into
  `/usr/local/bin` so you can launch the editor from any directory with `e .`.

## [0.2.3] - 2026-06-27

### Added

- Framework-aware completion: Flux UI components (`<flux:…>`), Livewire `wire:`
  directives, Tailwind utility classes (inside `class="…"`), and Vue/Svelte
  directives.
- File-type icons in the explorer, per language/extension, with open/closed
  folder icons.

### Fixed

- Accepting a completion now places the caret at the end of the inserted text
  instead of in the middle (affected framework and LSP completions alike).

## [0.2.2] - 2026-06-27

### Added

- Configurable panel layout: `sidebar_side` and `agent_side` in settings move the
  explorer/Git sidebar and agent panel to the left or right (default: sidebar
  left, agent right).

### Fixed

- The quick-open palettes (`⌘P`, `⌘⇧P`, `⌘T`, `⌘E`) no longer stretch to the full
  window height — they size to their contents.
- Typing in a palette now reliably reaches its input: the editor no longer steals
  keyboard focus while a palette or dialog is open (it re-focuses on close).

## [0.2.1] - 2026-06-27

### Added

- Built-in completion that works with or without a language server: language
  keywords, identifiers already in the file, and — for PHP/Blade — Laravel
  facades and Blade directives. Merged with LSP and snippet suggestions.
- New file (`⌘N`) creates an untitled buffer; Save As… (`⌘⇧S`) writes it to disk
  and reopens it with full language, LSP, and git support.
- Complete user documentation in `docs/` (installation, editing, navigation,
  languages, Laravel, source control, terminal, agents, configuration, updating,
  and troubleshooting).

### Changed

- The editor now takes keyboard focus automatically when a buffer becomes active
  (new file, opening a file, switching tabs), so you can type immediately
  without clicking into it first.

## [0.2.0] - 2026-06-27

### Added

- Git blame for the current line shown in the status bar.
- Merge-conflict resolution bar: accept current, incoming, or both sides when the
  caret is inside a conflict block.
- Open dialogs: ⌘O opens a native folder picker to open another project in a
  new window; an "Open File…" command opens any file in the current window.
- Source Control panel (⌘2): branch display, staged / unstaged / untracked file
  groups with stage, unstage, discard and stage-all; commit, push and pull.
- Editor zoom (`⌘=` / `⌘-` / `⌘0`) and a soft word-wrap toggle (`⌥Z`).
- Navigation history: go back (`⌃-`) and forward (`⌃⇧-`) across jumps.
- Richer status bar: git branch, line ending (LF/CRLF), indentation and encoding.
- Recent-files quick switcher (⌘E): a most-recently-used list of files opened
  this session, newest first, with arrow-key navigation.
- Built-in auto-updater: checks GitHub for newer releases on startup, shows the
  changelog in a notice, and installs the update in place on confirmation.
  Manual check available via the command palette ("Check for Updates").
- Release workflow that publishes per-platform binary assets for each tag.
- Find & Replace: replace and replace-all in the active file, with
  case-sensitive, whole-word and regex toggles (`⌥⌘F`).
- Editing essentials: toggle line comment (`⌘/`), go to line (`⌃G`), move line
  up/down (`⌥↑/↓`), duplicate line (`⇧⌥↓`), delete line (`⌘⇧K`), and
  indent/outdent (`⌘]` / `⌘[`).
- Auto-closing brackets and quotes (with type-over and pair-aware backspace) and
  auto-indent on newline. Configurable via `auto_close`.
- Unsaved-changes confirmation when closing a tab.
- External file-change detection: clean buffers reload automatically; buffers
  with unsaved edits show a reload/keep prompt.

## [0.1.0] - 2026-06-27

### Added

- Tree-sitter syntax highlighting for Rust, Python, JavaScript, TypeScript, Go,
  C/C++, JSON, PHP, HTML, CSS, Blade, Vue and Svelte.
- Language Server Protocol client with diagnostics, completion, hover,
  go-to-definition, find references, document & workspace symbols, formatting,
  rename, code actions and signature help; per-language servers auto-selected.
- Laravel-aware completion for `route()`, `view()`, `config()` and `env()`.
- Fuzzy file finder (`⌘P`) and command palette (`⌘⇧P`).
- Workspace search (`⌘⇧F`) and find-in-file (`⌘F`).
- Integrated PTY terminal with ANSI colour, multiple tabs, rename and split.
- AI agent panel (`⌘L`) running configurable CLI agents (Elyra, Claude Code,
  Codex), with an agent selector and global settings.
- Split editor, resizable panels (drag), multi-cursor (`⌘D`).
- Git change gutter and inline diff vs `HEAD`.
- Inline diagnostics, bracket matching, snippets, breadcrumbs.
- Markdown preview (`⌘⇧M`).
- Light/dark themes (`F8`), auto-save, format & trim on save.
- Session persistence per workspace and a workspace-wide problems panel.

[Unreleased]: https://github.com/kwhorne/e/compare/v0.45.4...HEAD
[0.45.4]: https://github.com/kwhorne/e/compare/v0.45.3...v0.45.4
[0.45.3]: https://github.com/kwhorne/e/compare/v0.45.2...v0.45.3
[0.45.2]: https://github.com/kwhorne/e/compare/v0.45.1...v0.45.2
[0.45.1]: https://github.com/kwhorne/e/compare/v0.45.0...v0.45.1
[0.45.0]: https://github.com/kwhorne/e/compare/v0.44.0...v0.45.0
[0.44.0]: https://github.com/kwhorne/e/compare/v0.43.0...v0.44.0
[0.43.0]: https://github.com/kwhorne/e/compare/v0.42.1...v0.43.0
[0.42.1]: https://github.com/kwhorne/e/compare/v0.42.0...v0.42.1
[0.42.0]: https://github.com/kwhorne/e/compare/v0.41.1...v0.42.0
[0.41.1]: https://github.com/kwhorne/e/compare/v0.41.0...v0.41.1
[0.41.0]: https://github.com/kwhorne/e/compare/v0.40.0...v0.41.0
[0.40.0]: https://github.com/kwhorne/e/compare/v0.39.0...v0.40.0
[0.39.0]: https://github.com/kwhorne/e/compare/v0.38.0...v0.39.0
[0.38.0]: https://github.com/kwhorne/e/compare/v0.37.0...v0.38.0
[0.37.0]: https://github.com/kwhorne/e/compare/v0.36.0...v0.37.0
[0.36.0]: https://github.com/kwhorne/e/compare/v0.35.1...v0.36.0
[0.35.1]: https://github.com/kwhorne/e/compare/v0.35.0...v0.35.1
[0.35.0]: https://github.com/kwhorne/e/compare/v0.34.2...v0.35.0
[0.34.2]: https://github.com/kwhorne/e/compare/v0.34.1...v0.34.2
[0.34.1]: https://github.com/kwhorne/e/compare/v0.34.0...v0.34.1
[0.34.0]: https://github.com/kwhorne/e/compare/v0.33.0...v0.34.0
[0.33.0]: https://github.com/kwhorne/e/compare/v0.32.0...v0.33.0
[0.32.0]: https://github.com/kwhorne/e/compare/v0.31.3...v0.32.0
[0.31.3]: https://github.com/kwhorne/e/compare/v0.31.2...v0.31.3
[0.31.2]: https://github.com/kwhorne/e/compare/v0.31.1...v0.31.2
[0.31.1]: https://github.com/kwhorne/e/compare/v0.31.0...v0.31.1
[0.31.0]: https://github.com/kwhorne/e/compare/v0.30.0...v0.31.0
[0.30.0]: https://github.com/kwhorne/e/compare/v0.29.2...v0.30.0
[0.29.2]: https://github.com/kwhorne/e/compare/v0.29.1...v0.29.2
[0.29.1]: https://github.com/kwhorne/e/compare/v0.29.0...v0.29.1
[0.29.0]: https://github.com/kwhorne/e/compare/v0.28.0...v0.29.0
[0.28.0]: https://github.com/kwhorne/e/compare/v0.27.0...v0.28.0
[0.27.0]: https://github.com/kwhorne/e/compare/v0.26.0...v0.27.0
[0.26.0]: https://github.com/kwhorne/e/compare/v0.25.0...v0.26.0
[0.25.0]: https://github.com/kwhorne/e/compare/v0.24.0...v0.25.0
[0.24.0]: https://github.com/kwhorne/e/compare/v0.23.0...v0.24.0
[0.23.0]: https://github.com/kwhorne/e/compare/v0.22.0...v0.23.0
[0.22.0]: https://github.com/kwhorne/e/compare/v0.21.0...v0.22.0
[0.21.0]: https://github.com/kwhorne/e/compare/v0.20.2...v0.21.0
[0.20.2]: https://github.com/kwhorne/e/compare/v0.20.1...v0.20.2
[0.20.1]: https://github.com/kwhorne/e/compare/v0.20.0...v0.20.1
[0.20.0]: https://github.com/kwhorne/e/compare/v0.19.1...v0.20.0
[0.19.1]: https://github.com/kwhorne/e/compare/v0.19.0...v0.19.1
[0.19.0]: https://github.com/kwhorne/e/compare/v0.18.0...v0.19.0
[0.18.0]: https://github.com/kwhorne/e/compare/v0.17.0...v0.18.0
[0.17.0]: https://github.com/kwhorne/e/compare/v0.16.0...v0.17.0
[0.16.0]: https://github.com/kwhorne/e/compare/v0.15.2...v0.16.0
[0.15.2]: https://github.com/kwhorne/e/compare/v0.15.1...v0.15.2
[0.15.1]: https://github.com/kwhorne/e/compare/v0.15.0...v0.15.1
[0.15.0]: https://github.com/kwhorne/e/compare/v0.14.1...v0.15.0
[0.14.1]: https://github.com/kwhorne/e/compare/v0.14.0...v0.14.1
[0.14.0]: https://github.com/kwhorne/e/compare/v0.13.2...v0.14.0
[0.13.2]: https://github.com/kwhorne/e/compare/v0.13.1...v0.13.2
[0.13.1]: https://github.com/kwhorne/e/compare/v0.13.0...v0.13.1
[0.13.0]: https://github.com/kwhorne/e/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/kwhorne/e/compare/v0.11.2...v0.12.0
[0.11.2]: https://github.com/kwhorne/e/compare/v0.11.1...v0.11.2
[0.11.1]: https://github.com/kwhorne/e/compare/v0.11.0...v0.11.1
[0.11.0]: https://github.com/kwhorne/e/compare/v0.10.1...v0.11.0
[0.10.1]: https://github.com/kwhorne/e/compare/v0.10.0...v0.10.1
[0.10.0]: https://github.com/kwhorne/e/compare/v0.9.24...v0.10.0
[0.9.24]: https://github.com/kwhorne/e/compare/v0.9.23...v0.9.24
[0.9.23]: https://github.com/kwhorne/e/compare/v0.9.22...v0.9.23
[0.9.22]: https://github.com/kwhorne/e/compare/v0.9.21...v0.9.22
[0.9.21]: https://github.com/kwhorne/e/compare/v0.9.20...v0.9.21
[0.9.20]: https://github.com/kwhorne/e/compare/v0.9.19...v0.9.20
[0.9.19]: https://github.com/kwhorne/e/compare/v0.9.18...v0.9.19
[0.9.18]: https://github.com/kwhorne/e/compare/v0.9.17...v0.9.18
[0.9.17]: https://github.com/kwhorne/e/compare/v0.9.16...v0.9.17
[0.9.16]: https://github.com/kwhorne/e/compare/v0.9.15...v0.9.16
[0.9.15]: https://github.com/kwhorne/e/compare/v0.9.14...v0.9.15
[0.9.14]: https://github.com/kwhorne/e/compare/v0.9.13...v0.9.14
[0.9.13]: https://github.com/kwhorne/e/compare/v0.9.12...v0.9.13
[0.9.12]: https://github.com/kwhorne/e/compare/v0.9.11...v0.9.12
[0.9.11]: https://github.com/kwhorne/e/compare/v0.9.10...v0.9.11
[0.9.10]: https://github.com/kwhorne/e/compare/v0.9.9...v0.9.10
[0.9.9]: https://github.com/kwhorne/e/compare/v0.9.8...v0.9.9
[0.9.8]: https://github.com/kwhorne/e/compare/v0.9.7...v0.9.8
[0.9.7]: https://github.com/kwhorne/e/compare/v0.9.6...v0.9.7
[0.9.6]: https://github.com/kwhorne/e/compare/v0.9.5...v0.9.6
[0.9.5]: https://github.com/kwhorne/e/compare/v0.9.4...v0.9.5
[0.9.4]: https://github.com/kwhorne/e/compare/v0.9.3...v0.9.4
[0.9.3]: https://github.com/kwhorne/e/compare/v0.9.2...v0.9.3
[0.9.2]: https://github.com/kwhorne/e/compare/v0.9.1...v0.9.2
[0.9.1]: https://github.com/kwhorne/e/compare/v0.9.0...v0.9.1
[0.9.0]: https://github.com/kwhorne/e/compare/v0.8.3...v0.9.0
[0.8.3]: https://github.com/kwhorne/e/compare/v0.8.2...v0.8.3
[0.8.2]: https://github.com/kwhorne/e/compare/v0.8.1...v0.8.2
[0.8.1]: https://github.com/kwhorne/e/compare/v0.8.0...v0.8.1
[0.8.0]: https://github.com/kwhorne/e/compare/v0.7.7...v0.8.0
[0.7.7]: https://github.com/kwhorne/e/compare/v0.7.6...v0.7.7
[0.7.6]: https://github.com/kwhorne/e/compare/v0.7.5...v0.7.6
[0.7.5]: https://github.com/kwhorne/e/compare/v0.7.4...v0.7.5
[0.7.4]: https://github.com/kwhorne/e/compare/v0.7.3...v0.7.4
[0.7.3]: https://github.com/kwhorne/e/compare/v0.7.2...v0.7.3
[0.7.2]: https://github.com/kwhorne/e/compare/v0.7.1...v0.7.2
[0.7.1]: https://github.com/kwhorne/e/compare/v0.7.0...v0.7.1
[0.7.0]: https://github.com/kwhorne/e/compare/v0.6.9...v0.7.0
[0.6.9]: https://github.com/kwhorne/e/compare/v0.6.8...v0.6.9
[0.6.8]: https://github.com/kwhorne/e/compare/v0.6.7...v0.6.8
[0.6.7]: https://github.com/kwhorne/e/compare/v0.6.6...v0.6.7
[0.6.6]: https://github.com/kwhorne/e/compare/v0.6.5...v0.6.6
[0.6.5]: https://github.com/kwhorne/e/compare/v0.6.4...v0.6.5
[0.6.4]: https://github.com/kwhorne/e/compare/v0.6.3...v0.6.4
[0.6.3]: https://github.com/kwhorne/e/compare/v0.6.2...v0.6.3
[0.6.2]: https://github.com/kwhorne/e/compare/v0.6.1...v0.6.2
[0.6.1]: https://github.com/kwhorne/e/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/kwhorne/e/compare/v0.5.1...v0.6.0
[0.5.1]: https://github.com/kwhorne/e/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/kwhorne/e/compare/v0.4.9...v0.5.0
[0.4.9]: https://github.com/kwhorne/e/compare/v0.4.8...v0.4.9
[0.4.8]: https://github.com/kwhorne/e/compare/v0.4.7...v0.4.8
[0.4.7]: https://github.com/kwhorne/e/compare/v0.4.6...v0.4.7
[0.4.6]: https://github.com/kwhorne/e/compare/v0.4.5...v0.4.6
[0.4.5]: https://github.com/kwhorne/e/compare/v0.4.4...v0.4.5
[0.4.4]: https://github.com/kwhorne/e/compare/v0.4.3...v0.4.4
[0.4.3]: https://github.com/kwhorne/e/compare/v0.4.2...v0.4.3
[0.4.2]: https://github.com/kwhorne/e/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/kwhorne/e/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/kwhorne/e/compare/v0.3.3...v0.4.0
[0.3.3]: https://github.com/kwhorne/e/compare/v0.3.2...v0.3.3
[0.3.2]: https://github.com/kwhorne/e/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/kwhorne/e/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/kwhorne/e/compare/v0.2.6...v0.3.0
[0.2.6]: https://github.com/kwhorne/e/compare/v0.2.5...v0.2.6
[0.2.5]: https://github.com/kwhorne/e/compare/v0.2.4...v0.2.5
[0.2.4]: https://github.com/kwhorne/e/compare/v0.2.3...v0.2.4
[0.2.3]: https://github.com/kwhorne/e/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/kwhorne/e/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/kwhorne/e/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/kwhorne/e/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/kwhorne/e/releases/tag/v0.1.0
