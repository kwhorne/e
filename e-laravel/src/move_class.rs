//! Moving a PHP class, and everything that has to move with it.
//!
//! Renaming a class file by hand means three separate edits you have to
//! remember: the file's own `namespace`, every `use` that imports it, and every
//! fully-qualified mention. Miss one and the project only tells you at runtime.
//!
//! PSR-4 makes the mechanical half derivable — a namespace maps to a directory,
//! so the new path follows from the new namespace — and the references are
//! findable. What is left is showing the result before doing it, which reuses
//! the rename preview.

use std::path::{Path, PathBuf};

/// One `psr-4` entry: a namespace prefix and the directory it maps to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Psr4Root {
    /// `App\`, with the trailing separator, as composer writes it.
    pub prefix: String,
    /// `app/`, relative to the project root.
    pub dir: String,
}

/// Read the `psr-4` maps out of a `composer.json`.
///
/// Both `autoload` and `autoload-dev` count: a test class lives under `Tests\`
/// and moving one is the same operation.
pub fn psr4_roots(composer_json: &str) -> Vec<Psr4Root> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(composer_json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for section in ["autoload", "autoload-dev"] {
        let Some(map) = v
            .get(section)
            .and_then(|a| a.get("psr-4"))
            .and_then(|p| p.as_object())
        else {
            continue;
        };
        for (prefix, dir) in map {
            // A prefix can map to several directories; the first is where new
            // files go, which is what matters here.
            let dir = match dir {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Array(a) => match a.first().and_then(|d| d.as_str()) {
                    Some(s) => s.to_string(),
                    None => continue,
                },
                _ => continue,
            };
            out.push(Psr4Root {
                prefix: prefix.clone(),
                dir,
            });
        }
    }
    // Longest prefix first, so `Database\Factories\` wins over `Database\`.
    out.sort_by(|a, b| {
        b.prefix
            .len()
            .cmp(&a.prefix.len())
            .then(a.prefix.cmp(&b.prefix))
    });
    out
}

/// The file a fully-qualified class name should live in.
///
/// `App\Models\Order` with `App\ => app/` gives `app/Models/Order.php`.
pub fn path_for(roots: &[Psr4Root], fqn: &str) -> Option<PathBuf> {
    let fqn = fqn.trim_start_matches('\\');
    let root = roots.iter().find(|r| fqn.starts_with(&r.prefix))?;
    let rest = &fqn[root.prefix.len()..];
    if rest.is_empty() {
        return None;
    }
    let dir = root.dir.trim_end_matches('/');
    Some(PathBuf::from(format!(
        "{dir}/{}.php",
        rest.replace('\\', "/")
    )))
}

/// The fully-qualified name a file should declare, from its path.
///
/// The inverse of [`path_for`], used to work out what a class is currently
/// called from where it sits.
pub fn fqn_for(roots: &[Psr4Root], rel_path: &Path) -> Option<String> {
    let p = rel_path.to_string_lossy().replace('\\', "/");
    let p = p.strip_suffix(".php")?;
    let root = roots
        .iter()
        .find(|r| p.starts_with(r.dir.trim_end_matches('/')))?;
    let rest = p
        .strip_prefix(root.dir.trim_end_matches('/'))?
        .trim_start_matches('/');
    if rest.is_empty() {
        return None;
    }
    Some(format!("{}{}", root.prefix, rest.replace('/', "\\")))
}

/// The namespace part of a fully-qualified name — everything before the class.
pub fn namespace_of(fqn: &str) -> &str {
    fqn.rfind('\\').map(|i| &fqn[..i]).unwrap_or("")
}

/// The class name — everything after the last separator.
pub fn class_of(fqn: &str) -> &str {
    fqn.rfind('\\').map(|i| &fqn[i + 1..]).unwrap_or(fqn)
}

/// Is this byte part of a PHP identifier or namespace separator?
fn is_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'\\' || b >= 0x80
}

/// What a stretch of a PHP file is, where it isn't code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Region {
    /// A `'…'`, `"…"` or `` `…` `` string, a heredoc or a nowdoc.
    Str,
    /// A `//`, `#` or `/* … */` comment — docblocks among them.
    Comment,
    /// Outside `<?php … ?>`: a template's HTML, or a Blade file.
    Html,
}

