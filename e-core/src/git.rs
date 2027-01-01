//! Minimal git integration: compare a buffer against its `HEAD` version to
//! produce per-line change markers (for the editor gutter).

use std::path::{Path, PathBuf};
use std::process::Command;

use similar::{ChangeTag, DiffOp, TextDiff};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineMark {
    Added,
    Modified,
    /// Lines were removed just above this one.
    Deleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub text: String,
}

/// A unified line-diff between `head` and `current`.
pub fn diff(head: &str, current: &str) -> Vec<DiffLine> {
    TextDiff::from_lines(head, current)
        .iter_all_changes()
        .map(|c| {
            let kind = match c.tag() {
                ChangeTag::Insert => DiffKind::Added,
                ChangeTag::Delete => DiffKind::Removed,
                ChangeTag::Equal => DiffKind::Context,
            };
            DiffLine {
                kind,
                text: c.value().trim_end_matches('\n').to_string(),
            }
        })
        .collect()
}

/// One entry from `git status --porcelain`.
#[derive(Debug, Clone)]
pub struct StatusEntry {
    /// Path relative to the repository root.
    pub path: String,
    /// Index (staged) status code, e.g. `M`, `A`, `D`, `R`, or ` `.
    pub index: char,
    /// Work-tree (unstaged) status code, e.g. `M`, `D`, `?`, or ` `.
    pub worktree: char,
}

impl StatusEntry {
    /// Unmerged — a conflict a merge, rebase or stash pop left: `DD`, `AU`,
    /// `UD`, `UA`, `DU`, `AA` or `UU`. Neither staged nor a plain change.
    pub fn is_conflicted(&self) -> bool {
        matches!(
            (self.index, self.worktree),
            ('D', 'D')
                | ('A', 'U')
                | ('U', 'D')
                | ('U', 'A')
                | ('D', 'U')
                | ('A', 'A')
                | ('U', 'U')
        )
    }
    pub fn is_staged(&self) -> bool {
        self.index != ' ' && self.index != '?' && !self.is_conflicted()
    }
    pub fn is_unstaged(&self) -> bool {
        self.worktree != ' ' && !self.is_conflicted()
    }
    pub fn is_untracked(&self) -> bool {
        self.index == '?' && self.worktree == '?'
    }
    /// A single-letter badge for the UI: `U` untracked, `!` a conflict, else
    /// git's own letter.
    pub fn badge(&self) -> char {
        if self.is_untracked() {
            'U'
        } else if self.is_conflicted() {
            '!'
        } else if self.is_staged() {
            self.index
        } else {
            self.worktree
        }
    }
}

fn git_root(path: &Path) -> Option<std::path::PathBuf> {
    let out = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?;
    Some(std::path::PathBuf::from(s.trim()))
}

/// The current branch name (or a short commit hash when detached).
pub fn current_branch(root: &Path) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let name = String::from_utf8(out.stdout).ok()?.trim().to_string();
    if name == "HEAD" {
        // Detached: show the short hash instead.
        let h = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["rev-parse", "--short", "HEAD"])
            .output()
            .ok()?;
        Some(format!("({})", String::from_utf8(h.stdout).ok()?.trim()))
    } else if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

/// Parse `git status --porcelain` into per-file entries.
///
/// `--no-optional-locks`: a plain `git status` may take `index.lock` and
/// rewrite the index to refresh its stat cache. Run in the background as files
/// change, that collides with a stage or a commit made at the same moment,
/// and the rewrite is itself a change to `.git/index` that the editor's watch
/// on the project reports, asking for another status.
pub fn status(root: &Path) -> Vec<StatusEntry> {
    let out = match Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["--no-optional-locks", "status", "--porcelain", "-z"])
        .output()
    {
        Ok(o) if o.status.success() => o,
        _ => return Vec::new(),
    };
    parse_status_z(&out.stdout)
}

/// Parse `git status --porcelain -z`: `XY path` records separated by NUL,
/// unquoted, so names with spaces or non-ASCII letters come through as they
/// are. A rename or copy is followed by one more record holding the old path.
fn parse_status_z(out: &[u8]) -> Vec<StatusEntry> {
    let mut entries = Vec::new();
    let mut records = out.split(|&b| b == 0);
    while let Some(rec) = records.next() {
        let rec = String::from_utf8_lossy(rec);
        let mut chars = rec.chars();
        let (Some(index), Some(worktree), Some(' ')) = (chars.next(), chars.next(), chars.next())
        else {
            continue;
        };
        if index == 'R' || index == 'C' {
            records.next(); // the old path
        }
        entries.push(StatusEntry {
            index,
            worktree,
            path: chars.as_str().to_string(),
        });
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    entries
}

fn run_git(root: &Path, args: &[&str]) -> Result<(), String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

// ---- Worktrees -----------------------------------------------------------------

/// Make `branch` from HEAD and check it out in a new worktree at `path`.
pub fn worktree_add(root: &Path, branch: &str, path: &Path) -> Result<(), String> {
    let path = path.to_string_lossy();
    run_git(root, &["worktree", "add", "-q", "-b", branch, &path])
}

/// Remove the worktree at `path`; its branch stays. Git refuses while the
/// worktree holds changes that aren't committed.
pub fn worktree_remove(root: &Path, path: &Path) -> Result<(), String> {
    run_git(root, &["worktree", "remove", &path.to_string_lossy()])
}

/// The repository's worktrees with the branch each has checked out — the
/// main checkout among them. A detached one has no branch and is left out.
pub fn worktrees(root: &Path) -> Vec<(PathBuf, String)> {
    git_out(root, &["worktree", "list", "--porcelain"])
        .map(|out| parse_worktrees(&out))
        .unwrap_or_default()
}

/// `git worktree list --porcelain`: blocks of `worktree <path>`, `HEAD <id>`
/// and `branch refs/heads/<name>` (or `detached`), apart by a blank line.
fn parse_worktrees(out: &str) -> Vec<(PathBuf, String)> {
    out.split("\n\n")
        .filter_map(|block| {
            let mut path = None;
            let mut branch = None;
            for line in block.lines() {
                if let Some(p) = line.strip_prefix("worktree ") {
                    path = Some(PathBuf::from(p));
                } else if let Some(b) = line.strip_prefix("branch ") {
                    branch = Some(b.strip_prefix("refs/heads/").unwrap_or(b).to_string());
                }
            }
            Some((path?, branch?))
        })
        .collect()
}

/// Local branch names, in git's order.
pub fn branches(root: &Path) -> Vec<String> {
    let out = match Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["branch", "--format=%(refname)"])
        .output()
    {
        Ok(o) if o.status.success() => o,
        _ => return Vec::new(),
    };
    parse_branches(&String::from_utf8_lossy(&out.stdout))
}

/// The `refs/heads/` names in `git branch --format=%(refname)`. On a
/// detached HEAD git lists `(HEAD detached at 1a2b3c4)` among them too, which
/// isn't a branch: checking it out failed.
fn parse_branches(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|l| l.trim().strip_prefix("refs/heads/"))
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// Switch to an existing branch.
pub fn checkout(root: &Path, branch: &str) -> Result<(), String> {
    run_git(root, &["checkout", branch])
}

/// Create and switch to a new branch.
pub fn checkout_new(root: &Path, branch: &str) -> Result<(), String> {
    run_git(root, &["checkout", "-b", branch])
}

