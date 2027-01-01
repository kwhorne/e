//! Agent **session review**: after an agent changes N files, review the whole
//! changeset locally — risk-ranked, hunk-by-hunk, revertible — instead of
//! pushing and reviewing on GitHub.
//!
//! The diff model and risk ranking are the pure [`e_review`] crate; this module
//! is the `AppState` orchestration (running git, reverting a file, wiring the
//! panel). The panel lives in [`crate::review_view`].

use std::path::PathBuf;

use e_review::flags::{self, Flag};
use e_review::ship::{ship_verdict, ShipCheck, ShipVerdict, TestStatus};
use e_review::{changeset_from_diff, commits, ChangeKind};
use floem::ext_event::create_ext_action;
use floem::reactive::{SignalGet, SignalUpdate, SignalWith};

use crate::state::{AppState, TddStatus};

/// Controller methods the changeset touches that hand a signed-in user a
/// model by its id without checking it is theirs (see
/// [`e_laravel::authz`]). Blocking: reads the changed controllers.
/// The project's rules a changeset breaks where it changed: `repo` is the
/// repository its paths are from, `project` the root the rules' are.
pub(crate) fn rule_flags(
    rules: &e_review::rules::Rules,
    cs: &e_review::Changeset,
    repo: &std::path::Path,
    project: &std::path::Path,
) -> Vec<Flag> {
    rule_flags_reading(rules, cs, repo, project, |p| {
        std::fs::read_to_string(repo.join(p)).ok()
    })
}

/// [`rule_flags`], with the changed files read by `read` (a pull request's
/// are in a commit, not on disk).
pub(crate) fn rule_flags_reading(
    rules: &e_review::rules::Rules,
    cs: &e_review::Changeset,
    repo: &std::path::Path,
    project: &std::path::Path,
    read: impl Fn(&str) -> Option<String>,
) -> Vec<Flag> {
    if rules.is_empty() {
        return Vec::new();
    }
    e_review::rules::review_flags(
        rules,
        cs,
        |p| {
            let rel = repo.join(p);
            let rel = rel.strip_prefix(project).ok()?;
            Some(
                rel.components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/"),
            )
        },
        read,
    )
}

pub(crate) fn unchecked_lookup_flags(
    project: &std::path::Path,
    cs: &e_review::Changeset,
    routes: &[e_laravel::laravel::RouteInfo],
    read: impl Fn(&str) -> Option<String>,
) -> Vec<Flag> {
    let controllers: Vec<&e_review::FileChange> = cs
        .files
        .iter()
        .filter(|f| f.path.contains("app/Http/Controllers/") && f.path.ends_with(".php"))
        .collect();
    if controllers.is_empty() || routes.is_empty() {
        return Vec::new();
    }
    let checker = e_laravel::authz::Project::new(project);
    let mut out = Vec::new();
    for f in controllers {
        let Some(src) = read(&f.path) else {
            continue;
        };
        // 1-based new-file lines the change added.
        let touched: Vec<usize> = f
            .hunks
            .iter()
            .flat_map(|h| {
                let mut n = h.new_start;
                let mut lines = Vec::new();
                for l in &h.lines {
                    match l.as_bytes().first() {
                        Some(b'+') => {
                            lines.push(n);
                            n += 1;
                        }
                        Some(b'-') => {}
                        _ => n += 1,
                    }
                }
                lines
            })
            .collect();
        for finding in checker.scan(&src, routes) {
            let (from, to) = (finding.line + 1, finding.end_line + 1);
            if touched.iter().any(|l| (from..=to).contains(l)) {
                out.push(Flag {
                    path: f.path.clone(),
                    line: from,
                    severity: flags::Severity::Warn,
                    code: "unchecked-lookup",
                    message: finding.message(),
                });
            }
        }
    }
    out
}

/// Put `path` back as it was before the `turn`, or else in `base`.
fn revert_file(
    root: &std::path::Path,
    base: &str,
    turn: Option<&(String, String)>,
    path: &str,
    old_path: Option<&str>,
) -> Result<(), String> {
    use e_core::git;
    let mut paths = vec![path.to_string()];
    paths.extend(old_path.map(String::from));
    if let Some((before, after)) = turn {
        let report = git::undo_tree_change(root, before, after, &paths)?;
        return match report.skipped.first() {
            Some(p) => Err(format!("{p} has changed since that turn")),
            None => Ok(()),
        };
    }
    // The old name of a renamed file first: then there is a copy of it again.
    for p in paths.iter().rev() {
        let file = root.join(p);
        if !git::restore_from(root, base, p)? && file.symlink_metadata().is_ok() {
            crate::platform::trash(&file)?;
        }
    }
    Ok(())
}