/// The parts of `text` that aren't PHP code, in order. A file that doesn't
/// open with `<?php` starts as HTML — a view, a Blade template.
fn regions(text: &str) -> Vec<(Region, std::ops::Range<usize>)> {
    let b = text.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let at = |i: usize, s: &str| b[i..].starts_with(s.as_bytes());
    let mut i = 0;
    // Outside PHP until `<?php` / `<?=`.
    let html = |i: usize, out: &mut Vec<(Region, std::ops::Range<usize>)>| -> usize {
        let open = text[i..]
            .find("<?php")
            .map(|k| (k, 5))
            .into_iter()
            .chain(text[i..].find("<?=").map(|k| (k, 3)))
            .min();
        match open {
            Some((k, len)) => {
                if k > 0 {
                    out.push((Region::Html, i..i + k));
                }
                i + k + len
            }
            None => {
                if i < text.len() {
                    out.push((Region::Html, i..text.len()));
                }
                text.len()
            }
        }
    };
    i = html(i, &mut out);
    while i < n {
        let c = b[i];
        if c == b'\'' || c == b'"' || c == b'`' {
            let start = i;
            i += 1;
            while i < n && b[i] != c {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i = (i + 1).min(n);
            out.push((Region::Str, start..i));
        } else if at(i, "//") || (c == b'#' && !at(i, "#[")) {
            let start = i;
            while i < n && b[i] != b'\n' && !at(i, "?>") {
                i += 1;
            }
            out.push((Region::Comment, start..i));
        } else if at(i, "/*") {
            let start = i;
            i = text[i + 2..].find("*/").map(|k| i + 2 + k + 2).unwrap_or(n);
            out.push((Region::Comment, start..i));
        } else if at(i, "<<<") {
            // Heredoc `<<<EOT` / `<<<"EOT"`, nowdoc `<<<'EOT'`: up to a line
            // that starts (after indentation) with the label.
            let start = i;
            let mut j = i + 3;
            while j < n && (b[j] == b' ' || b[j] == b'\t') {
                j += 1;
            }
            if j < n && (b[j] == b'\'' || b[j] == b'"') {
                j += 1;
            }
            let l0 = j;
            while j < n && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            let label = &text[l0..j];
            if label.is_empty() {
                i += 3;
                continue;
            }
            let mut end = n;
            let mut line = text[j..].find('\n').map(|k| j + k + 1).unwrap_or(n);
            while line < n {
                let rest = text[line..].trim_start_matches([' ', '\t']);
                if rest.starts_with(label)
                    && !rest[label.len()..]
                        .bytes()
                        .next()
                        .is_some_and(|x| x.is_ascii_alphanumeric() || x == b'_')
                {
                    end = n - rest.len() + label.len();
                    break;
                }
                line = text[line..].find('\n').map(|k| line + k + 1).unwrap_or(n);
            }
            out.push((Region::Str, start..end));
            i = end;
        } else if at(i, "?>") {
            i = html(i + 2, &mut out);
        } else {
            i += 1;
        }
    }
    out
}

/// The region byte `at` is in, if it isn't code.
fn region_at(regions: &[(Region, std::ops::Range<usize>)], at: usize) -> Option<Region> {
    let k = regions.partition_point(|(_, r)| r.end <= at);
    regions
        .get(k)
        .filter(|(_, r)| r.start <= at)
        .map(|(kind, _)| *kind)
}

/// Byte ranges where `fqn` appears as a whole name.
///
/// Whole-name matching is what keeps this from rewriting `App\Models\OrderItem`
/// while moving `App\Models\Order`, and from touching the string
/// `'App\Models\Order'` in a config array — the latter is a judgement call, but
/// rewriting a string silently is the worse mistake. Docblocks (`@var
/// \App\Models\Order`) and Blade templates count: they name the class.
pub fn references_in(text: &str, fqn: &str) -> Vec<(usize, usize)> {
    let needle = fqn.trim_start_matches('\\');
    if needle.is_empty() {
        return Vec::new();
    }
    let regions = regions(text);
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(rel) = text[from..].find(needle) {
        let start = from + rel;
        let end = start + needle.len();
        from = end;

        if region_at(&regions, start) == Some(Region::Str) {
            continue;
        }
        // A leading `\` is part of the reference and should be replaced with it.
        let before_ok = start == 0 || !is_name_byte(bytes[start - 1]) || bytes[start - 1] == b'\\';
        let after_ok = end >= bytes.len() || !is_name_byte(bytes[end]);
        if !before_ok || !after_ok {
            continue;
        }
        // Don't match a longer name that merely ends with ours.
        if start > 0 && bytes[start - 1] == b'\\' {
            // Preceded by a separator: only a leading `\` counts, not
            // `Other\App\Models\Order`.
            let before = start - 1;
            if before > 0 && is_name_byte(bytes[before - 1]) {
                continue;
            }
            out.push((before, end));
            continue;
        }
        out.push((start, end));
    }
    out
}

/// Where the short name `name` stands for a class in `text`: a whole token
/// in code or a comment, not a variable (`$Order`), a property or method
/// (`->Order`, `?->Order`, `function Order`), a constant (`::Order`), part
/// of a qualified name (`Foo\Order`), or in a string or HTML.
fn short_refs(text: &str, name: &str) -> Vec<std::ops::Range<usize>> {
    if name.is_empty() {
        return Vec::new();
    }
    let regions = regions(text);
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(rel) = text[from..].find(name) {
        let s = from + rel;
        let e = s + name.len();
        from = e;
        if s > 0 && (is_name_byte(b[s - 1]) || b[s - 1] == b'$') {
            continue;
        }
        if e < b.len() && is_name_byte(b[e]) {
            continue;
        }
        if matches!(region_at(&regions, s), Some(Region::Str | Region::Html)) {
            continue;
        }
        let before = text[..s].trim_end();
        if before.ends_with("->") || before.ends_with("::") || before.ends_with("function") {
            continue;
        }
        out.push(s..e);
    }
    out
}

/// Replace each range of `text` with `with`.
fn splice(text: &str, ranges: &[std::ops::Range<usize>], with: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for r in ranges {
        out.push_str(&text[last..r.start]);
        out.push_str(with);
        last = r.end;
    }
    out.push_str(&text[last..]);
    out
}

/// The `namespace` a PHP file declares, if any.
fn declared_namespace(text: &str) -> Option<&str> {
    let regions = regions(text);
    let mut from = 0;
    while let Some(rel) = text[from..].find("namespace ") {
        let s = from + rel;
        from = s + 10;
        let line_start = text[..s].rfind('\n').map(|k| k + 1).unwrap_or(0);
        if !text[line_start..s].trim().is_empty() || region_at(&regions, s).is_some() {
            continue;
        }
        let rest = &text[s + 10..];
        let end = rest.find([';', '{', '\n'])?;
        return Some(rest[..end].trim());
    }
    None
}

/// The short names `text`'s top-level `use` statements bring in, each with
/// the class it stands for: `use A\B;` gives `B`, `use A\B as C;` gives
/// `C`, `use A\{B, C as D};` gives `B` and `D`. Not `use function`, nor a
/// trait's `use` inside a class (indented).
fn imports(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for stmt in use_statements(text) {
        let body = &text[stmt.clone()];
        let body = body
            .trim_start_matches("use")
            .trim()
            .trim_end_matches(';')
            .trim();
        if body.starts_with("function ") || body.starts_with("const ") {
            continue;
        }
        let mut push = |fqn: &str| {
            let fqn = fqn.trim().trim_start_matches('\\');
            let (fqn, alias) = match fqn.split_once(" as ") {
                Some((f, a)) => (f.trim(), a.trim()),
                None => (fqn, class_of(fqn)),
            };
            if !fqn.is_empty() {
                out.push((alias.to_string(), fqn.to_string()));
            }
        };
        match body.split_once('{') {
            Some((prefix, items)) => {
                for item in items.trim_end_matches('}').split(',') {
                    if !item.trim().is_empty() {
                        push(&format!("{prefix}{}", item.trim()));
                    }
                }
            }
            None => body.split(',').for_each(&mut push),
        }
    }
    out
}

/// The byte ranges of the top-level `use …;` statements (at the start of a
/// line, unindented), `;` included.
fn use_statements(text: &str) -> Vec<std::ops::Range<usize>> {
    let regions = regions(text);
    let mut out = Vec::new();
    let mut line = 0;
    while line < text.len() {
        let next = text[line..]
            .find('\n')
            .map(|k| line + k + 1)
            .unwrap_or(text.len());
        if text[line..].starts_with("use ") && region_at(&regions, line).is_none() {
            if let Some(end) = text[line..].find(';') {
                out.push(line..line + end + 1);
            }
        }
        line = next;
    }
    out
}

/// `text` with `use {fqn};` added to its imports: after the last top-level
/// `use`, or else after the `namespace` line.
fn add_import(text: &str, fqn: &str) -> String {
    let line = format!("use {fqn};\n");
    if let Some(last) = use_statements(text).last() {
        let at = text[last.end..]
            .find('\n')
            .map(|k| last.end + k + 1)
            .unwrap_or(text.len());
        return format!("{}{line}{}", &text[..at], &text[at..]);
    }
    let regions = regions(text);
    let mut from = 0;
    while let Some(rel) = text[from..].find("namespace ") {
        let s = from + rel;
        from = s + 10;
        if region_at(&regions, s).is_some() {
            continue;
        }
        if let Some(semi) = text[s..].find(';') {
            let at = text[s + semi..]
                .find('\n')
                .map(|k| s + semi + k + 1)
                .unwrap_or(text.len());
            return format!("{}\n{line}{}", &text[..at], &text[at..]);
        }
    }
    text.to_string()
}

/// One file that has to change, with the text it will become.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rewrite {
    pub path: PathBuf,
    pub updated: String,
    /// How many references were rewritten in it.
    pub hits: usize,
}

