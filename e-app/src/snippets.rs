//! Code snippets: the built-ins and the user's, offered in the completion
//! popup, and the LSP snippet syntax servers' completions use too. On accept
//! the first stop's placeholder is selected; Tab and ⇧Tab move between stops.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use lsp_types::{CompletionItem, CompletionItemKind};

use e_core::language::Language;

/// User-defined snippets keyed by language id (see [`lang_id`]).
static USER: OnceLock<HashMap<String, Vec<(String, String)>>> = OnceLock::new();

/// Install user snippets loaded from `config.json` (call once at startup).
pub fn set_user(map: HashMap<String, Vec<(String, String)>>) {
    let _ = USER.set(map);
}

/// Stable config key for a language (used in the `snippets` config section).
fn lang_id(language: Language) -> &'static str {
    use Language::*;
    match language {
        Rust => "rust",
        Php => "php",
        Blade => "blade",
        JavaScript => "javascript",
        TypeScript => "typescript",
        Vue => "vue",
        Svelte => "svelte",
        Python => "python",
        Go => "go",
        C => "c",
        Cpp => "cpp",
        Html => "html",
        Css => "css",
        Json => "json",
        Toml => "toml",
        Markdown => "markdown",
        Shell | Makefile => "shell",
        Yaml => "yaml",
        Env => "dotenv",
        _ => "plaintext",
    }
}

fn user_snippets(language: Language) -> Vec<(String, String)> {
    USER.get()
        .and_then(|m| m.get(lang_id(language)))
        .cloned()
        .unwrap_or_default()
}

/// `(prefix, body)` in LSP snippet syntax (see [`expand`]): `${1:name}` is a
/// stop with its placeholder selected, Tab goes on to the next, and `$0` is
/// where the caret ends. Indentation uses four spaces; continuation lines are
/// re-indented to the current line.
fn snippets(language: Language) -> &'static [(&'static str, &'static str)] {
    match language {
        Language::Rust => &[
            ("fn", "fn ${1:name}($2) {\n    $0\n}"),
            ("pubfn", "pub fn ${1:name}($2) {\n    $0\n}"),
            ("test", "#[test]\nfn ${1:name}() {\n    $0\n}"),
            ("impl", "impl ${1:Type} {\n    $0\n}"),
            ("match", "match ${1:value} {\n    $0\n}"),
            ("for", "for ${1:item} in ${2:iter} {\n    $0\n}"),
            ("println", "println!(\"$0\");"),
            ("derive", "#[derive(${1:Debug, Clone})]\n$0"),
        ],
        Language::Php | Language::Blade => &[
            ("fn", "function ${1:name}($2) {\n    $0\n}"),
            ("pubf", "public function ${1:name}($2) {\n    $0\n}"),
            ("privf", "private function ${1:name}($2) {\n    $0\n}"),
            ("class", "class ${1:Name} {\n    $0\n}"),
            (
                "foreach",
                "foreach (${1:$items} as ${2:$item}) {\n    $0\n}",
            ),
            ("if", "if ($1) {\n    $0\n}"),
            ("dd", "dd($0);"),
        ],
        Language::JavaScript
        | Language::TypeScript
        | Language::Tsx
        | Language::Vue
        | Language::Svelte => &[
            ("fn", "function ${1:name}($2) {\n    $0\n}"),
            ("arrow", "const ${1:name} = ($2) => {\n    $0\n}"),
            ("log", "console.log($0);"),
            ("for", "for (let i = 0; i < ${1:n}; i++) {\n    $0\n}"),
            ("if", "if ($1) {\n    $0\n}"),
        ],
        Language::Python => &[
            ("def", "def ${1:name}($2):\n    $0"),
            ("class", "class ${1:Name}:\n    $0"),
            ("for", "for ${1:item} in ${2:iterable}:\n    $0"),
            ("if", "if $1:\n    $0"),
            ("main", "if __name__ == \"__main__\":\n    $0"),
        ],
        Language::Go => &[
            ("func", "func ${1:name}($2) {\n    $0\n}"),
            ("for", "for $1 {\n    $0\n}"),
            ("if", "if $1 {\n    $0\n}"),
        ],
        Language::C | Language::Cpp => &[
            ("main", "int main() {\n    $0\n    return 0;\n}"),
            ("for", "for (int i = 0; i < ${1:n}; i++) {\n    $0\n}"),
            ("if", "if ($1) {\n    $0\n}"),
        ],
        _ => &[],
    }
}

/// The body for a snippet prefix, if any (user snippets take precedence).
pub fn body(language: Language, prefix: &str) -> Option<String> {
    user_snippets(language)
        .into_iter()
        .find(|(p, _)| p == prefix)
        .map(|(_, b)| b)
        .or_else(|| {
            snippets(language)
                .iter()
                .find(|(p, _)| *p == prefix)
                .map(|(_, b)| b.to_string())
        })
}