impl AppState {
    /// Remember where the current agent session started, so the review shows
    /// exactly what the session changed. Called when an agent is started.
    pub fn mark_review_session(&self) {
        let Some(root) = self.agent_repo_root() else {
            return;
        };
        if let Ok(cp) = e_core::git::checkpoint(&root) {
            self.review.base.set(Some(cp.head));
        }
    }

    /// The repository root for the open project, if it is a git repo.
    pub(crate) fn repo_root_path(&self) -> Option<PathBuf> {
        e_core::git::repo_root(&self.root.get_untracked())
    }

    pub fn toggle_review(&self) {
        let open = !self.review.open.get_untracked();
        self.review.open.set(open);
        // Opened by hand, it reviews the session, not a turn or a pull request.
        self.review.turn.set(None);
        if self.review.pr.get_untracked().is_some() {
            self.review.pr.set(None);
            self.review.pr_note.set(None);
            self.review.changeset.set(e_review::Changeset::default());
        }
        self.review.picking.set(false);
        if open {
            self.refresh_review();
        }
    }

    /// Re-read the session diff and rebuild the changeset (keeping sign-offs).
    pub fn refresh_review(&self) {
        if self.review.busy.get_untracked() {
            return;
        }
        if let Some(pr) = self.review.pr.get_untracked() {
            self.refresh_pull_review(pr);
            return;
        }
        let Some(root) = self.agent_repo_root() else {
            Self::notify("Session review needs a git repository");
            return;
        };
        // Without a session checkpoint, review everything uncommitted — which is
        // also what you want when the agent ran outside the editor.
        let base = self
            .review
            .base
            .get_untracked()
            .unwrap_or_else(|| "HEAD".to_string());

        self.review.busy.set(true);
        let cs_sig = self.review.changeset;
        let busy = self.review.busy;
        let selected = self.review.selected;
        let flags_sig = self.review.flags;
        let routes = self
            .project
            .laravel
            .get_untracked()
            .map(|d| d.all_routes.clone())
            .unwrap_or_default();
        let project = self.root.get_untracked();
        let rules = self.project.rules.get_untracked();
        let rules_root = self.agent_project_root();
        let (load, asked) = (self.review.load, self.review.load.get_untracked());
        let send = create_ext_action(self.cx, move |res: Result<(String, Vec<Flag>), String>| {
            if load.get_untracked() != asked {
                return;
            }
            busy.set(false);
            match res {
                Ok((diff, unchecked)) => {
                    let mut fresh = changeset_from_diff(&diff);
                    cs_sig.with_untracked(|old| fresh.carry_reviewed_from(old));
                    let mut all = flags::scan_changeset(&fresh);
                    all.extend(unchecked);
                    all.sort_by(|a, b| {
                        b.severity
                            .cmp(&a.severity)
                            .then(a.path.cmp(&b.path))
                            .then(a.line.cmp(&b.line))
                    });
                    flags_sig.set(all);
                    // Keep the selection if that file is still in the changeset.
                    let keep = selected
                        .get_untracked()
                        .filter(|p| fresh.get(p).is_some())
                        .or_else(|| fresh.files.first().map(|f| f.path.clone()));
                    selected.set(keep);
                    cs_sig.set(fresh);
                }
                Err(e) => Self::notify(&format!("Review failed: {e}")),
            }
        });
        let turn = self.review.turn.get_untracked();
        std::thread::spawn(move || {
            let diff = match &turn {
                Some((before, after)) => e_core::git::tree_diff(&root, before, after),
                None => e_core::git::diff_since(&root, &base),
            };
            send(diff.map(|diff| {
                let cs = changeset_from_diff(&diff);
                let mut unchecked = unchecked_lookup_flags(&project, &cs, &routes, |p| {
                    std::fs::read_to_string(root.join(p)).ok()
                });
                let example = std::fs::read_to_string(project.join(".env.example")).ok();
                unchecked.extend(flags::env_example_flags(&cs, example.as_deref()));
                unchecked.extend(rule_flags(&rules, &cs, &root, &rules_root));
                (diff, unchecked)
            }))
        });
    }

    pub fn review_select(&self, path: String) {
        self.review.selected.set(Some(path));
    }