/// Rewrite every reference to `old_fqn` in `text` as `new_fqn`: the
/// fully-qualified ones, an import of it in a group `use A\{B, C}`, and —
/// where the file names it by its short name, through a plain import or
/// from the same namespace — that name when the move renames the class. A
/// file in the class's old namespace gets an import of its new place.
///
/// Returns `None` when nothing matched, so a caller can skip the file rather
/// than write it back unchanged.
pub fn rewrite_references(text: &str, old_fqn: &str, new_fqn: &str) -> Option<(String, usize)> {
    let old = old_fqn.trim_start_matches('\\');
    let new = new_fqn.trim_start_matches('\\');
    let (old_cls, new_cls) = (class_of(old), class_of(new));
    // How this file names the class by its short name, before any change.
    let imported = imports(text);
    let by_import = imported
        .iter()
        .find(|(_, fqn)| fqn == old)
        .map(|(a, _)| a.clone());
    let other_import = imported.iter().any(|(a, fqn)| a == old_cls && fqn != old);
    let same_ns = declared_namespace(text) == Some(namespace_of(old)) && !other_import;
    let mut hits = 0;

    // Fully-qualified references, `use` lines among them.
    let mut out = text.to_string();
    let refs = references_in(&out, old);
    if !refs.is_empty() {
        hits += refs.len();
        let mut s = String::with_capacity(out.len());
        let mut last = 0;
        for (a, e) in &refs {
            s.push_str(&out[last..*a]);
            if out.as_bytes()[*a] == b'\\' {
                s.push('\\');
            }
            s.push_str(new);
            last = *e;
        }
        s.push_str(&out[last..]);
        out = s;
    }

    // `use App\Models\{Order, User};`: take it out of the group, import it
    // on its own.
    let (prefix, item) = (namespace_of(old), old_cls);
    for stmt in use_statements(&out).into_iter().rev() {
        let body = out[stmt.clone()].to_string();
        let Some((head, rest)) = body.split_once('{') else {
            continue;
        };
        let group_prefix = head
            .trim_start_matches("use")
            .trim()
            .trim_start_matches('\\');
        if group_prefix.trim_end_matches('\\') != prefix {
            continue;
        }
        let items: Vec<&str> = rest
            .trim_end_matches(';')
            .trim_end()
            .trim_end_matches('}')
            .split(',')
            .collect();
        let pos = items.iter().position(|i| {
            let name = i.trim();
            name == item || name.starts_with(&format!("{item} as "))
        });
        let Some(pos) = pos else { continue };
        let alias = items[pos]
            .trim()
            .strip_prefix(item)
            .unwrap_or("")
            .to_string();
        let kept: Vec<&str> = items
            .iter()
            .enumerate()
            .filter(|(k, i)| *k != pos && !i.trim().is_empty())
            .map(|(_, i)| i.trim())
            .collect();
        let alone = format!("use {new}{alias};");
        let replacement = match kept.as_slice() {
            [] => alone,
            // One left: a plain import again.
            [one] => format!(
                "use {}\\{one};\n{alone}",
                group_prefix.trim_end_matches('\\')
            ),
            _ => format!("{}{{{}}};\n{alone}", head, kept.join(", ")),
        };
        out.replace_range(stmt, &replacement);
        hits += 1;
    }

    // The short name, where it is the class's: imported plainly, or the
    // file is in the class's namespace.
    let short = by_import.as_deref() == Some(old_cls) || (by_import.is_none() && same_ns);
    if short && old_cls != new_cls {
        // (Not the `use` lines themselves: they were rewritten above.)
        let uses = use_statements(&out);
        let refs: Vec<_> = short_refs(&out, old_cls)
            .into_iter()
            .filter(|r| !uses.iter().any(|u| u.start <= r.start && r.end <= u.end))
            .collect();
        hits += refs.len();
        out = splice(&out, &refs, new_cls);
    }
    // A neighbour in the old namespace used it unimported; now it needs to.
    if same_ns && by_import.is_none() && namespace_of(old) != namespace_of(new) {
        let name = if old_cls != new_cls { new_cls } else { old_cls };
        if !short_refs(&out, name).is_empty() {
            out = add_import(&out, new);
            hits += 1;
        }
    }
    (hits > 0).then_some((out, hits))
}

