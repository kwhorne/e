# Terminal

`e` has an integrated, PTY-backed terminal: an xterm-compatible emulator
(`TERM=xterm-256color`, true colour) that runs shells and full-screen programs
— `vim`, `less`, `htop`, `top`, `git log`'s pager.

## Opening & closing

- **`⌘T`** toggles the terminal panel (spawning your shell on first use).
- **`Ctrl+\``** also toggles it.
- **`⌘W`** (while the terminal is focused) closes the active terminal.

Your shell is taken from `$SHELL`, and the tab is named after it (`zsh 1`,
`fish 2`).

## Pasting & copying

- **`⌘V`** pastes the clipboard (on Linux and Windows **`Ctrl+Shift+V`**, where
  `Ctrl+V` stays the shell's own; **`Shift+Insert`** everywhere). When the
  shell asks for *bracketed paste*, as zsh, bash and fish do, a pasted block
  arrives at the prompt as text, to edit or run with Enter, instead of each
  line running as it lands.
- **Right-click** the terminal for **Paste** and **Copy screen** (what it
  shows, as text).
- Other `⌘` chords go to the editor; they never type their letter into the
  shell.

## Multiple terminals

The tab strip at the top of the panel manages multiple sessions:

- **`+`** — new terminal.
- **`×`** on a tab — close that terminal.
- Click a tab to focus it.
- **Right-click** a tab for **Rename**, **Split**, and **Close**.

## Split panes

- The **`⊟`** button (or right-click → **Split**) splits the terminal into two
  side-by-side panes, each with its own session and focus. Each pane's shell
  gets that pane's width, so lines wrap where the pane ends.

## Resizing

Drag the handle along the **top edge** of the terminal panel to change its
height. The program is told the new size; shrinking the panel moves the top
lines into the scrollback and growing it brings them back, so the prompt
isn't lost.

## Scrollback & colours

Scroll up with the mouse wheel to review earlier output (5000 lines of
scrollback). In a full-screen program the wheel goes to the program instead,
as the arrow keys, so it scrolls `less`, `man` and `vim`. The view stays put while new output streams and snaps back to the
bottom as soon as you type. ANSI **background colours** are rendered too, so
`git diff`, coloured error output and search tools keep their highlighting.

## Keys

Keys go to the program as xterm sends them: the arrows, Home, End, Page
Up/Down, Insert, Delete and F1–F12, with Shift, Ctrl and Alt as modifiers
(`Ctrl+←` is `ESC [ 1 ; 5 D`); arrows switch to their application form when a
program asks. `⌥←` and `⌥→` move a word back and forward. On a Mac `⌥` still
types the characters it types elsewhere (`@`, `[`, `|` on a Norwegian
keyboard); on Linux and Windows Alt sends `ESC` before the key, as Meta.

`⌘` chords are always the editor's. F-keys are the editor's while a shell
prompt is showing (`F5` starts the debugger) and the program's while a
full-screen program runs, so `htop`'s `F10` quits `htop`.

## Git's editor

`git commit`, `git rebase -i` and anything else that opens `$EDITOR` open their
file in a tab of this window, not in vim at the bottom of the terminal. Close the
tab when you are done and the command carries on. See
[`e --wait`](getting-started.md#e-as-your-editor---wait).

## Notes

Full-screen programs draw on the *alternate screen*: when they quit, what was
there before comes back, and their screens don't fill the scrollback. The
terminal answers the cursor-position and device-attribute queries programs
send at startup. Closing a terminal sends its shell `SIGHUP` and reaps it, so
no process is left behind.

Not supported (yet): mouse reporting to programs (clicking in `htop`) and
images. Double-width characters (CJK, emoji) are
drawn, but a coloured background behind them may sit a little off.