/// Completion items for snippets whose prefix starts with `word`
/// (user snippets first, then built-ins; deduplicated by prefix).
pub fn completion_items(language: Language, word: &str) -> Vec<CompletionItem> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let user = user_snippets(language);
    let prefixes = user
        .iter()
        .map(|(p, _)| p.clone())
        .chain(snippets(language).iter().map(|(p, _)| p.to_string()));
    for p in prefixes {
        if (word.is_empty() || p.starts_with(word)) && seen.insert(p.clone()) {
            out.push(CompletionItem {
                label: p.clone(),
                insert_text: Some(p),
                kind: Some(CompletionItemKind::SNIPPET),
                detail: Some("snippet".to_string()),
                ..Default::default()
            });
        }
    }
    out
}

/// A snippet ready to insert: its text, and where its tab stops are in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expanded {
    pub text: String,
    /// Byte ranges into `text`, in the order Tab visits them: `$1`, `$2`, …,
    /// then `$0` (the end of the text when the body has none). A range is the
    /// placeholder's text, selected on arrival so typing replaces it.
    pub stops: Vec<(usize, usize)>,
}

/// Expand a snippet body (LSP snippet syntax): continuation lines take the
/// current line's indentation; `$1`, `${1}`, `${1:default}` (which may nest)
/// and `${1|one,two|}` (the first choice) become tab stops; `\$`, `\}` and
/// `\\` are the characters themselves. `$name` is left as written, so PHP's
/// variables need no escaping.
pub fn expand(body: &str, line_indent: &str) -> Expanded {
    let body = body.replace('\n', &format!("\n{line_indent}"));
    let mut text = String::new();
    // (number, start, end) in order of appearance.
    let mut found: Vec<(u32, usize, usize)> = Vec::new();
    let chars: Vec<char> = body.chars().collect();
    let mut i = 0;
    parse_into(&chars, &mut i, &mut text, &mut found, false);

    let mut numbers: Vec<u32> = found.iter().map(|(n, _, _)| *n).collect();
    numbers.sort_unstable();
    numbers.dedup();
    let mut stops: Vec<(usize, usize)> = numbers
        .iter()
        .filter(|n| **n != 0)
        .filter_map(|n| {
            // The first with a placeholder, else the first.
            let mut all = found.iter().filter(|(m, _, _)| m == n);
            all.clone()
                .find(|(_, s, e)| e > s)
                .or_else(|| all.next())
                .map(|(_, s, e)| (*s, *e))
        })
        .collect();
    let last = found
        .iter()
        .find(|(n, _, _)| *n == 0)
        .map(|(_, s, e)| (*s, *e))
        .unwrap_or((text.len(), text.len()));
    stops.push(last);
    Expanded { text, stops }
}

/// Parse until the end, or (`nested`) the `}` closing a placeholder.
fn parse_into(
    chars: &[char],
    i: &mut usize,
    out: &mut String,
    found: &mut Vec<(u32, usize, usize)>,
    nested: bool,
) {
    while *i < chars.len() {
        let c = chars[*i];
        match c {
            '\\' if matches!(chars.get(*i + 1), Some('$' | '}' | '\\')) => {
                out.push(chars[*i + 1]);
                *i += 2;
            }
            '}' if nested => {
                *i += 1;
                return;
            }
            '$' => match (digits(chars, *i + 1), chars.get(*i + 1)) {
                // `$1`
                (Some((n, len)), _) => {
                    found.push((n, out.len(), out.len()));
                    *i += 1 + len;
                }
                // `${1…}`
                (None, Some('{')) if digits(chars, *i + 2).is_some() => {
                    let (n, len) = digits(chars, *i + 2).unwrap_or_default();
                    let from = *i;
                    *i += 2 + len;
                    let start = out.len();
                    match chars.get(*i) {
                        Some('}') => *i += 1,
                        Some(':') => {
                            *i += 1;
                            parse_into(chars, i, out, found, true);
                        }
                        Some('|') => {
                            *i += 1;
                            choice(chars, i, out);
                        }
                        // Not a tab stop after all: the text itself.
                        _ => {
                            out.extend(&chars[from..*i]);
                            continue;
                        }
                    }
                    found.push((n, start, out.len()));
                }
                _ => {
                    out.push('$');
                    *i += 1;
                }
            },
            _ => {
                out.push(c);
                *i += 1;
            }
        }
    }
}

/// `one,two|}` (after the opening `|`): insert the first option.
fn choice(chars: &[char], i: &mut usize, out: &mut String) {
    let mut first = true;
    while *i < chars.len() {
        match chars[*i] {
            '\\' if *i + 1 < chars.len() => {
                if first {
                    out.push(chars[*i + 1]);
                }
                *i += 2;
            }
            ',' => {
                first = false;
                *i += 1;
            }
            '|' if chars.get(*i + 1) == Some(&'}') => {
                *i += 2;
                return;
            }
            c => {
                if first {
                    out.push(c);
                }
                *i += 1;
            }
        }
    }
}

/// The tab-stop number starting at `at` and how many digits it takes.
fn digits(chars: &[char], at: usize) -> Option<(u32, usize)> {
    let n: String = chars
        .get(at..)?
        .iter()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    Some((n.parse().ok()?, n.len()))
}