/// Rewrite the moved file itself: its `namespace` line, its own class name
/// when that changes, and imports for `siblings` — the other classes of
/// its old namespace — that it used without one.
pub fn rewrite_moved_file(text: &str, old_fqn: &str, new_fqn: &str, siblings: &[String]) -> String {
    let (old_ns, new_ns) = (namespace_of(old_fqn), namespace_of(new_fqn));
    let (old_cls, new_cls) = (class_of(old_fqn), class_of(new_fqn));

    let mut out = text.to_string();
    // Only the declaration, and only if it says what we expect — a file
    // whose namespace disagrees with its path is already broken, and
    // rewriting it blind would hide that.
    let moves_namespace =
        !old_ns.is_empty() && old_ns != new_ns && declared_namespace(&out) == Some(old_ns);
    if moves_namespace {
        if let Some(s) = out.find(&format!("namespace {old_ns}")) {
            out.replace_range(s + 10..s + 10 + old_ns.len(), new_ns);
        }
    }
    // The class name itself, when it changed.
    if old_cls != new_cls {
        let refs = short_refs(&out, old_cls);
        out = splice(&out, &refs, new_cls);
    }
    // Its old neighbours, named without an import, are in another
    // namespace now.
    if moves_namespace {
        let imported = imports(&out);
        for sib in siblings {
            if sib == old_cls || imported.iter().any(|(a, _)| a == sib) {
                continue;
            }
            if !short_refs(&out, sib).is_empty() {
                out = add_import(&out, &format!("{old_ns}\\{sib}"));
            }
        }
    }
    out
}

// ---- planning a move ------------------------------------------------------

/// Everything a move would do, ready to preview.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MovePlan {
    pub old_fqn: String,
    pub new_fqn: String,
    /// Where the file is now, and where it goes. Relative to the project root.
    pub from: PathBuf,
    pub to: PathBuf,
    /// The moved file itself: its namespace line, and its own class name when
    /// the move renames it too.
    pub moved: Option<Rewrite>,
    /// Other files that refer to it. Kept apart from `moved` so a count of
    /// "references" never quietly includes the subject of the move.
    pub referrers: Vec<Rewrite>,
}

impl MovePlan {
    /// References in *other* files. The moved file's own rewrite is not one.
    pub fn reference_count(&self) -> usize {
        self.referrers.iter().map(|r| r.hits).sum()
    }

    pub fn referrer_count(&self) -> usize {
        self.referrers.len()
    }

    /// Every file that changes, the moved one first.
    #[cfg(test)]
    pub fn rewrites(&self) -> impl Iterator<Item = &Rewrite> {
        self.moved.iter().chain(self.referrers.iter())
    }