pub fn stage(root: &Path, path: &str) -> Result<(), String> {
    run_git(root, &["add", "--", &literal(path)])
}

pub fn unstage(root: &Path, path: &str) -> Result<(), String> {
    run_git(root, &["reset", "-q", "HEAD", "--", &literal(path)])
}

pub fn stage_all(root: &Path) -> Result<(), String> {
    run_git(root, &["add", "-A"])
}

pub fn unstage_all(root: &Path) -> Result<(), String> {
    run_git(root, &["reset", "-q", "HEAD"])
}

pub fn commit(root: &Path, message: &str) -> Result<(), String> {
    run_git(root, &["commit", "-m", message])
}

/// Suggest a Conventional Commits subject line from the staged (or, if nothing
/// is staged, all) changes. Best-effort heuristic — meant as an editable
/// starting point.
pub fn suggest_commit(root: &Path) -> String {
    let entries = status(root);
    let staged: Vec<&StatusEntry> = entries.iter().filter(|e| e.is_staged()).collect();
    let use_staged = !staged.is_empty();
    let items: Vec<&StatusEntry> = if use_staged {
        staged
    } else {
        entries.iter().collect()
    };
    if items.is_empty() {
        return String::new();
    }

    // (path, effective change code) where '?' counts as added.
    let mut files: Vec<(String, char)> = Vec::new();
    let (mut added, mut modified, mut deleted) = (0u32, 0u32, 0u32);
    for e in &items {
        let raw = if use_staged || (e.index != ' ' && e.index != '?') {
            e.index
        } else {
            e.worktree
        };
        let code = if raw == '?' { 'A' } else { raw };
        match code {
            'A' => added += 1,
            'D' => deleted += 1,
            _ => modified += 1,
        }
        files.push((e.path.clone(), code));
    }

    let ty = commit_type(&files, added);
    let scope = commit_scope(&files);
    let verb = if added > 0 && modified == 0 && deleted == 0 {
        "add"
    } else if deleted > 0 && added == 0 && modified == 0 {
        "remove"
    } else {
        "update"
    };
    let targets = commit_targets(&files);

    let mut subject = ty.to_string();
    if let Some(s) = scope {
        subject.push_str(&format!("({s})"));
    }
    subject.push_str(&format!(": {verb} {targets}"));
    subject
}

fn file_stem(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let trimmed = name.trim_start_matches('.');
    let stem = trimmed.split('.').next().unwrap_or(trimmed);
    if stem.is_empty() {
        name.trim_start_matches('.').to_string()
    } else {
        stem.to_string()
    }
}

fn commit_type(files: &[(String, char)], added: u32) -> &'static str {
    let all = |pred: &dyn Fn(&str) -> bool| files.iter().all(|(p, _)| pred(&p.to_lowercase()));
    if all(&|p| p.ends_with(".md") || p.starts_with("docs/") || p.contains("/docs/")) {
        return "docs";
    }
    if all(&|p| {
        p.starts_with("tests/") || p.contains("/tests/") || p.contains("test") || p.contains("spec")
    }) {
        return "test";
    }
    if all(&|p| p.ends_with(".css") || p.ends_with(".scss") || p.ends_with(".sass")) {
        return "style";
    }
    if all(&|p| {
        p.ends_with("cargo.toml")
            || p.ends_with("cargo.lock")
            || p.ends_with("package.json")
            || p.ends_with("package-lock.json")
            || p.ends_with(".lock")
            || p.ends_with(".yml")
            || p.ends_with(".yaml")
            || p.ends_with(".toml")
            || p.ends_with("dockerfile")
            || p.ends_with(".gitignore")
            || p.starts_with(".github/")
    }) {
        return "chore";
    }
    if added > 0 {
        "feat"
    } else {
        "fix"
    }
}

fn commit_scope(files: &[(String, char)]) -> Option<String> {
    let first_seg = |p: &str| p.split('/').next().unwrap_or(p).to_string();
    let first = first_seg(&files[0].0);
    if files.iter().all(|(p, _)| first_seg(p) == first)
        && !first.is_empty()
        && !first.contains('.')
        && first != "src"
    {
        // Trim a leading crate prefix for readability (e-app -> app).
        Some(first.strip_prefix("e-").unwrap_or(&first).to_string())
    } else {
        None
    }
}

fn commit_targets(files: &[(String, char)]) -> String {
    let mut stems: Vec<String> = Vec::new();
    for (p, _) in files {
        let s = file_stem(p);
        if !s.is_empty() && !stems.contains(&s) {
            stems.push(s);
        }
    }
    match stems.len() {
        0 => "changes".to_string(),
        1..=3 => stems.join(", "),
        n => format!("{} and {} more", stems[..2].join(", "), n - 2),
    }
}

pub fn push(root: &Path) -> Result<(), String> {
    run_git(root, &["push"])
}

pub fn pull(root: &Path) -> Result<(), String> {
    run_git(root, &["pull", "--ff-only"])
}

/// Discard work-tree changes for a single file (`git checkout -- <path>`):
/// back to what is staged, or to HEAD. Not for an untracked file, which git
/// has no copy of — that one is deleted instead (see the app's discard).
pub fn discard(root: &Path, path: &str) -> Result<(), String> {
    run_git(root, &["checkout", "--", &literal(path)])
}

/// Put `path` back as it is in `base`, in the index as well; a file that
/// `base` doesn't have is taken out of the index and left where it is.
/// Returns whether `base` had it.
pub fn restore_from(root: &Path, base: &str, path: &str) -> Result<bool, String> {
    if entry_in(root, base, path).is_some() {
        run_git(root, &["checkout", base, "--", &literal(path)])?;
        return Ok(true);
    }
    run_git(
        root,
        &[
            "rm",
            "-q",
            "--cached",
            "--ignore-unmatch",
            "--",
            &literal(path),
        ],
    )?;
    Ok(false)
}

/// `path` as a pathspec that means that file only. Git reads `[id].vue` as a
/// pattern, which `i.vue` and `d.vue` match as well.
fn literal(path: &str) -> String {
    format!(":(literal){path}")
}

/// Recent commits: `(short hash, author, relative time, summary)`.
pub fn log(root: &Path, max: usize) -> Vec<(String, String, String, String)> {
    let out = match Command::new("git")
        .arg("-C")
        .arg(root)
        .args([
            "log",
            &format!("-n{max}"),
            "--pretty=format:%h\x1f%an\x1f%ar\x1f%s",
        ])
        .output()
    {
        Ok(o) if o.status.success() => o,
        _ => return Vec::new(),
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('\x1f');
            Some((
                parts.next()?.to_string(),
                parts.next()?.to_string(),
                parts.next()?.to_string(),
                parts.next().unwrap_or("").to_string(),
            ))
        })
        .collect()
}

pub fn stash_push(root: &Path) -> Result<(), String> {
    run_git(root, &["stash", "push", "-u"])
}

pub fn stash_pop(root: &Path) -> Result<(), String> {
    run_git(root, &["stash", "pop"])
}

/// Number of stash entries.
pub fn stash_count(root: &Path) -> usize {
    Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["stash", "list"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().count())
        .unwrap_or(0)
}

/// The repository root for a workspace path, if any.
pub fn repo_root(path: &Path) -> Option<std::path::PathBuf> {
    git_root(path)
}