/// A snippet being filled in: Tab and ⇧Tab move between its stops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub buffer_id: u64,
    /// Absolute byte ranges of the stops, in visiting order.
    pub stops: Vec<(usize, usize)>,
    /// The stop the caret is in.
    pub at: usize,
    /// The document's length when the caret arrived there: whatever it has
    /// grown or shrunk since was typed into this stop.
    pub len: usize,
}

impl Session {
    /// Start at the first stop of `expanded`, inserted at `offset` in a
    /// document now `len` bytes long. `None` when there is nowhere to go
    /// but the end.
    pub fn start(buffer_id: u64, expanded: &Expanded, offset: usize, len: usize) -> Option<Self> {
        (expanded.stops.len() > 1).then(|| Session {
            buffer_id,
            stops: expanded
                .stops
                .iter()
                .map(|(s, e)| (offset + s, offset + e))
                .collect(),
            at: 0,
            len,
        })
    }

    /// Move `by` stops (1 for Tab, -1 for ⇧Tab) with the caret at `caret`
    /// in a document now `len` long. The current stop has taken whatever the
    /// length changed by; the stops after it move along. Returns the range to
    /// select, or `None` when the caret has left the stop (the snippet is over
    /// and Tab is Tab again).
    pub fn advance(&mut self, by: isize, caret: usize, len: usize) -> Option<(usize, usize)> {
        let delta = len as isize - self.len as isize;
        let (s, e) = self.stops[self.at];
        let grown = (e as isize + delta).max(s as isize) as usize;
        if caret < s || caret > grown {
            return None;
        }
        for (i, stop) in self.stops.iter_mut().enumerate() {
            if i == self.at {
                stop.1 = grown;
            } else if stop.0 >= e {
                stop.0 = (stop.0 as isize + delta).max(0) as usize;
                stop.1 = (stop.1 as isize + delta).max(0) as usize;
            }
        }
        self.at = (self.at as isize + by).clamp(0, self.stops.len() as isize - 1) as usize;
        self.len = len;
        Some(self.stops[self.at])
    }

    /// Whether the caret has reached the last stop, which ends the snippet.
    pub fn finished(&self) -> bool {
        self.at + 1 >= self.stops.len()
    }
}

#[cfg(test)]
mod tests {
    use super::{expand, Expanded, Session};

    #[test]
    fn expands_and_reindents() {
        let ex = expand("fn $0() {\n    \n}", "  ");
        let caret = ex.stops[0].0;
        assert_eq!(&ex.text[..caret], "fn ");
        assert!(ex.text.starts_with("fn () {\n"));
        // continuation lines re-indented by two spaces
        assert!(ex.text.contains("\n      \n  }"));
        assert!(!ex.text.contains("$0"));
    }

    #[test]
    fn placeholders_become_stops_in_number_order() {
        let ex = expand("foo(${2:b}, ${1:a})$0", "");
        assert_eq!(ex.text, "foo(b, a)");
        let texts: Vec<&str> = ex.stops.iter().map(|(s, e)| &ex.text[*s..*e]).collect();
        assert_eq!(texts, ["a", "b", ""]);
        assert_eq!(ex.stops[2].0, ex.text.len());
    }

    #[test]
    fn nested_choices_escapes_and_php_variables() {
        let ex = expand(r"${1:new ${2:Foo}()}; ${3|get,post|} \$x \} $item ${x}", "");
        assert_eq!(ex.text, "new Foo(); get $x } $item ${x}");
        let texts: Vec<&str> = ex.stops.iter().map(|(s, e)| &ex.text[*s..*e]).collect();
        assert_eq!(texts, ["new Foo()", "Foo", "get", ""]);
    }

    #[test]
    fn a_body_without_stops_ends_at_its_end() {
        let ex = expand("println!()", "");
        assert_eq!(
            ex,
            Expanded {
                text: "println!()".into(),
                stops: vec![(10, 10)]
            }
        );
        assert!(Session::start(1, &ex, 0, 10).is_none());
    }

    #[test]
    fn tab_follows_what_was_typed() {
        // `foo(a, b)` inserted at 10 in what is now a 30-byte document.
        let ex = expand("foo(${1:a}, ${2:b})$0", "");
        let mut s = Session::start(7, &ex, 10, 30).unwrap();
        assert_eq!(s.stops[0], (14, 15));
        // "a" typed over as "alpha": 4 more bytes, caret at its end.
        assert_eq!(s.advance(1, 19, 34), Some((21, 22)));
        // ⇧Tab goes back to the grown first stop.
        assert_eq!(s.advance(-1, 22, 34), Some((14, 19)));
        assert_eq!(s.advance(1, 19, 34), Some((21, 22)));
        assert_eq!(s.advance(1, 22, 34), Some((23, 23)));
        assert!(s.finished());
    }

    #[test]
    fn leaving_the_stop_ends_the_snippet() {
        let ex = expand("f(${1:x})$0", "");
        let mut s = Session::start(1, &ex, 0, 4).unwrap();
        assert_eq!(s.advance(1, 0, 4), None);
    }
}