    pub fn summary(&self) -> String {
        let (n, f) = (self.reference_count(), self.referrer_count());
        if f == 0 {
            return "no other file refers to it".into();
        }
        format!(
            "{n} {} in {f} other {}",
            if n == 1 { "reference" } else { "references" },
            if f == 1 { "file" } else { "files" },
        )
    }
}

/// Work out the whole move.
///
/// `files` is every candidate the caller wants scanned — the walker already
/// honours ignore rules, so `vendor/` never reaches here. `read` resolves each
/// to its current text, so open buffers can be served from memory rather than
/// disk.
///
/// `siblings` are the short names of the other classes in the old
/// namespace (its directory's files), which the moved file may use
/// without importing them.
pub fn plan_move<F>(
    roots: &[Psr4Root],
    old_fqn: &str,
    new_fqn: &str,
    files: &[PathBuf],
    siblings: &[String],
    mut read: F,
) -> Option<MovePlan>
where
    F: FnMut(&Path) -> Option<String>,
{
    let from = path_for(roots, old_fqn)?;
    let to = path_for(roots, new_fqn)?;
    if from == to {
        return None;
    }
    let mut plan = MovePlan {
        old_fqn: old_fqn.to_string(),
        new_fqn: new_fqn.to_string(),
        from: from.clone(),
        to,
        ..Default::default()
    };

    if let Some(text) = read(&from) {
        let updated = rewrite_moved_file(&text, old_fqn, new_fqn, siblings);
        plan.moved = Some(Rewrite {
            path: from.clone(),
            hits: usize::from(updated != text),
            updated,
        });
    }

    for path in files {
        if *path == from {
            continue;
        }
        let Some(text) = read(path) else { continue };
        if let Some((updated, hits)) = rewrite_references(&text, old_fqn, new_fqn) {
            plan.referrers.push(Rewrite {
                path: path.clone(),
                updated,
                hits,
            });
        }
    }
    Some(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMPOSER: &str = r#"{
      "autoload": {
        "psr-4": {
          "App\\": "app/",
          "Database\\Factories\\": "database/factories/"
        }
      },
      "autoload-dev": { "psr-4": { "Tests\\": "tests/" } }
    }"#;

    fn roots() -> Vec<Psr4Root> {
        psr4_roots(COMPOSER)
    }

    fn reader(files: Vec<(&str, &str)>) -> impl FnMut(&Path) -> Option<String> {
        let map: std::collections::HashMap<PathBuf, String> = files
            .into_iter()
            .map(|(p, t)| (PathBuf::from(p), t.to_string()))
            .collect();
        move |p: &Path| map.get(p).cloned()
    }

    #[test]
    fn a_plan_covers_the_file_and_everything_that_imports_it() {
        let files = vec![
            (
                "app/Models/Order.php",
                "<?php\nnamespace App\\Models;\n\nclass Order {}\n",
            ),
            (
                "app/Http/Controllers/OrderController.php",
                "<?php\nuse App\\Models\\Order;\n\nclass OrderController { public function i() { return Order::all(); } }\n",
            ),
            (
                "app/Support/Unrelated.php",
                "<?php\nclass Unrelated {}\n",
            ),
        ];
        let paths: Vec<PathBuf> = files.iter().map(|(p, _)| PathBuf::from(*p)).collect();
        let plan = plan_move(
            &roots(),
            "App\\Models\\Order",
            "App\\Domain\\Order",
            &paths,
            &[],
            reader(files.clone()),
        )
        .unwrap();

        assert_eq!(plan.from, PathBuf::from("app/Models/Order.php"));
        assert_eq!(plan.to, PathBuf::from("app/Domain/Order.php"));
        // The moved file, plus the one controller. Not the unrelated file.
        assert_eq!(plan.rewrites().count(), 2);
        assert_eq!(plan.referrer_count(), 1);
        assert_eq!(plan.summary(), "1 reference in 1 other file");
        assert!(plan
            .moved
            .as_ref()
            .unwrap()
            .updated
            .contains("namespace App\\Domain;"));
        assert!(plan.referrers[0]
            .updated
            .contains("use App\\Domain\\Order;"));
    }

    #[test]
    fn a_move_to_the_same_place_is_not_a_move() {
        let paths = vec![PathBuf::from("app/Models/Order.php")];
        assert!(plan_move(
            &roots(),
            "App\\Models\\Order",
            "App\\Models\\Order",
            &paths,
            &[],
            reader(vec![]),
        )
        .is_none());
    }

    #[test]
    fn a_target_namespace_with_no_psr4_map_cannot_be_planned() {
        // Better to refuse than to invent a path composer will never autoload.
        let paths = vec![PathBuf::from("app/Models/Order.php")];
        assert!(plan_move(
            &roots(),
            "App\\Models\\Order",
            "Nowhere\\Order",
            &paths,
            &[],
            reader(vec![]),
        )
        .is_none());
    }

    #[test]
    fn a_class_nothing_imports_still_moves() {
        let files = vec![(
            "app/Models/Order.php",
            "<?php\nnamespace App\\Models;\n\nclass Order {}\n",
        )];
        let paths: Vec<PathBuf> = files.iter().map(|(p, _)| PathBuf::from(*p)).collect();
        let plan = plan_move(
            &roots(),
            "App\\Models\\Order",
            "App\\Domain\\Order",
            &paths,
            &[],
            reader(files.clone()),
        )
        .unwrap();
        assert_eq!(plan.rewrites().count(), 1);
        assert_eq!(plan.summary(), "no other file refers to it");
    }

    #[test]
    fn psr4_maps_are_read_from_both_autoload_sections() {
        let r = roots();
        assert_eq!(r.len(), 3);
        // Longest prefix first, so the more specific map wins a lookup.
        assert_eq!(r[0].prefix, "Database\\Factories\\");
        assert!(r.iter().any(|x| x.prefix == "Tests\\" && x.dir == "tests/"));
    }

    #[test]
    fn a_namespace_maps_to_a_path_and_back() {
        let r = roots();
        assert_eq!(
            path_for(&r, "App\\Models\\Order"),
            Some(PathBuf::from("app/Models/Order.php"))
        );
        assert_eq!(
            fqn_for(&r, Path::new("app/Models/Order.php")).as_deref(),
            Some("App\\Models\\Order")
        );
        // The round trip has to survive the more specific prefix too.
        assert_eq!(
            path_for(&r, "Database\\Factories\\UserFactory"),
            Some(PathBuf::from("database/factories/UserFactory.php"))
        );
        assert_eq!(
            fqn_for(&r, Path::new("database/factories/UserFactory.php")).as_deref(),
            Some("Database\\Factories\\UserFactory")
        );
    }

    #[test]
    fn a_leading_separator_is_tolerated() {
        assert_eq!(
            path_for(&roots(), "\\App\\Models\\Order"),
            Some(PathBuf::from("app/Models/Order.php"))
        );
    }

    #[test]
    fn a_namespace_outside_every_map_has_no_path() {
        assert_eq!(path_for(&roots(), "Vendor\\Thing"), None);
        assert_eq!(fqn_for(&roots(), Path::new("vendor/thing.php")), None);
    }

    #[test]
    fn a_string_is_not_a_reference_but_a_docblock_is() {
        let text = "<?php\nuse App\\Models\\Order;\n$m = 'App\\Models\\Order';\n/** @var \\App\\Models\\Order $o */\n";
        let (out, n) =
            rewrite_references(text, "App\\Models\\Order", "App\\Domain\\Order").unwrap();
        assert_eq!(n, 2, "{out}");
        assert!(out.contains("$m = 'App\\Models\\Order';"), "{out}");
        assert!(out.contains("@var \\App\\Domain\\Order $o"), "{out}");
    }

    #[test]
    fn renaming_the_class_leaves_variables_properties_and_strings_alone() {
        let text = "<?php\nnamespace App\\Models;\n\n/** An Order. */\nclass Order\n{\n    public $Order;\n    public function Order(): ?Order\n    {\n        $Order = Order::find(1);\n        $this->Order = $Order?->Order;\n        return new Order(['type' => 'Order']);\n    }\n}\n";
        let out = rewrite_moved_file(text, "App\\Models\\Order", "App\\Models\\Purchase", &[]);
        let want = "<?php\nnamespace App\\Models;\n\n/** An Purchase. */\nclass Purchase\n{\n    public $Order;\n    public function Order(): ?Purchase\n    {\n        $Order = Purchase::find(1);\n        $this->Order = $Order?->Order;\n        return new Purchase(['type' => 'Order']);\n    }\n}\n";
        assert_eq!(out, want);
    }

    #[test]
    fn a_group_import_is_split_out() {
        let text =
            "<?php\nnamespace App\\Http;\n\nuse App\\Models\\{Order, User};\n\nOrder::all();\n";
        let (out, _) =
            rewrite_references(text, "App\\Models\\Order", "App\\Domain\\Order").unwrap();
        assert!(
            out.contains("use App\\Models\\User;\nuse App\\Domain\\Order;\n"),
            "{out}"
        );
        assert!(out.contains("Order::all()"), "{out}");
        // With others left in the group, and an alias.
        let text = "<?php\nuse App\\Models\\{User, Order as O, Team};\nO::all();\n";
        let (out, _) =
            rewrite_references(text, "App\\Models\\Order", "App\\Domain\\Purchase").unwrap();
        assert!(
            out.contains("use App\\Models\\{User, Team};\nuse App\\Domain\\Purchase as O;"),
            "{out}"
        );
        assert!(out.contains("O::all()"), "the alias still names it: {out}");
    }

    #[test]
    fn a_renamed_class_is_renamed_where_it_is_imported() {
        let text = "<?php\nnamespace App\\Http;\n\nuse App\\Models\\Order;\n\nclass C {\n    /** @return Order */\n    public function f(Order $order) { return Order::find($order->Order); }\n}\n";
        let (out, _) =
            rewrite_references(text, "App\\Models\\Order", "App\\Domain\\Purchase").unwrap();
        assert!(out.contains("use App\\Domain\\Purchase;"), "{out}");
        assert!(out.contains("@return Purchase"), "{out}");
        assert!(
            out.contains("f(Purchase $order) { return Purchase::find($order->Order); }"),
            "{out}"
        );
        // An aliased import keeps naming it by the alias.
        let text = "<?php\nuse App\\Models\\Order as Model;\nModel::find(1); Order::x();\n";
        let (out, _) =
            rewrite_references(text, "App\\Models\\Order", "App\\Domain\\Purchase").unwrap();
        assert!(out.contains("Model::find(1); Order::x();"), "{out}");
    }

    #[test]
    fn a_neighbour_in_the_old_namespace_gets_an_import() {
        let text = "<?php\n\nnamespace App\\Models;\n\nuse Illuminate\\Database\\Eloquent\\Model;\n\nclass Customer extends Model\n{\n    public function orders() { return $this->hasMany(Order::class); }\n}\n";
        let (out, _) =
            rewrite_references(text, "App\\Models\\Order", "App\\Domain\\Order").unwrap();
        assert!(
            out.contains("use Illuminate\\Database\\Eloquent\\Model;\nuse App\\Domain\\Order;\n"),
            "{out}"
        );
        // One that imports another `Order` means that one.
        let text = "<?php\nnamespace App\\Models;\nuse Legacy\\Order;\nOrder::x();\n";
        assert_eq!(
            rewrite_references(text, "App\\Models\\Order", "App\\Domain\\Order"),
            None
        );
        // No namespace change, no rename: nothing to do.
        let text = "<?php\nnamespace App\\Models;\nOrder::x();\n";
        assert_eq!(
            rewrite_references(text, "App\\Models\\Order", "App\\Models\\Order"),
            None
        );
    }

    #[test]
    fn the_moved_file_imports_the_neighbours_it_used() {
        let text = "<?php\n\nnamespace App\\Models;\n\nclass Order extends Model\n{\n    public function customer() { return $this->belongsTo(Customer::class); }\n    // Team is mentioned here only.\n}\n";
        let siblings = vec![
            "Customer".to_string(),
            "Team".to_string(),
            "Order".to_string(),
        ];
        let out = rewrite_moved_file(text, "App\\Models\\Order", "App\\Domain\\Order", &siblings);
        assert!(
            out.contains(
                "namespace App\\Domain;\n\nuse App\\Models\\Customer;\nuse App\\Models\\Team;\n"
            ),
            "{out}"
        );
        assert!(!out.contains("use App\\Models\\Order;"), "{out}");
    }

    #[test]
    fn strings_heredocs_and_comments_are_found() {
        let text = "<?php\n$a = 'x\\'y'; // c ?>html<?php\n$b = <<<EOT\n  Order\n  EOT;\n#[Attr(Order::class)]\n/* Order */ Order::x();\n";
        let kinds: Vec<Region> = regions(text).into_iter().map(|(k, _)| k).collect();
        assert_eq!(
            kinds,
            vec![
                Region::Str,
                Region::Comment,
                Region::Html,
                Region::Str,
                Region::Comment
            ]
        );
        // The attribute and the call are code; the heredoc isn't.
        assert_eq!(
            short_refs(text, "Order").len(),
            3,
            "attribute, comment, call"
        );
        // A Blade file is HTML through and through, but a full name in it
        // is still a reference.
        let blade = "<p>{{ \\App\\Models\\Order::count() }} orders</p>\n";
        assert_eq!(references_in(blade, "App\\Models\\Order").len(), 1);
        assert!(short_refs(blade, "Order").is_empty());
    }

    #[test]
    fn a_use_statement_is_a_reference() {
        let text = "<?php\nuse App\\Models\\Order;\nuse App\\Models\\OrderItem;\n";
        let hits = references_in(text, "App\\Models\\Order");
        assert_eq!(hits.len(), 1, "OrderItem must not match Order");
        let (out, n) =
            rewrite_references(text, "App\\Models\\Order", "App\\Domain\\Order").unwrap();
        assert_eq!(n, 1);
        assert!(out.contains("use App\\Domain\\Order;"));
        assert!(out.contains("use App\\Models\\OrderItem;"), "{out}");
    }

    #[test]
    fn a_longer_name_that_ends_with_ours_is_not_a_match() {
        // `Legacy\App\Models\Order` is a different class entirely.
        let text = "use Legacy\\App\\Models\\Order;\n";
        assert!(references_in(text, "App\\Models\\Order").is_empty());
    }

    #[test]
    fn a_leading_backslash_is_replaced_with_the_reference() {
        let text = "$o = \\App\\Models\\Order::create();\n";
        let (out, n) =
            rewrite_references(text, "App\\Models\\Order", "App\\Domain\\Order").unwrap();
        assert_eq!(n, 1);
        assert_eq!(out, "$o = \\App\\Domain\\Order::create();\n");
    }

    #[test]
    fn an_aliased_import_keeps_its_alias() {
        let text = "use App\\Models\\Order as OrderModel;\n";
        let (out, _) =
            rewrite_references(text, "App\\Models\\Order", "App\\Domain\\Order").unwrap();
        assert_eq!(out, "use App\\Domain\\Order as OrderModel;\n");
    }

    #[test]
    fn a_file_with_no_reference_is_left_alone() {
        assert_eq!(
            rewrite_references("<?php\nclass Other {}\n", "App\\Models\\Order", "X\\Order"),
            None,
            "returning Some would rewrite an unchanged file"
        );
    }

    #[test]
    fn the_moved_file_gets_the_new_namespace() {
        let text =
            "<?php\n\nnamespace App\\Models;\n\nuse App\\Support\\Money;\n\nclass Order\n{\n}\n";
        let out = rewrite_moved_file(text, "App\\Models\\Order", "App\\Domain\\Order", &[]);
        assert!(out.contains("namespace App\\Domain;"), "{out}");
        assert!(
            out.contains("use App\\Support\\Money;"),
            "an unrelated import must survive: {out}"
        );
        assert!(out.contains("class Order"), "{out}");
    }

    #[test]
    fn moving_and_renaming_at_once_updates_the_class_too() {
        let text = "<?php\nnamespace App\\Models;\n\nclass Order\n{\n    public function order(): Order { return new Order(); }\n}\n";
        let out = rewrite_moved_file(text, "App\\Models\\Order", "App\\Domain\\Purchase", &[]);
        assert!(out.contains("namespace App\\Domain;"), "{out}");
        assert!(out.contains("class Purchase"), "{out}");
        assert!(out.contains("new Purchase()"), "{out}");
        assert!(
            out.contains("public function order()"),
            "a method that happens to share the name must not be renamed: {out}"
        );
    }

    #[test]
    fn a_namespace_line_that_disagrees_with_the_path_is_left_alone() {
        // Rewriting it blind would paper over a file that is already wrong.
        let text = "<?php\nnamespace Something\\Else;\n\nclass Order {}\n";
        let out = rewrite_moved_file(text, "App\\Models\\Order", "App\\Domain\\Order", &[]);
        assert!(out.contains("namespace Something\\Else;"), "{out}");
    }

    #[test]
    fn namespace_and_class_split_correctly() {
        assert_eq!(namespace_of("App\\Models\\Order"), "App\\Models");
        assert_eq!(class_of("App\\Models\\Order"), "Order");
        assert_eq!(namespace_of("Order"), "");
        assert_eq!(class_of("Order"), "Order");
    }

    #[test]
    fn a_prefix_mapped_to_several_directories_uses_the_first() {
        let json = r#"{"autoload":{"psr-4":{"App\\":["app/","src/"]}}}"#;
        let r = psr4_roots(json);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].dir, "app/");
    }

    #[test]
    fn a_broken_composer_file_yields_no_roots_rather_than_a_panic() {
        assert!(psr4_roots("").is_empty());
        assert!(psr4_roots("{not json").is_empty());
        assert!(psr4_roots("{}").is_empty());
    }
}