/// The folder git keeps the work tree at `root`'s own state in — `HEAD`,
/// `index`, `logs/HEAD`: `<root>/.git`, or in a linked worktree, where
/// `.git` is a file, the folder that file names (`<repo>/.git/worktrees/
/// <name>`). Branches and objects live in the main repository's `.git`.
/// `None` when `root` has no `.git`. Reads the file; runs no git.
pub fn git_dir(root: &Path) -> Option<PathBuf> {
    let dot_git = root.join(".git");
    if std::fs::metadata(&dot_git).ok()?.is_dir() {
        return Some(dot_git);
    }
    linked_git_dir(root)
}

/// The folder a `.git` *file* at `root` points to (`gitdir: <path>`, taken
/// against `root` when relative), as a linked worktree or a submodule has.
pub fn linked_git_dir(root: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(root.join(".git")).ok()?;
    let dir = PathBuf::from(text.lines().next()?.strip_prefix("gitdir:")?.trim());
    Some(if dir.is_relative() {
        root.join(dir)
    } else {
        dir
    })
}

/// Per-line blame: `(author, unix_time, summary)` for each line of `path`.
/// Uncommitted lines yield `("You", 0, "Uncommitted changes")`.
pub fn blame(path: &Path) -> Vec<(String, i64, String)> {
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    let out = match Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["blame", "--line-porcelain", "--"])
        .arg(path)
        .output()
    {
        Ok(o) if o.status.success() => o,
        _ => return Vec::new(),
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut result = Vec::new();
    let (mut author, mut time, mut summary) = (String::new(), 0i64, String::new());
    for line in text.lines() {
        if let Some(a) = line.strip_prefix("author ") {
            author = a.to_string();
        } else if let Some(t) = line.strip_prefix("author-time ") {
            time = t.trim().parse().unwrap_or(0);
        } else if let Some(s) = line.strip_prefix("summary ") {
            summary = s.to_string();
        } else if line.starts_with('\t') {
            // The actual source line terminates a blame group.
            let (a, s) = if author == "Not Committed Yet" {
                ("You".to_string(), "Uncommitted changes".to_string())
            } else {
                (author.clone(), summary.clone())
            };
            result.push((a, time, s));
        }
    }
    result
}

/// Fetch the `HEAD` version of `path`, or `None` if it's untracked / not a repo.
pub fn head_text(path: &Path) -> Option<String> {
    let dir = path.parent()?;
    let name = path.file_name()?.to_str()?;
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .arg("show")
        .arg(format!("HEAD:./{name}"))
        .output()
        .ok()?;
    if output.status.success() {
        // Without a byte-order mark, as the editor has the text.
        String::from_utf8(output.stdout)
            .ok()
            .map(|t| t.strip_prefix('\u{feff}').map(String::from).unwrap_or(t))
    } else {
        None
    }
}

/// Move `marks` (from [`marks`] for `old`) onto `new`, one edit later,
/// without diffing against HEAD again: the markers after the edit stay on
/// their lines, and the edited lines are marked changed until the markers
/// are worked out again (off the UI thread).
pub fn shift_marks(marks: &mut Vec<Option<LineMark>>, old: &str, new: &str) {
    let Some([(first, c0), (old_last, c1), (new_last, nc1)]) =
        crate::syntax::edited_lines(old, new)
    else {
        return;
    };
    let new_count = new.split_inclusive('\n').count().max(1);
    if old_last >= marks.len() {
        marks.resize(new_count, None);
        return;
    }
    let fresh: Vec<Option<LineMark>> = if c0 == 0 && c1 == 0 && nc1 == 0 {
        // Whole lines in or out: the line after them is as it was.
        let mut lines = vec![Some(LineMark::Added); new_last - first];
        let kept = marks[old_last];
        lines.push(if old_last > first && kept.is_none() {
            Some(LineMark::Deleted)
        } else {
            kept
        });
        lines
    } else {
        let mut lines = vec![Some(LineMark::Modified)];
        lines.extend(std::iter::repeat_n(Some(LineMark::Added), new_last - first));
        lines
    };
    marks.splice(first..=old_last, fresh);
    marks.resize(new_count, None);
}

/// Compute per-line markers comparing `head` to `current`.
/// The returned vector has one slot per line of `current`.
pub fn marks(head: &str, current: &str, line_count: usize) -> Vec<Option<LineMark>> {
    let mut marks = vec![None; line_count.max(1)];
    let diff = TextDiff::from_lines(head, current);
    for op in diff.ops() {
        match *op {
            DiffOp::Insert {
                new_index, new_len, ..
            } => {
                for l in new_index..new_index + new_len {
                    if let Some(slot) = marks.get_mut(l) {
                        *slot = Some(LineMark::Added);
                    }
                }
            }
            DiffOp::Replace {
                new_index, new_len, ..
            } => {
                for l in new_index..new_index + new_len {
                    if let Some(slot) = marks.get_mut(l) {
                        *slot = Some(LineMark::Modified);
                    }
                }
            }
            DiffOp::Delete { new_index, .. } => {
                // Marked on the line that follows, unless it changed itself.
                if let Some(slot) = marks.get_mut(new_index) {
                    if slot.is_none() {
                        *slot = Some(LineMark::Deleted);
                    }
                }
            }
            DiffOp::Equal { .. } => {}
        }
    }
    marks
}

/// One run of changed lines between two versions of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    /// 0-based lines of the old text it replaces; empty for lines only added.
    pub old: std::ops::Range<usize>,
    /// 0-based lines of the new text; empty for lines only removed.
    pub new: std::ops::Range<usize>,
}

/// The hunk of `old` → `new` at `line` (0-based, in `new`): the changed lines
/// that include it, or lines removed just above it — where the gutter draws
/// its wedge.
pub fn hunk_at(old: &str, new: &str, line: usize) -> Option<Hunk> {
    let diff = TextDiff::from_lines(old, new);
    let hunks: Vec<Hunk> = diff
        .grouped_ops(0)
        .iter()
        .filter_map(|group| {
            let (first, last) = (group.first()?, group.last()?);
            Some(Hunk {
                old: first.old_range().start..last.old_range().end,
                new: first.new_range().start..last.new_range().end,
            })
        })
        .collect();
    hunks
        .iter()
        .find(|h| h.new.contains(&line))
        .or_else(|| {
            hunks
                .iter()
                .find(|h| h.new.is_empty() && h.new.start == line)
        })
        .cloned()
}

/// The byte range of `lines` (0-based) in `text`, newlines included.
pub fn line_bytes(text: &str, lines: std::ops::Range<usize>) -> std::ops::Range<usize> {
    let mut start = text.len();
    let mut end = text.len();
    let mut at = 0;
    for (i, line) in text.split_inclusive('\n').enumerate() {
        if i == lines.start {
            start = at;
        }
        if i == lines.end {
            end = at;
            break;
        }
        at += line.len();
    }
    start..end.max(start)
}

/// `target` with its lines `h.old` replaced by `source`'s lines `h.new`:
/// the hunk applied. Swap the texts and use [`Hunk::reversed`] to undo it.
pub fn apply_hunk(target: &str, source: &str, h: &Hunk) -> String {
    let at = line_bytes(target, h.old.clone());
    let with = &source[line_bytes(source, h.new.clone())];
    let mut out = String::with_capacity(target.len() + with.len());
    out.push_str(&target[..at.start]);
    out.push_str(with);
    out.push_str(&target[at.end..]);
    out
}

impl Hunk {
    /// The same hunk seen from the new text's side.
    pub fn reversed(&self) -> Hunk {
        Hunk {
            old: self.new.clone(),
            new: self.old.clone(),
        }
    }
}