    /// Sign a file off (or un-sign it).
    pub fn review_mark(&self, path: &str, reviewed: bool) {
        self.review
            .changeset
            .update(|cs| cs.mark_reviewed(path, reviewed));
    }

    /// Mark the selected file reviewed and jump to the next one needing review.
    pub fn review_mark_and_next(&self) {
        let Some(path) = self.review.selected.get_untracked() else {
            return;
        };
        self.review_mark(&path, true);
        let next = self
            .review
            .changeset
            .with_untracked(|cs| cs.next_unreviewed(Some(&path)).map(|f| f.path.clone()));
        if let Some(next) = next {
            self.review.selected.set(Some(next));
        }
    }

    /// Open the selected/〈path〉 file in the editor at the first changed line.
    pub fn review_open_file(&self, path: &str) {
        let Some(root) = self.agent_repo_root() else {
            return;
        };
        let line = self.review.changeset.with_untracked(|cs| {
            cs.get(path)
                .and_then(|f| f.hunks.first().map(|h| h.new_start))
                .unwrap_or(1)
        });
        let abs = root.join(path);
        if abs.is_file() {
            self.jump_to_line(&abs, line, 1);
        }
    }

    /// Undo one file of the review, once asked: back to how it was before, or
    /// to the Trash when it wasn't there. The review lists everything that
    /// isn't committed, so either can be the user's own work.
    pub fn review_revert_file(&self, path: &str) {
        let state = *self;
        let Some(file) = self
            .review
            .changeset
            .with_untracked(|cs| cs.get(path).cloned())
        else {
            return;
        };
        let name = path.rsplit('/').next().unwrap_or(path);
        let turn = self.review.turn.get_untracked();
        let (title, detail, action) = match (&turn, file.kind) {
            (Some(_), _) => (
                format!("Undo this turn's changes to “{name}”?"),
                "It goes back to how it was before the turn.",
                "Undo",
            ),
            (None, ChangeKind::Added) => (
                format!("Delete “{name}”?"),
                "It wasn't there before, so there is nothing to go back to: it goes to the Trash.",
                "Move to Trash",
            ),
            (None, _) => (
                format!("Revert “{name}”?"),
                "All its changes since are thrown away, yours as well as the agent's. \
                 This can't be undone.",
                "Revert",
            ),
        };
        self.ui.confirm.set(Some(crate::dialogs::Confirm {
            title,
            detail: detail.into(),
            action,
            on_confirm: std::rc::Rc::new(move || state.review_revert_now(&file, turn.clone())),
        }));
    }

    fn review_revert_now(&self, file: &e_review::FileChange, turn: Option<(String, String)>) {
        let Some(root) = self.agent_repo_root() else {
            return;
        };
        let base = self
            .review
            .base
            .get_untracked()
            .unwrap_or_else(|| "HEAD".to_string());
        let (state, path, old_path) = (*self, file.path.clone(), file.old_path.clone());
        let shown = path.clone();
        self.spawn_bg(
            move || revert_file(&root, &base, turn.as_ref(), &path, old_path.as_deref()),
            move |res: Result<(), String>| match res {
                Ok(()) => {
                    state.review.changeset.update(|cs| cs.remove(&shown));
                    state.check_external_changes();
                    state.refresh_git_status();
                    Self::notify(&format!("Reverted {shown}"));
                    state.refresh_review();
                }
                Err(e) => Self::notify(&format!("Revert failed: {e}")),
            },
        );
    }

    // ---- Automated flags (phase 3) --------------------------------------

    /// Flags for one file, most severe first.
    pub fn review_flags_for(&self, path: &str) -> Vec<Flag> {
        self.review
            .flags
            .with(|all| all.iter().filter(|f| f.path == path).cloned().collect())
    }

    /// Ask the agent about one specific finding.
    pub fn review_ask_flag(&self, f: &Flag) {
        self.send_to_agent(&format!(
            "In `{}` around line {}, a review check flagged: {} ({}). \
             Explain whether this is intentional, and fix it if not.",
            f.path, f.line, f.message, f.code
        ));
    }

    // ---- Ship gate (phase 4) --------------------------------------------

    /// Map the TDD panel's state onto the review gate's test status.
    fn review_test_status(&self) -> TestStatus {
        match self.tests.status.get() {
            TddStatus::Passed => TestStatus::Passing,
            TddStatus::Failed => TestStatus::Failing,
            TddStatus::Running => TestStatus::Running,
            TddStatus::Idle | TddStatus::Stopped => TestStatus::Unknown,
        }
    }