/// Against a real project tree. Opt-in.
///
/// ```sh
/// E_MOVE_PROJECT=/path/to/app cargo test -p e-app live_move -- --ignored --nocapture
/// ```
#[cfg(test)]
mod live_move {
    use super::*;

    #[test]
    #[ignore]
    fn moving_a_model_updates_every_referrer() {
        let Ok(root) = std::env::var("E_MOVE_PROJECT") else {
            eprintln!("set E_MOVE_PROJECT — skipping");
            return;
        };
        let root = PathBuf::from(root);
        let composer = std::fs::read_to_string(root.join("composer.json")).expect("composer.json");
        let roots = psr4_roots(&composer);
        println!("psr-4: {roots:?}");

        // Every .php file under the project, relative — what the editor's
        // ignore-aware walker would hand over.
        let mut files: Vec<PathBuf> = Vec::new();
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "php") {
                    files.push(p.strip_prefix(&root).unwrap().to_path_buf());
                }
            }
        }
        files.sort();
        println!("files: {files:?}");

        let plan = plan_move(
            &roots,
            "App\\Models\\Order",
            "App\\Domain\\Order",
            &files,
            &[],
            |p| std::fs::read_to_string(root.join(p)).ok(),
        )
        .expect("a plan");

        println!("{} -> {}", plan.from.display(), plan.to.display());
        println!("{}", plan.summary());
        for r in plan.rewrites() {
            println!("  {} ({} hits)", r.path.display(), r.hits);
        }

        assert_eq!(plan.to, PathBuf::from("app/Domain/Order.php"));
        // The controller (two references) and the aliased test import.
        assert_eq!(plan.referrer_count(), 2, "controller and test");
        assert_eq!(plan.reference_count(), 3, "use + \\FQN + aliased use");

        let ctrl = plan
            .referrers
            .iter()
            .find(|r| r.path.ends_with("OrderController.php"))
            .unwrap();
        assert!(
            ctrl.updated.contains("use App\\Domain\\Order;"),
            "{}",
            ctrl.updated
        );
        assert!(
            ctrl.updated.contains("use App\\Models\\OrderItem;"),
            "OrderItem must be untouched: {}",
            ctrl.updated
        );
        assert!(
            ctrl.updated.contains("\\App\\Domain\\Order::query()"),
            "{}",
            ctrl.updated
        );

        let test = plan
            .referrers
            .iter()
            .find(|r| r.path.ends_with("OrderTest.php"))
            .unwrap();
        assert!(
            test.updated
                .contains("use App\\Domain\\Order as OrderModel;"),
            "{}",
            test.updated
        );

        let moved = plan.moved.as_ref().unwrap();
        assert!(
            moved.updated.contains("namespace App\\Domain;"),
            "{}",
            moved.updated
        );
        assert!(
            moved.updated.contains("use App\\Support\\Money;"),
            "{}",
            moved.updated
        );
    }
}