/// What last moved HEAD, from the reflog at `reflog` (`.git/logs/HEAD`):
/// `checkout: moving from main to feature`, `commit: Fix totals`, … Reads
/// only the file's tail.
pub fn last_head_move(reflog: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(reflog).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(4096))).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    // The seek can land inside a line, even inside a character; the tail
    // after that point is all whole lines.
    let tail = String::from_utf8_lossy(&bytes);
    let line = tail.lines().rev().find(|l| !l.trim().is_empty())?;
    Some(line.split_once('\t')?.1.trim().to_string())
}

/// Whether a reflog message is a commit made here — HEAD moved on, the
/// checkout's files are the ones being worked on — rather than a checkout,
/// pull, merge, rebase or reset that brought other files in.
pub fn is_own_commit(message: &str) -> bool {
    ["commit:", "commit (amend):", "commit (initial):"]
        .iter()
        .any(|p| message.starts_with(p))
}

/// Whether the change at `line` (0-based) of `text` is in `index` as it is
/// in the editor: staged.
pub fn hunk_staged(index: &str, text: &str, line: usize) -> bool {
    hunk_at(index, text, line).is_none()
}

/// `index` with the change at `line` (0-based) of `text` taken back out —
/// those lines as `head` has them, the rest of the index as it is. `None`
/// when the index doesn't have that change.
pub fn unstage_hunk(head: &str, index: &str, text: &str, line: usize) -> Option<String> {
    if !hunk_staged(index, text, line) {
        return None;
    }
    // The staged lines are the editor's, so the line is found in the index
    // around them, whatever else is staged or not above it.
    let at = *crate::diff::follow_lines(text, index, &[line]).first()?;
    let h = hunk_at(head, index, at)?;
    Some(apply_hunk(index, head, &h.reversed()))
}

/// The file's content in the index (`git show :path`), or `None` when it
/// isn't in the index.
pub fn index_text(path: &Path) -> Option<String> {
    let (dir, name) = (path.parent()?, path.file_name()?.to_str()?);
    git_bytes(dir, &["show", &format!(":./{name}")])
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Put `text` in the index as the content of the file at `path`, leaving the
/// file itself alone: how one hunk is staged.
pub fn stage_text(path: &Path, text: &str) -> Result<(), String> {
    let dir = path.parent().ok_or("no directory")?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("no file name")?;
    // The editor's text has no byte-order mark; a file with one keeps it.
    let marked = index_text(path).is_some_and(|t| t.starts_with('\u{feff}'));
    let text = match marked && !text.starts_with('\u{feff}') {
        true => std::borrow::Cow::Owned(format!("\u{feff}{text}")),
        false => std::borrow::Cow::Borrowed(text),
    };
    // The index's paths are from the repository's top, whatever directory
    // git runs in: `app/Models/Order.php`, not `Order.php`.
    let top = PathBuf::from(git_out(dir, &["rev-parse", "--show-toplevel"])?);
    let rel = format!("{}{name}", git_out(dir, &["rev-parse", "--show-prefix"])?);
    let mut child = Command::new("git")
        .arg("-C")
        .arg(&top)
        .args(["hash-object", "-w", "--stdin", "--path", &rel])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().ok_or("no stdin")?;
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
    // Keep the mode the index has; a new file takes the one on disk.
    let mode = git_out(&top, &["ls-files", "-s", "--", &rel])
        .ok()
        .and_then(|l| l.split_whitespace().next().map(String::from))
        .unwrap_or_else(|| file_mode(path).to_string());
    run_git(
        &top,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("{mode},{id},{rel}"),
        ],
    )
}

/// `100755` for an executable file, else `100644`.
fn file_mode(path: &Path) -> &'static str {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0) {
            return "100755";
        }
    }
    let _ = path;
    "100644"
}

// ---- Reversible working-tree checkpoints (verify-fix loop) ------------------

/// A capture of the working tree at a point in time, used to run a reversible
/// experiment: apply changes, then restore exactly what was here before.
#[derive(Clone, Debug, PartialEq)]
pub struct Checkpoint {
    /// HEAD commit at capture time.
    pub head: String,
    /// A `git stash create` object of any tracked work-in-progress (empty if the
    /// tree was clean), re-applied on restore so the user's own WIP survives.
    pub stash: Option<String>,
    /// Untracked files present at capture time (relative paths). On restore,
    /// untracked files *not* in this set are removed as experiment artifacts.
    pub untracked: Vec<String>,
}