    /// The current readiness verdict (reactive — for the panel).
    pub fn review_ship_verdict(&self) -> ShipVerdict {
        let (danger, warn, _) = self.review.flags.with(|f| flags::counts(f));
        ship_verdict(&ShipCheck {
            reviewed: self.review.changeset.with(|cs| cs.progress()),
            danger_flags: danger,
            warn_flags: warn,
            tests: self.review_test_status(),
        })
    }

    // ---- Evidence: which routes this changeset touches, and what they cost --

    /// The project's route table, reduced to what attribution needs.
    fn review_route_table(&self) -> Vec<e_review::routes::Route> {
        self.project
            .laravel
            .get_untracked()
            .map(|d| {
                d.all_routes
                    .iter()
                    .map(|r| e_review::routes::Route {
                        name: r.name.clone(),
                        uri: r.uri.clone(),
                        methods: r.methods.clone(),
                        action: r.action.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Which routes the current changeset reaches, and why.
    pub fn review_attribution(&self) -> e_review::routes::Attribution {
        let routes = self.review_route_table();
        self.review
            .changeset
            .with_untracked(|cs| e_review::routes::attribute(&cs.files, &routes))
    }

    /// Replay every affected route, with and without the change, and record
    /// what each one cost. This is what turns the pull request from a
    /// description of the change into a measurement of it.
    ///
    /// The change is already in the working tree, so "after" is measured first;
    /// the tree is then stashed to expose the pre-change code, "before" is
    /// measured, and the stash is popped. PHP is re-read per request, so no
    /// rebuild is needed between the two.
    ///
    /// Write routes are listed but never replayed — firing a PATCH at the app to
    /// see how fast it is would change data.
    pub fn review_measure_evidence(&self) {
        if self.review.evidence_busy.get_untracked() {
            return;
        }
        let attribution = self.review_attribution();
        if attribution.affected.is_empty() {
            self.review.evidence.set(Some(Vec::new()));
            return;
        }
        let base = self.app_base();
        let root = self.root.get_untracked();
        let plan: Vec<crate::evidence::Planned> = attribution
            .affected
            .iter()
            .map(|a| {
                let method = a.route.methods.split('|').next().unwrap_or("GET").trim();
                crate::evidence::Planned {
                    label: format!("{method} /{}", a.route.uri.trim_start_matches('/')),
                    skip: if !a.route.is_safe_to_replay() {
                        Some("not replayed: would write".to_string())
                    } else if a.route.uri.contains('{') {
                        // Guessing a parameter would measure a 404 and call it evidence.
                        Some("not replayed: needs parameters".to_string())
                    } else {
                        None
                    },
                    uri: a.route.uri.clone(),
                }
            })
            .collect();

        self.review.evidence_busy.set(true);
        let busy = self.review.evidence_busy;
        let out = self.review.evidence;
        let send = create_ext_action(self.cx, move |m: crate::evidence::Measured| {
            busy.set(false);
            out.set(Some(m.rows));
            if let Some(w) = m.tree.warning() {
                AppState::notify(&w);
                eprintln!("e: {w}");
            }
        });

        std::thread::spawn(move || {
            let measured = crate::evidence::measure_before_and_after(&root, &plan, |uri| {
                let url = crate::verify::replay_url(&base, uri);
                let (status, ms, queries, visible) = crate::state::replay_for_verify(&base, &url);
                (
                    e_verify::metrics_of(&crate::verify::sample_from_replay(status, ms, &queries)),
                    visible,
                )
            });
            send(measured);
        });
    }

    /// Reasons the measurement should be read with care.
    ///
    /// Stashing moves the *code* out of the way; it does nothing to the
    /// database. So when a changeset carries a migration, the baseline runs the
    /// old code against the new schema — which produces numbers that look
    /// perfectly plausible and are not a fair comparison. Silence there would be
    /// worse than no evidence at all.
    fn review_evidence_caveats(&self) -> Vec<String> {
        let mut out = Vec::new();
        // Query counts come from Clockwork. Without it the replay still reports
        // status and timing, but the query and N+1 columns are blank rather than
        // zero — say why, or a reader will read the blanks as "nothing to see".
        let blind = self
            .review
            .evidence
            .with_untracked(|e| {
                e.as_ref().map(|rows| {
                    rows.iter()
                        .any(|r| r.metrics.is_some() && !r.queries_visible)
                })
            })
            .unwrap_or(false);
        if blind {
            out.push(
                "This project exposes no Clockwork, so query counts and N+1 detection were \
                 unavailable — only status and timing were measured. Install \
                 `itsgoingd/clockwork` to get the rest."
                    .to_string(),
            );
        }
        let migrations = self.review.changeset.with_untracked(|cs| {
            cs.files
                .iter()
                .filter(|f| f.path.contains("database/migrations/"))
                .count()
        });
        if migrations > 0 {
            out.push(format!(
                "This changeset includes {migrations} migration(s). Stashing restores the \
                 code but not the database, so the baseline ran the old code against the \
                 migrated schema — treat the before column with suspicion."
            ));
        }
        out
    }

    /// The "## Evidence" block for the pull request, if anything was measured.
    fn review_evidence_markdown(&self) -> Option<String> {
        let rows = self.review.evidence.get_untracked()?;
        let unattributed = self.review_attribution().unattributed.len();
        let md = e_verify::evidence_markdown(&rows, unattributed, &self.review_evidence_caveats());
        (!md.is_empty()).then_some(md)
    }

    // ---- Ship it (phase 5) ----------------------------------------------

    /// Create a branch, commit the changeset in logical groups, push, and open a
    /// PR — all from the review panel.
    pub fn review_commit_and_pr(&self, open_pr: bool) {
        if self.review.shipping.get_untracked() {
            return;
        }
        let Some(root) = self.agent_repo_root() else {
            return;
        };
        let cs = self.review.changeset.get_untracked();
        if cs.is_empty() {
            Self::notify("Nothing to commit");
            return;
        }
        let groups = commits::plan_commits(&cs);
        let branch = commits::suggest_branch(&cs);
        let title = commits::pr_title(&cs);
        let (danger, warn, _) = self.review.flags.with_untracked(|f| flags::counts(f));
        let verdict = self.review_ship_verdict();
        let tests = self.review_test_status();
        let summary = self.review.summary.get_untracked();
        let evidence = self.review_evidence_markdown();
        let body = commits::pr_body(
            &cs,
            &verdict,
            tests,
            danger,
            warn,
            summary.as_deref(),
            evidence.as_deref(),
        );

        self.review.shipping.set(true);
        let state = *self;
        let shipping = self.review.shipping;
        let send = create_ext_action(self.cx, move |res: Result<String, String>| {
            shipping.set(false);
            match res {
                Ok(url) if !url.is_empty() => {
                    Self::notify(&format!("Pull request opened: {url}"));
                    crate::platform::open_url(&url);
                }
                Ok(_) => Self::notify("Committed and pushed"),
                Err(e) => Self::notify(&format!("Ship failed: {e}")),
            }
            state.refresh_git_status();
            state.refresh_review();
        });

        std::thread::spawn(move || {
            let res = (|| -> Result<String, String> {
                // Start from a clean index so each group commits only its files.
                e_core::git::unstage_all(&root)?;
                e_core::git::checkout_new(&root, &branch)?;
                for g in &groups {
                    e_core::git::commit_paths(&root, &g.paths, &g.message)?;
                }
                e_core::git::push_new_branch(&root, &branch)?;
                if open_pr {
                    e_core::git::create_pr(&root, &title, &body)
                } else {
                    Ok(String::new())
                }
            })();
            send(res);
        });
    }

    /// Ask the agent to explain its own change to this file.
    pub fn review_ask_agent(&self, path: &str) {
        self.send_to_agent(&format!(
            "You changed `{path}` in this session. Explain what you changed and why, \
             and flag anything risky about it."
        ));
    }

    /// Ask the agent for a review of the whole session changeset.
    pub fn review_ask_summary(&self) {
        let (summary, paths) = self.review.changeset.with_untracked(|cs| {
            (
                cs.summary(),
                cs.files
                    .iter()
                    .map(|f| f.path.clone())
                    .collect::<Vec<_>>()
                    .join(", "),
            )
        });
        if paths.is_empty() {
            Self::notify("Nothing to review");
            return;
        }
        self.send_to_agent(&format!(
            "Review the changes in this session ({summary}). Files: {paths}. \
             Summarize what changed and why, grouped logically, then flag anything \
             risky or unintended. Finally send the summary back to the editor with \
             {{\"method\":\"review_summary\",\"text\":\"...\"}} on $E_EDITOR_SOCK so it \
             becomes the pull-request description."
        ));
    }
}

/// Session review (⌘⌥V): the changeset, its flags and the ship gate.
///
/// `Copy`, like `AppState`: signals and handles only.
#[derive(Clone, Copy)]
pub struct ReviewPanel {
    pub open: floem::reactive::RwSignal<bool>,
    /// Counts what the panel was asked to show (the session, pull request
    /// #N): a diff read for an earlier one is dropped when it comes in, so a
    /// slow #10 can't land in #20, or in the session with its Revert.
    pub load: floem::reactive::RwSignal<u64>,
    pub changeset: floem::reactive::RwSignal<e_review::Changeset>,
    /// Commit the session started at; `None` = review everything uncommitted.
    pub base: floem::reactive::RwSignal<Option<String>>,
    /// Review just one agent turn: its before and after trees. `None` reviews
    /// the session.
    pub turn: floem::reactive::RwSignal<Option<(String, String)>>,
    pub selected: floem::reactive::RwSignal<Option<String>>,
    pub busy: floem::reactive::RwSignal<bool>,
    /// Automated diff inspections over the changeset.
    pub flags: floem::reactive::RwSignal<Vec<e_review::flags::Flag>>,
    /// A branch/commit/PR is being created.
    pub shipping: floem::reactive::RwSignal<bool>,
    /// The agent's written summary of the session (used as the PR description);
    /// set over the sync socket by `{"method":"review_summary"}`.
    pub summary: floem::reactive::RwSignal<Option<String>>,
    /// Measured evidence for the routes this changeset touches, once replayed.
    /// `None` until someone asks for it — replaying hits the running app.
    pub evidence: floem::reactive::RwSignal<Option<Vec<e_verify::RouteEvidence>>>,
    pub evidence_busy: floem::reactive::RwSignal<bool>,
    /// The pull request under review, instead of the session.
    pub pr: floem::reactive::RwSignal<Option<e_core::github::PullRequest>>,
    /// What couldn't be checked in it, or why it couldn't be read.
    pub pr_note: floem::reactive::RwSignal<Option<String>>,
    /// The list of open pull requests is showing, to pick one.
    pub picking: floem::reactive::RwSignal<bool>,
    pub pulls: floem::reactive::RwSignal<Vec<e_core::github::PullRequest>>,
    /// "Asking GitHub…", why the list couldn't be had, or empty once it is.
    pub pulls_status: floem::reactive::RwSignal<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_to_an_unchecked_method_is_flagged_an_untouched_one_is_not() {
        let root = std::env::temp_dir().join(format!("e-review-idor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let write = |rel: &str, src: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, src).unwrap();
        };
        write(
            "app/Models/Order.php",
            "<?php\nclass Order extends Model {\n    protected $fillable = ['user_id'];\n}\n",
        );
        // Lines 6–9 are show(), 11–14 edit(); both unchecked.
        write(
            "app/Http/Controllers/OrderController.php",
            "<?php\nnamespace App\\Http\\Controllers;\n\nclass OrderController extends Controller\n{\n    public function show(Order $order)\n    {\n        return $order;\n    }\n\n    public function edit(Order $order)\n    {\n        return view('orders.edit', compact('order'));\n    }\n}\n",
        );
        let route = |m: &str, uri: &str, a: &str| e_laravel::laravel::RouteInfo {
            name: String::new(),
            uri: uri.into(),
            methods: m.into(),
            action: format!("App\\Http\\Controllers\\OrderController@{a}"),
            middleware: "web,auth".into(),
        };
        let routes = [
            route("GET|HEAD", "orders/{order}", "show"),
            route("GET|HEAD", "orders/{order}/edit", "edit"),
        ];
        // The change adds line 8, inside show().
        let diff = "diff --git a/app/Http/Controllers/OrderController.php b/app/Http/Controllers/OrderController.php\n\
--- a/app/Http/Controllers/OrderController.php\n\
+++ b/app/Http/Controllers/OrderController.php\n\
@@ -6,4 +6,4 @@\n     public function show(Order $order)\n     {\n-        return null;\n+        return $order;\n     }\n";
        let cs = changeset_from_diff(diff);
        let flags = unchecked_lookup_flags(&root, &cs, &routes, |p| {
            std::fs::read_to_string(root.join(p)).ok()
        });
        assert_eq!(flags.len(), 1, "{flags:?}");
        assert_eq!(flags[0].line, 6);
        assert_eq!(flags[0].code, "unchecked-lookup");
        assert!(flags[0].message.starts_with("GET orders/{order} hands"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