fn git_out(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn untracked_files(root: &Path) -> Vec<String> {
    git_bytes(root, &["ls-files", "-z", "--others", "--exclude-standard"])
        .map(|out| {
            out.split(|&b| b == 0)
                .filter(|p| !p.is_empty())
                .map(|p| String::from_utf8_lossy(p).into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// Stage exactly `paths` and commit them — one logical commit out of a larger
/// changeset. Anything already staged from other paths is left alone, so call
/// this with a clean index (see [`unstage_all`]).
pub fn commit_paths(root: &Path, paths: &[String], message: &str) -> Result<(), String> {
    if paths.is_empty() {
        return Err("nothing to commit".into());
    }
    for p in paths {
        // `--` guards paths that look like flags; `-A` also stages deletions.
        run_git(root, &["add", "-A", "--", &literal(p)])?;
    }
    run_git(root, &["commit", "-m", message])
}

/// Push `branch` and set its upstream (for a branch that doesn't exist remotely).
pub fn push_new_branch(root: &Path, branch: &str) -> Result<(), String> {
    run_git(root, &["push", "-u", "origin", branch])
}

/// Open a pull request with the GitHub CLI. Returns the PR URL.
pub fn create_pr(root: &Path, title: &str, body: &str) -> Result<String, String> {
    let out = Command::new("gh")
        .current_dir(root)
        .args(["pr", "create", "--title", title, "--body", body])
        .output()
        .map_err(|e| format!("gh not available: {e}"))?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        // gh prints the PR URL on the last line.
        Ok(s.lines().last().unwrap_or(&s).to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Largest untracked file inlined into a session diff before we treat it as
/// binary (keeps a review of generated assets from exploding).
const MAX_INLINE_UNTRACKED: usize = 256 * 1024;

/// Synthesize a “new file” unified diff for an untracked path, so it shows up in
/// a session diff without an index-mutating `git add -N`.
fn synth_new_file_diff(root: &Path, rel: &str) -> String {
    let Ok(bytes) = std::fs::read(root.join(rel)) else {
        return String::new();
    };
    let mut s =
        format!("diff --git a/{rel} b/{rel}\nnew file mode 100644\n--- /dev/null\n+++ b/{rel}\n");
    if bytes.contains(&0) || bytes.len() > MAX_INLINE_UNTRACKED {
        s.push_str(&format!("Binary files /dev/null and b/{rel} differ\n"));
        return s;
    }
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    s.push_str(&format!("@@ -0,0 +1,{} @@\n", lines.len()));
    for l in lines {
        s.push('+');
        s.push_str(l);
        s.push('\n');
    }
    s
}

/// The unified diff of the working tree against `head` — i.e. everything an agent
/// session changed since its [`checkpoint`]. Tracked changes come from
/// `git diff <head>`; untracked files are synthesized as new-file diffs.
pub fn diff_since(root: &Path, head: &str) -> Result<String, String> {
    let mut out = git_out(root, &["diff", head])?;
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    for rel in untracked_files(root) {
        out.push_str(&synth_new_file_diff(root, &rel));
    }
    Ok(out)
}

/// Capture the current working tree so it can be restored later. Non-destructive
/// (uses `git stash create`, which does not touch the working tree).
pub fn checkpoint(root: &Path) -> Result<Checkpoint, String> {
    let head = git_out(root, &["rev-parse", "HEAD"])?;
    // Nothing to stash is an answer; a failure is not that answer. Git can't
    // stash in the middle of a merge, and a restore that took the tree for
    // clean would throw away what is in it.
    let stash = Some(git_out(root, &["stash", "create"])?).filter(|s| !s.is_empty());
    Ok(Checkpoint {
        head,
        stash,
        untracked: untracked_files(root),
    })
}

/// Restore the working tree to a [`checkpoint`]: reset tracked files to the
/// captured HEAD, remove untracked files created since (experiment artifacts),
/// then re-apply the user's original WIP stash. Destructive by design.
pub fn restore_checkpoint(root: &Path, cp: &Checkpoint) -> Result<(), String> {
    run_git(root, &["reset", "--hard", &cp.head])?;
    // Remove untracked files that appeared after the checkpoint (e.g. an agent's
    // new migration), but keep the user's pre-existing untracked files.
    let before: std::collections::HashSet<String> = cp.untracked.iter().cloned().collect();
    for path in untracked_files(root) {
        if !before.contains(&path) {
            let _ = std::fs::remove_file(root.join(&path));
        }
    }
    if let Some(stash) = &cp.stash {
        // Re-apply the captured WIP. `stash create` made a commit object; apply
        // it without touching the stash list.
        run_git(root, &["stash", "apply", "--index", stash])
            .or_else(|_| run_git(root, &["stash", "apply", stash]))?;
    }
    Ok(())
}

// ---- Turn snapshots ----------------------------------------------------------
//
// What one agent turn changed, and undoing just that: the working tree is
// captured as a tree object before the turn and again after it. Capturing
// writes blobs and a tree to the object store and nothing else — not the
// index, not HEAD, not the stash — so it is safe while the user works.

/// `git` with a different index file.
fn git_with_index(root: &Path, index: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .env("GIT_INDEX_FILE", index)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// `git` whose output is bytes, not text (a file's contents).
fn git_bytes(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Untracked files bigger than this stay out of a snapshot: a database dump or
/// build artifact left in the tree would otherwise be hashed into the object
/// store on every turn.
const SNAPSHOT_MAX_UNTRACKED: u64 = 10 * 1024 * 1024;

/// The working tree as it is now, as a tree object: tracked files with their
/// current contents and untracked ones that aren't ignored, except untracked
/// files over [`SNAPSHOT_MAX_UNTRACKED`]. Built in a copy of the index, so the
/// real one is never touched.
pub fn snapshot_tree(root: &Path) -> Result<String, String> {
    let index = git_out(root, &["rev-parse", "--git-path", "index"])?;
    let index = root.join(index);
    // The clock alone isn't enough: macOS gives it to the microsecond, so two
    // snapshots at once (tests in parallel, two turns) got the same index,
    // and the second failed on the first one's lock.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = std::env::temp_dir().join(format!("e-turn-index-{}-{nanos}-{n}", std::process::id()));
    // A copy of the real index carries its stat cache: only files that changed
    // are hashed again.
    if index.is_file() {
        std::fs::copy(&index, &tmp).map_err(|e| e.to_string())?;
    }
    // The pathspecs go through a file: there can be any number of big files.
    let specs = tmp.with_extension("pathspec");
    let tree = std::fs::write(&specs, snapshot_pathspecs(root))
        .map_err(|e| e.to_string())
        .and_then(|_| {
            let from = format!("--pathspec-from-file={}", specs.display());
            git_with_index(root, &tmp, &["add", "-A", &from, "--pathspec-file-nul"])
        })
        .and_then(|_| git_with_index(root, &tmp, &["write-tree"]));
    let _ = std::fs::remove_file(&tmp);
    let _ = std::fs::remove_file(&specs);
    tree
}

/// NUL-separated pathspecs for a snapshot: the whole tree, less the untracked
/// files that are too big to take along.
fn snapshot_pathspecs(root: &Path) -> Vec<u8> {
    let mut specs = b".\0".to_vec();
    let untracked =
        git_bytes(root, &["ls-files", "-z", "--others", "--exclude-standard"]).unwrap_or_default();
    for path in untracked.split(|b| *b == 0).filter(|p| !p.is_empty()) {
        let rel = String::from_utf8_lossy(path);
        let big = std::fs::metadata(root.join(rel.as_ref()))
            .is_ok_and(|m| m.len() > SNAPSHOT_MAX_UNTRACKED);
        if big {
            specs.extend_from_slice(b":(exclude,literal)");
            specs.extend_from_slice(path);
            specs.push(0);
        }
    }
    specs
}

/// One file a turn changed, with its line counts (both 0 for a binary file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeChange {
    pub path: String,
    pub added: u32,
    pub removed: u32,
}

/// The files that differ between two snapshots.
pub fn tree_changes(root: &Path, before: &str, after: &str) -> Result<Vec<TreeChange>, String> {
    let out = git_bytes(
        root,
        &["diff", "--numstat", "-z", "--no-renames", before, after],
    )?;
    let text = String::from_utf8_lossy(&out);
    Ok(text
        .split('\0')
        .filter(|e| !e.is_empty())
        .filter_map(|e| {
            let mut parts = e.splitn(3, '\t');
            let added = parts.next()?.parse().unwrap_or(0);
            let removed = parts.next()?.parse().unwrap_or(0);
            let path = parts.next()?.to_string();
            Some(TreeChange {
                path,
                added,
                removed,
            })
        })
        .collect())
}

/// The unified diff between two snapshots.
pub fn tree_diff(root: &Path, before: &str, after: &str) -> Result<String, String> {
    let out = git_bytes(root, &["diff", "--no-renames", before, after])?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// What undoing a turn did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UndoReport {
    /// Put back as they were before the turn (or removed, if it created them).
    pub restored: Vec<String>,
    /// Left alone: changed again since the turn, so undoing would lose that.
    pub skipped: Vec<String>,
}

/// `(mode, blob)` of `path` in `tree`, or `None` when it isn't there.
fn entry_in(root: &Path, tree: &str, path: &str) -> Option<(String, String)> {
    let out = git_out(root, &["ls-tree", tree, "--", path]).ok()?;
    let (meta, _) = out.split_once('\t')?;
    let mut it = meta.split_whitespace();
    let mode = it.next()?.to_string();
    let _kind = it.next()?;
    let sha = it.next()?.to_string();
    Some((mode, sha))
}

/// Put `paths` back as they were in `before` — but only those still exactly
/// as `after` left them. A file changed again since (by the user, or a later
/// turn) is skipped, never overwritten.
pub fn undo_tree_change(
    root: &Path,
    before: &str,
    after: &str,
    paths: &[String],
) -> Result<UndoReport, String> {
    let mut report = UndoReport::default();
    for path in paths {
        let file = root.join(path);
        let now = if file.is_file() {
            Some(git_out(root, &["hash-object", "--", path])?)
        } else {
            None
        };
        let then = entry_in(root, after, path).map(|(_, sha)| sha);
        if now != then {
            report.skipped.push(path.clone());
            continue;
        }
        match entry_in(root, before, path) {
            Some((mode, sha)) => {
                let bytes = git_bytes(root, &["cat-file", "blob", &sha])?;
                if let Some(dir) = file.parent() {
                    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                }
                std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let bits = if mode == "100755" { 0o755 } else { 0o644 };
                    let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(bits));
                }
            }
            // The turn created it: undoing removes it.
            None => {
                let _ = std::fs::remove_file(&file);
            }
        }
        report.restored.push(path.clone());
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::{
        apply_hunk, diff, git_dir, hunk_at, line_bytes, marks, parse_status_z, parse_worktrees,
        DiffKind, Hunk, LineMark,
    };

    /// `.git` as a folder, as a worktree's `gitdir:` file (absolute or
    /// relative), and missing.
    #[test]
    fn git_dir_follows_a_worktrees_git_file() {
        let dir = std::env::temp_dir().join(format!("e-git-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("repo");
        let wt = dir.join("wt");
        std::fs::create_dir_all(repo.join(".git/worktrees/wt/logs")).unwrap();
        std::fs::create_dir_all(&wt).unwrap();
        assert_eq!(git_dir(&repo), Some(repo.join(".git")));
        assert_eq!(git_dir(&wt), None);

        let linked = repo.join(".git/worktrees/wt");
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", linked.display())).unwrap();
        assert_eq!(git_dir(&wt), Some(linked.clone()));

        std::fs::write(wt.join(".git"), "gitdir: ../repo/.git/worktrees/wt\n").unwrap();
        let found = git_dir(&wt).unwrap();
        assert_eq!(
            found.canonicalize().unwrap(),
            linked.canonicalize().unwrap()
        );

        std::fs::write(wt.join(".git"), "not a gitdir line\n").unwrap();
        assert_eq!(git_dir(&wt), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The real thing: `git worktree add` writes a `.git` file that leads to
    /// the folder with the worktree's own `HEAD` and reflog.
    #[test]
    fn git_dir_of_a_real_worktree_has_its_head() {
        let dir = std::env::temp_dir().join(format!("e-git-dir-wt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .args(["-c", "user.name=e", "-c", "user.email=e@example.com"])
                .args(args)
                .current_dir(&repo)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q"]);
        git(&["commit", "-q", "--allow-empty", "-m", "first"]);
        git(&["worktree", "add", "-q", "-b", "side", "../wt"]);
        let wt = dir.join("wt");
        assert!(wt.join(".git").is_file());
        let gd = git_dir(&wt).expect("the worktree's git dir");
        assert!(gd.join("HEAD").is_file(), "{}", gd.display());
        assert!(gd.join("index").is_file(), "{}", gd.display());
        assert_ne!(
            gd.canonicalize().unwrap(),
            repo.join(".git").canonicalize().unwrap()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn status_leaves_the_index_alone() {
        let dir = std::env::temp_dir().join(format!("e-git-status-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .args(["-c", "user.name=e", "-c", "user.email=e@example.com"])
                .args(args)
                .current_dir(&dir)
                .output()
                .unwrap()
        };
        git(&["init", "-q"]);
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        git(&["add", "a.txt"]);
        git(&["commit", "-qm", "a"]);
        // Touch the file without changing it: a plain status would refresh
        // the index's stat cache and write the index.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        let before = std::fs::metadata(dir.join(".git/index"))
            .unwrap()
            .modified()
            .unwrap();
        assert!(super::status(&dir).is_empty());
        let after = std::fs::metadata(dir.join(".git/index"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(before, after, "status wrote the index");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn status_keeps_spaces_non_ascii_and_the_new_side_of_a_rename() {
        let out = " M lang/nb/bøker.php\0?? notes with space.md\0R  new name.php\0old.php\0";
        let entries = parse_status_z(out.as_bytes());
        let got: Vec<(char, char, &str)> = entries
            .iter()
            .map(|e| (e.index, e.worktree, e.path.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                (' ', 'M', "lang/nb/bøker.php"),
                ('R', ' ', "new name.php"),
                ('?', '?', "notes with space.md"),
            ]
        );
    }

    #[test]
    fn the_hunk_at_a_line_covers_its_run_of_changes() {
        let old = "a\nb\nc\nd\ne\n";
        let new = "a\nB\nC\nd\nx\ne\n";
        assert_eq!(
            hunk_at(old, new, 2),
            Some(Hunk {
                old: 1..3,
                new: 1..3
            })
        );
        assert_eq!(
            hunk_at(old, new, 4),
            Some(Hunk {
                old: 4..4,
                new: 4..5
            })
        );
        assert_eq!(hunk_at(old, new, 0), None);
        assert_eq!(hunk_at(old, new, 3), None);
    }

    #[test]
    fn a_removal_is_found_on_the_line_below_it() {
        let old = "a\nb\nc\n";
        let new = "a\nc\n";
        assert_eq!(
            hunk_at(old, new, 1),
            Some(Hunk {
                old: 1..2,
                new: 1..1
            })
        );
    }

    #[test]
    fn a_hunk_applies_one_way_and_reverts_the_other() {
        let old = "a\nb\nc\nd\ne\n";
        let new = "a\nB\nc\nd\nx\ne\n";
        // Staging the second hunk only: the first stays as it was.
        let h = hunk_at(old, new, 4).unwrap();
        assert_eq!(apply_hunk(old, new, &h), "a\nb\nc\nd\nx\ne\n");
        // Reverting the first only.
        let h = hunk_at(old, new, 1).unwrap();
        assert_eq!(apply_hunk(new, old, &h.reversed()), "a\nb\nc\nd\nx\ne\n");
        // A removal comes back.
        let h = hunk_at("a\nb\nc\n", "a\nc\n", 1).unwrap();
        assert_eq!(
            apply_hunk("a\nc\n", "a\nb\nc\n", &h.reversed()),
            "a\nb\nc\n"
        );
    }

    #[test]
    fn the_last_line_needs_no_newline() {
        let old = "a\nb";
        let new = "a\nB";
        let h = hunk_at(old, new, 1).unwrap();
        assert_eq!(line_bytes(new, h.new.clone()), 2..3);
        assert_eq!(apply_hunk(new, old, &h.reversed()), "a\nb");
        // Lines added at the end of a file.
        let h = hunk_at("a\n", "a\nb\n", 1).unwrap();
        assert_eq!(apply_hunk("a\n", "a\nb\n", &h), "a\nb\n");
    }

    #[test]
    fn a_detached_head_is_not_a_branch() {
        let out = "(HEAD detached at 84ff7f6)\nrefs/heads/main\nrefs/heads/feat/x\n";
        assert_eq!(super::parse_branches(out), vec!["main", "feat/x"]);
    }

    #[test]
    fn conflicts_are_neither_staged_nor_changes() {
        let e = |x: char, y: char| super::StatusEntry {
            path: "a".into(),
            index: x,
            worktree: y,
        };
        for (x, y) in [
            ('U', 'U'),
            ('A', 'A'),
            ('D', 'D'),
            ('A', 'U'),
            ('U', 'D'),
            ('U', 'A'),
            ('D', 'U'),
        ] {
            let c = e(x, y);
            assert!(c.is_conflicted(), "{x}{y}");
            assert!(!c.is_staged() && !c.is_unstaged(), "{x}{y}");
            assert_eq!(c.badge(), '!');
        }
        let u = e('?', '?');
        assert!(!u.is_conflicted() && u.is_unstaged() && !u.is_staged());
        assert_eq!(u.badge(), 'U');
        let m = e('M', 'M');
        assert!(!m.is_conflicted() && m.is_staged() && m.is_unstaged());
    }

    #[test]
    fn worktrees_are_read_with_their_branches() {
        let out = "worktree /code/app\nHEAD 1111\nbranch refs/heads/main\n\n\
                   worktree /wt/app/e-agent-1028-120000\nHEAD 2222\nbranch refs/heads/e/agent-1028-120000\n\n\
                   worktree /wt/app/bisect\nHEAD 3333\ndetached\n";
        assert_eq!(
            parse_worktrees(out),
            [
                (PathBuf::from("/code/app"), "main".to_string()),
                (
                    PathBuf::from("/wt/app/e-agent-1028-120000"),
                    "e/agent-1028-120000".to_string()
                ),
            ]
        );
    }

    #[test]
    fn diff_marks_changes() {
        let head = "a\nb\nc\n";
        let cur = "a\nB\nc\nd\n";
        let m = marks(head, cur, 4);
        assert_eq!(m[0], None);
        assert_eq!(m[1], Some(LineMark::Modified));
        assert_eq!(m[3], Some(LineMark::Added));
    }

    #[test]
    fn a_deletion_marks_the_line_after_it() {
        let m = marks(
            "a
b
c
", "a
c
", 2,
        );
        assert_eq!(m, [None, Some(LineMark::Deleted)]);
    }

    #[test]
    fn diff_lines_have_signs() {
        let d = diff("x\ny\n", "x\nY\n");
        assert!(d
            .iter()
            .any(|l| l.kind == DiffKind::Removed && l.text == "y"));
        assert!(d.iter().any(|l| l.kind == DiffKind::Added && l.text == "Y"));
    }

    use super::{
        checkpoint, git_out, restore_checkpoint, snapshot_tree, tree_changes, tree_diff,
        undo_tree_change, SNAPSHOT_MAX_UNTRACKED,
    };
    use super::{hunk_staged, index_text, stage_text, unstage_hunk};
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        assert!(ok, "git {args:?} failed");
    }

    fn init_repo(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("e-ckpt-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q"]);
        git(&dir, &["config", "user.email", "t@example.com"]);
        git(&dir, &["config", "user.name", "Test"]);
        git(&dir, &["config", "commit.gpgsign", "false"]);
        dir
    }

    #[test]
    fn checkpoint_reverts_agent_changes() {
        let dir = init_repo("revert");
        std::fs::write(dir.join("a.txt"), "one").unwrap();
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "init"]);

        let cp = checkpoint(&dir).unwrap();

        // Simulate an experiment: modify a tracked file + add a new one.
        std::fs::write(dir.join("a.txt"), "changed-by-agent").unwrap();
        std::fs::write(dir.join("migration.txt"), "CREATE INDEX").unwrap();

        restore_checkpoint(&dir, &cp).unwrap();

        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "one");
        assert!(
            !dir.join("migration.txt").exists(),
            "agent-created untracked file should be removed"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn diff_since_covers_tracked_and_untracked() {
        use super::diff_since;
        let dir = init_repo("diffsince");
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "init"]);

        let cp = checkpoint(&dir).unwrap();

        // A tracked edit and a brand-new (untracked) file, like an agent session.
        std::fs::write(dir.join("a.txt"), "two\n").unwrap();
        std::fs::create_dir_all(dir.join("database/migrations")).unwrap();
        std::fs::write(
            dir.join("database/migrations/2026_add_x.php"),
            "<?php\n// new\n",
        )
        .unwrap();

        let d = diff_since(&dir, &cp.head).unwrap();

        // Tracked modification.
        assert!(d.contains("diff --git a/a.txt b/a.txt"), "{d}");
        assert!(d.contains("-one") && d.contains("+two"), "{d}");
        // Untracked file synthesized as a new-file diff.
        assert!(
            d.contains("diff --git a/database/migrations/2026_add_x.php"),
            "{d}"
        );
        assert!(d.contains("new file mode"), "{d}");
        assert!(d.contains("+// new"), "{d}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Nuxt's and Next's file names are patterns to git.
    #[test]
    fn a_name_with_brackets_is_only_that_file() {
        use super::{discard, restore_from, stage, unstage};
        let dir = init_repo("brackets");
        let all = ["pages/[id].vue", "pages/i.vue", "pages/d.vue"];
        std::fs::create_dir_all(dir.join("pages")).unwrap();
        let write = |text: &str| all.map(|f| std::fs::write(dir.join(f), text).unwrap());
        let read = || all.map(|f| std::fs::read_to_string(dir.join(f)).unwrap());
        write("old");
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "init"]);
        write("mine");
        discard(&dir, all[0]).unwrap();
        assert_eq!(read(), ["old", "mine", "mine"]);
        write("mine");
        let staged = || super::git_out(&dir, &["diff", "--cached", "--name-only"]).unwrap();
        stage(&dir, all[0]).unwrap();
        assert_eq!(staged(), all[0]);
        unstage(&dir, all[0]).unwrap();
        assert_eq!(staged(), "");
        // Back to HEAD even when it was staged, which `discard` stops at.
        stage(&dir, all[0]).unwrap();
        assert_eq!(restore_from(&dir, "HEAD", all[0]), Ok(true));
        assert_eq!(read(), ["old", "mine", "mine"]);
        // A new file leaves the index and stays on disk.
        std::fs::write(dir.join("new.txt"), "n").unwrap();
        stage(&dir, "new.txt").unwrap();
        assert_eq!(restore_from(&dir, "HEAD", "new.txt"), Ok(false));
        assert_eq!(staged(), "");
        assert!(dir.join("new.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A merge half done can't be stashed, so there is no way back to it.
    #[test]
    fn no_checkpoint_in_the_middle_of_a_merge() {
        let dir = init_repo("merge");
        let write = |t: &str| std::fs::write(dir.join("a.txt"), t).unwrap();
        write("o");
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "o"]);
        git(&dir, &["checkout", "-q", "-b", "other"]);
        write("b");
        git(&dir, &["commit", "-q", "-am", "b"]);
        git(&dir, &["checkout", "-q", "-"]);
        write("a");
        git(&dir, &["commit", "-q", "-am", "a"]);
        assert!(super::run_git(&dir, &["merge", "other"]).is_err());
        write("resolved");
        assert!(checkpoint(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_byte_order_mark_is_not_a_change_and_survives_staging() {
        use super::{head_text, index_text, stage_text};
        let dir = init_repo("bom");
        let file = dir.join("a.php");
        std::fs::write(&file, "\u{feff}one\n").unwrap();
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "init"]);
        assert_eq!(head_text(&file).as_deref(), Some("one\n"));
        stage_text(&file, "two\n").unwrap();
        assert_eq!(index_text(&file).as_deref(), Some("\u{feff}two\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn checkpoint_preserves_preexisting_wip() {
        let dir = init_repo("wip");
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "init"]);

        // The user already has uncommitted work when the experiment starts.
        std::fs::write(dir.join("a.txt"), "user-wip\n").unwrap();
        let cp = checkpoint(&dir).unwrap();
        assert!(
            cp.stash.is_some(),
            "WIP should be captured as a stash object"
        );

        // Agent changes on top, plus a new file.
        std::fs::write(dir.join("a.txt"), "agent\n").unwrap();
        std::fs::write(dir.join("new.txt"), "x").unwrap();

        restore_checkpoint(&dir, &cp).unwrap();

        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "user-wip\n",
            "the user's original WIP should be restored"
        );
        assert!(!dir.join("new.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_turn_is_captured_without_touching_the_index_and_undone_file_by_file() {
        let dir = init_repo("turn");
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        std::fs::write(dir.join(".gitignore"), "ignored.log\n").unwrap();
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-qm", "init"]);
        // Work in progress the user has, staged and not.
        std::fs::write(dir.join("a.txt"), "one\nuser wip\n").unwrap();
        std::fs::write(dir.join("notes.txt"), "mine\n").unwrap();
        git(&dir, &["add", "notes.txt"]);
        let index_before = std::fs::read(dir.join(".git/index")).unwrap();

        let before = snapshot_tree(&dir).unwrap();
        // The turn: edits a.txt, creates b.txt, deletes notes.txt, writes an
        // ignored log.
        std::fs::write(dir.join("a.txt"), "one\nuser wip\nagent\n").unwrap();
        std::fs::write(dir.join("b.txt"), "new\n").unwrap();
        std::fs::remove_file(dir.join("notes.txt")).unwrap();
        std::fs::write(dir.join("ignored.log"), "noise").unwrap();
        let after = snapshot_tree(&dir).unwrap();

        assert_eq!(std::fs::read(dir.join(".git/index")).unwrap(), index_before);
        let changes = tree_changes(&dir, &before, &after).unwrap();
        let paths: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["a.txt", "b.txt", "notes.txt"]);
        assert_eq!((changes[0].added, changes[0].removed), (1, 0));
        assert!(tree_diff(&dir, &before, &after).unwrap().contains("+agent"));

        // The user changes b.txt again after the turn: undo leaves it alone.
        std::fs::write(dir.join("b.txt"), "new\nedited by me\n").unwrap();
        let all: Vec<String> = changes.iter().map(|c| c.path.clone()).collect();
        let report = undo_tree_change(&dir, &before, &after, &all).unwrap();
        assert_eq!(report.restored, ["a.txt", "notes.txt"]);
        assert_eq!(report.skipped, ["b.txt"]);
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "one\nuser wip\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("notes.txt")).unwrap(),
            "mine\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("b.txt")).unwrap(),
            "new\nedited by me\n"
        );
        // Undo of a created file that is still as the turn left it removes it.
        std::fs::write(dir.join("b.txt"), "new\n").unwrap();
        let report = undo_tree_change(&dir, &before, &after, &["b.txt".to_string()]).unwrap();
        assert_eq!(report.restored, ["b.txt"]);
        assert!(!dir.join("b.txt").exists());
        assert_eq!(std::fs::read(dir.join(".git/index")).unwrap(), index_before);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_big_untracked_file_stays_out_of_a_snapshot() {
        let dir = init_repo("big");
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-qm", "init"]);
        // A dump left in the tree, named so a pathspec would read it as a glob.
        let dump = vec![b'x'; SNAPSHOT_MAX_UNTRACKED as usize + 1];
        std::fs::write(dir.join("dump [*].sql"), &dump).unwrap();
        std::fs::write(dir.join("small.txt"), "kept\n").unwrap();

        let tree = snapshot_tree(&dir).unwrap();
        let files = git_out(&dir, &["ls-tree", "-r", "--name-only", &tree]).unwrap();
        let files: Vec<&str> = files.lines().collect();
        assert_eq!(files, ["a.txt", "small.txt"]);
        // And it was never hashed into the object store.
        let dump_id = git_out(&dir, &["hash-object", "dump [*].sql"]).unwrap();
        assert!(git_out(&dir, &["cat-file", "-e", &dump_id]).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_last_head_move_is_read_from_the_reflog() {
        let dir = std::env::temp_dir().join(format!("e-reflog-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("HEAD");
        let zero = "0".repeat(40);
        let line = |msg: &str| format!("{zero} {zero} Me <me@x> 1761740000 +0100\t{msg}\n");
        std::fs::write(
            &log,
            format!(
                "{}{}",
                line("commit: Fix totals"),
                line("checkout: moving from main to feature")
            ),
        )
        .unwrap();
        let last = super::last_head_move(&log).unwrap();
        assert_eq!(last, "checkout: moving from main to feature");
        assert!(!super::is_own_commit(&last));
        assert!(super::is_own_commit("commit (amend): Fix totals"));
        assert!(!super::is_own_commit("commit (merge): Merge branch x"));
        assert!(!super::is_own_commit("pull: Fast-forward"));
        assert_eq!(super::last_head_move(&dir.join("none")), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_staged_hunk_comes_out_alone_and_in_its_place() {
        let head = "a\nb\nc\nd\ne\nf\n";
        // Line 1 changed and staged; a line added at the top, not staged; a
        // removal (of `e`) staged too.
        let index = "a\nB\nc\nd\nf\n";
        let text = "top\na\nB\nc\nd\nf\n";
        assert!(hunk_staged(index, text, 2));
        assert!(!hunk_staged(index, text, 0));
        assert_eq!(
            unstage_hunk(head, index, text, 2).as_deref(),
            Some("a\nb\nc\nd\nf\n")
        );
        // The removal's wedge sits on the line after it.
        assert_eq!(
            unstage_hunk(head, index, text, 5).as_deref(),
            Some("a\nB\nc\nd\ne\nf\n")
        );
        assert_eq!(unstage_hunk(head, index, text, 0), None);
    }

    #[test]
    fn one_hunk_is_staged_and_the_file_is_left_alone() {
        let dir = init_repo("stage");
        std::fs::write(dir.join("a.txt"), "a\nb\nc\nd\ne\n").unwrap();
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-qm", "init"]);
        let now = "a\nB\nc\nd\nx\ne\n";
        std::fs::write(dir.join("a.txt"), now).unwrap();
        let file = dir.join("a.txt");

        let index = index_text(&file).unwrap();
        let h = hunk_at(&index, now, 4).unwrap();
        stage_text(&file, &apply_hunk(&index, now, &h)).unwrap();

        assert_eq!(index_text(&file).unwrap(), "a\nb\nc\nd\nx\ne\n");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), now);
        // What's left unstaged is the other hunk.
        let index = index_text(&file).unwrap();
        assert!(hunk_staged(&index, now, 4));
        assert!(!hunk_staged(&index, now, 1));

        // Unstaged again: the index is back at HEAD for those lines, and the
        // file is still left alone.
        let head = "a\nb\nc\nd\ne\n";
        assert_eq!(unstage_hunk(head, &index, now, 1), None);
        let back = unstage_hunk(head, &index, now, 4).unwrap();
        stage_text(&file, &back).unwrap();
        assert_eq!(index_text(&file).unwrap(), head);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), now);

        // A new file has no index entry until a hunk of it is staged — and
        // one in a subdirectory goes in under its path from the top.
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let script = dir.join("bin/new.sh");
        std::fs::write(&script, "echo\n").unwrap();
        assert_eq!(index_text(&script), None);
        stage_text(&script, "echo\n").unwrap();
        assert_eq!(index_text(&script).unwrap(), "echo\n");
        let staged = git_out(&dir, &["diff", "--cached", "--name-only"]).unwrap();
        assert!(staged.lines().any(|l| l == "bin/new.sh"), "{staged}");
        std::fs::remove_dir_all(&dir).ok();
    }
}
