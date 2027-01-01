//! Statement classification: does a statement hand back rows, and can it
//! write?
//!
//! Both questions are answered from the statement's words outside string
//! literals and comments. The read-only answer gates writes to production and
//! read-only connections, so it errs towards "writes": a statement is
//! read-only only when it starts with a reading keyword and no writing keyword
//! appears anywhere in it — which also catches writable CTEs (`WITH d AS
//! (DELETE …) SELECT …`), `SELECT … INTO` and `EXPLAIN ANALYZE <write>`. A
//! quoted identifier is never a keyword, but it can still name a function
//! that writes (`pg_catalog."set_config"(…)`).
//!
//! Engines disagree on several lexical points that matter here. MySQL treats
//! `\` inside a string as an escape and `#` as a line comment, and runs the
//! body of `/*! … */`. PostgreSQL (with
//! standard strings) does none of that, but has dollar-quoted strings
//! (`$$ … $$`, `$tag$ … $tag$`) and block comments that nest. A statement
//! written to look harmless under one reading could hide a write under the
//! other, so it is tokenised both ways and counts as read-only only if both
//! readings agree.

/// A word, a quoted identifier, or one of the punctuation marks the rules
/// care about.
#[derive(Debug, PartialEq)]
pub(crate) enum Tok {
    Word(String),
    /// A `"…"` or `` `…` `` name, lowercased. (To MySQL `"…"` is a string,
    /// but taking it for a name only ever finds more writes.)
    Quoted(String),
    Open,
    Close,
    Eq,
    /// A `;`. Only [`scan`] gives these for what follows a statement;
    /// [`spans`] leaves them out.
    Semi,
    /// A `'…'` string or `$$ … $$` body. Only [`spans`] gives these; the
    /// rules here never see them.
    Str,
    /// A comment. Only [`opaque`] asks for these.
    Comment,
}

#[derive(Clone, Copy)]
pub(crate) struct Dialect {
    /// `\` escapes the next character inside `'…'` / `"…"`.
    backslash_escapes: bool,
    /// `#` starts a line comment.
    hash_comments: bool,
    /// `--` starts a comment only before a space (MySQL): `5 --1` is `5 - (-1)`,
    /// and what follows it is SQL.
    spaced_dashes: bool,
    /// MySQL's block comments: the body of `/*! … */` and `/*+ … */` is
    /// SQL, and the first `*/` ends a comment. Otherwise (PostgreSQL) every
    /// `/* … */` is a comment, and they nest.
    mysql_comments: bool,
    /// `$$ … $$` and `$tag$ … $tag$` are strings.
    dollar_quotes: bool,
    /// `E'…'` is a string in which `\` escapes (PostgreSQL's escape
    /// strings), whatever `backslash_escapes` says of plain ones.
    escape_strings: bool,
}

pub(crate) const MYSQLISH: Dialect = Dialect {
    backslash_escapes: true,
    hash_comments: true,
    spaced_dashes: true,
    mysql_comments: true,
    dollar_quotes: false,
    escape_strings: false,
};
/// ClickHouse: as MySQL, but any `--` starts a comment.
pub(crate) const CLICKHOUSE: Dialect = Dialect {
    spaced_dashes: false,
    ..MYSQLISH
};
pub(crate) const STANDARD: Dialect = Dialect {
    backslash_escapes: false,
    hash_comments: false,
    spaced_dashes: false,
    mysql_comments: false,
    dollar_quotes: true,
    escape_strings: true,
};
/// PostgreSQL with `standard_conforming_strings = off`, where `\` escapes
/// in every string, while `#` is still XOR. Neither of the other readings
/// is that server's: MySQL's takes `#` for a comment, the standard one
/// `\'` for the end of a string. Each hid a statement the server ran.
/// SQLite: `'…'` strings with doubled quotes only, `--` and `/* */`
/// comments that end at the first `*/` (they don't nest), nothing else.
/// (`mysql_comments` also reads `/*! … */` as SQL, which SQLite doesn't;
/// no one writes that for SQLite.)
pub(crate) const SQLITE: Dialect = Dialect {
    backslash_escapes: false,
    hash_comments: false,
    spaced_dashes: false,
    mysql_comments: true,
    dollar_quotes: false,
    escape_strings: false,
};

/// How `engine`'s server reads a script — for splitting it into
/// statements and finding its `:params`, where one reading has to be
/// picked. (Whether a statement writes is asked of every reading.)
pub(crate) fn dialect_for(engine: &str) -> Dialect {
    match engine {
        "postgres" | "postgresql" | "pgsql" => STANDARD,
        "sqlite" => SQLITE,
        "clickhouse" | "ch" => CLICKHOUSE,
        // MySQL and MariaDB: `\` escapes, `#` comments.
        _ => MYSQLISH,
    }
}

/// The byte ranges of `sql` that are text, not SQL: strings, quoted names
/// and comments. A `;` or a `:name` in one is not a statement end or a
/// parameter.
pub(crate) fn opaque(sql: &str, d: Dialect) -> Vec<std::ops::Range<usize>> {
    scan(sql, d, true)
        .into_iter()
        .filter(|(t, _)| matches!(t, Tok::Str | Tok::Quoted(_) | Tok::Comment))
        .map(|(_, r)| r)
        .collect()
}

pub(crate) const BACKSLASH_POSTGRES: Dialect = Dialect {
    backslash_escapes: true,
    hash_comments: false,
    spaced_dashes: false,
    mysql_comments: false,
    dollar_quotes: true,
    escape_strings: true,
};

/// The length of the `$tag$` opening a dollar-quoted string at `i`, if one
/// does: `$`, an optional tag (a name not starting with a digit — `$1` is a
/// parameter), `$`. A `$` inside a name (`a$b`) never gets here: names
/// take it in.
fn dollar_tag(chars: &[char], i: usize) -> Option<usize> {
    let mut j = i + 1;
    if chars.get(j).is_some_and(|c| c.is_alphabetic() || *c == '_') {
        while chars
            .get(j)
            .is_some_and(|c| c.is_alphanumeric() || *c == '_')
        {
            j += 1;
        }
    }
    (chars.get(j) == Some(&'$')).then_some(j + 1 - i)
}

/// The tokens the rules look at: no strings, and a `;` only where another
/// statement follows it.
fn tokens(sql: &str, d: Dialect) -> Vec<Tok> {
    let mut toks: Vec<Tok> = scan(sql, d, false)
        .into_iter()
        .map(|(t, _)| t)
        .filter(|t| *t != Tok::Str)
        .collect();
    while toks.last() == Some(&Tok::Semi) {
        toks.pop();
    }
    toks
}

/// Where the statements of `sql` end: the byte offset of every `;` that ends
/// one. Not those inside the body of a trigger or a routine, `BEGIN … END`,
/// which is part of the statement that creates it.
pub(crate) fn statement_ends(sql: &str, d: Dialect) -> Vec<usize> {
    let toks = scan(sql, d, false);
    let word = |i: usize| match toks.get(i) {
        Some((Tok::Word(w), _)) => Some(w.as_str()),
        _ => None,
    };
    let mut ends = Vec::new();
    // Where the statement started, and how deep in blocks we are.
    let (mut start, mut depth) = (0usize, 0usize);
    let mut body = false;
    for (i, (t, r)) in toks.iter().enumerate() {
        match t {
            Tok::Semi if depth == 0 => {
                ends.push(r.start);
                (start, body) = (i + 1, false);
            }
            // `CREATE [OR REPLACE] [DEFINER = a@b] [TEMP] TRIGGER …`.
            Tok::Word(w)
                if matches!(w.as_str(), "trigger" | "procedure" | "function" | "event") =>
            {
                body |= word(start) == Some("create") && i - start <= 8;
            }
            Tok::Word(w) if body && matches!(w.as_str(), "begin" | "case") => {
                // `END CASE` closes one.
                if i == 0 || word(i - 1) != Some("end") {
                    depth += 1;
                }
            }
            // `END IF` and the like close what isn't counted.
            Tok::Word(w) if body && w == "end" => {
                let inner = matches!(
                    word(i + 1),
                    Some("if" | "loop" | "while" | "repeat" | "for")
                );
                if !inner {
                    depth = depth.saturating_sub(1);
                }
            }
            _ => {}
        }
    }
    ends
}

/// What a statement does to the transaction it runs in.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum Tx {
    /// Opens one (`BEGIN`, `START TRANSACTION`).
    Begins,
    /// Ends it, one way or the other. In MySQL, DDL commits it.
    Ends,
    /// MySQL's `SET autocommit = 0`: every statement after it opens one.
    AutocommitOff,
    AutocommitOn,
}

/// What `sql` does to a MySQL session's transaction, if anything. (SQLite
/// tells by itself whether one is open.)
pub(crate) fn mysql_tx(sql: &str) -> Option<Tx> {
    let words: Vec<String> = tokens(sql, MYSQLISH)
        .into_iter()
        .filter_map(|t| match t {
            Tok::Word(w) | Tok::Quoted(w) => Some(w),
            _ => None,
        })
        .collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["begin", ..] | ["start", "transaction", ..] => Some(Tx::Begins),
        ["rollback", "to", ..] | ["rollback", "work", "to", ..] => None,
        [.., "and", "chain"] if matches!(words[0], "commit" | "rollback") => Some(Tx::Begins),
        ["commit" | "rollback", ..] => Some(Tx::Ends),
        ["create" | "drop", "temporary", ..] => None,
        ["create" | "drop" | "alter" | "truncate" | "rename" | "grant" | "revoke", ..] => {
            Some(Tx::Ends)
        }
        ["set", rest @ ..] => match rest.iter().position(|w| *w == "autocommit") {
            Some(i) => match rest.get(i + 1) {
                Some(&"0" | &"off" | &"false") => Some(Tx::AutocommitOff),
                _ => Some(Tx::AutocommitOn),
            },
            None => None,
        },
        _ => None,
    }
}

/// The tokens with where each one is in `sql`, as a byte range (a quoted
/// name's includes its quotes).
pub(crate) fn spans(sql: &str, d: Dialect) -> Vec<(Tok, std::ops::Range<usize>)> {
    let mut toks = scan(sql, d, false);
    toks.retain(|(t, _)| *t != Tok::Semi);
    toks
}

/// The tokens with every `;`, and with the comments too when `comments`.
fn scan(sql: &str, d: Dialect, comments: bool) -> Vec<(Tok, std::ops::Range<usize>)> {
    let chars: Vec<char> = sql.chars().collect();
    // The byte offset of each char, and of the end.
    let at: Vec<usize> = sql
        .char_indices()
        .map(|(b, _)| b)
        .chain(std::iter::once(sql.len()))
        .collect();
    let byte = |i: usize| at[i.min(chars.len())];
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        // PostgreSQL's `E'…'`: an escape string, where `\'` is a quote. Only
        // where `E` starts a word, so `name'…'` stays a name and a string.
        let escape_string = d.escape_strings
            && matches!(c, 'E' | 'e')
            && next == Some('\'')
            && !(i > 0 && (chars[i - 1].is_alphanumeric() || matches!(chars[i - 1], '_' | '$')));
        if escape_string {
            let mut j = i + 2;
            while j < chars.len() {
                if chars[j] == '\\' {
                    j += 2;
                    continue;
                }
                if chars[j] == '\'' {
                    if chars.get(j + 1) == Some(&'\'') {
                        j += 2;
                        continue;
                    }
                    break;
                }
                j += 1;
            }
            out.push((Tok::Str, byte(i)..byte(j + 1)));
            i = j + 1;
            continue;
        }
        match c {
            '\'' | '"' | '`' => {
                // Skip to the matching quote; a doubled quote stays inside.
                let mut j = i + 1;
                while j < chars.len() {
                    if d.backslash_escapes && c != '`' && chars[j] == '\\' {
                        j += 2;
                        continue;
                    }
                    if chars[j] == c {
                        if chars.get(j + 1) == Some(&c) {
                            j += 2;
                            continue;
                        }
                        break;
                    }
                    j += 1;
                }
                if c != '\'' {
                    let name: String = chars[i + 1..j.min(chars.len())].iter().collect();
                    out.push((Tok::Quoted(name.to_lowercase()), byte(i)..byte(j + 1)));
                } else {
                    out.push((Tok::Str, byte(i)..byte(j + 1)));
                }
                i = j + 1;
            }
            '$' if d.dollar_quotes && dollar_tag(&chars, i).is_some() => {
                let len = dollar_tag(&chars, i).unwrap_or(1);
                let tag = &chars[i..i + len];
                let mut j = i + len;
                while j < chars.len() && !chars[j..].starts_with(tag) {
                    j += 1;
                }
                out.push((Tok::Str, byte(i)..byte(j + len)));
                i = j + len;
            }
            '-' if next == Some('-')
                && (!d.spaced_dashes
                    || chars
                        .get(i + 2)
                        .is_none_or(|c| c.is_whitespace() || c.is_control())) =>
            {
                let start = i;
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                if comments {
                    out.push((Tok::Comment, byte(start)..byte(i)));
                }
            }
            '#' if d.hash_comments => {
                let start = i;
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                if comments {
                    out.push((Tok::Comment, byte(start)..byte(i)));
                }
            }
            // MySQL runs the body of `/*! … */`, MariaDB that of `/*M! … */` too
            // (and hints in `/*+ … */` are still SQL), so there only a plain
            // block comment is skipped.
            '/' if next == Some('*')
                && !(d.mysql_comments
                    && matches!(
                        (chars.get(i + 2), chars.get(i + 3)),
                        (Some('!' | '+'), _) | (Some('M'), Some('!'))
                    )) =>
            {
                let start = i;
                i += 2;
                let mut depth = 1;
                while i < chars.len() {
                    if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                        i += 2;
                        depth -= 1;
                        if depth == 0 || d.mysql_comments {
                            break;
                        }
                    } else if !d.mysql_comments && chars[i] == '/' && chars.get(i + 1) == Some(&'*')
                    {
                        i += 2;
                        depth += 1;
                    } else {
                        i += 1;
                    }
                }
                if comments {
                    out.push((Tok::Comment, byte(start)..byte(i)));
                }
            }
            '(' => {
                out.push((Tok::Open, byte(i)..byte(i + 1)));
                i += 1;
            }
            ')' => {
                out.push((Tok::Close, byte(i)..byte(i + 1)));
                i += 1;
            }
            ';' => {
                out.push((Tok::Semi, byte(i)..byte(i + 1)));
                i += 1;
            }
            '=' => {
                out.push((Tok::Eq, byte(i)..byte(i + 1)));
                i += 1;
            }
            c if c.is_alphanumeric() || c == '_' => {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$')
                {
                    i += 1;
                }
                out.push((
                    Tok::Word(chars[start..i].iter().collect::<String>().to_lowercase()),
                    byte(start)..byte(i),
                ));
            }
            _ => i += 1,
        }
    }
    out
}

/// The statement's first keyword, skipping leading comments and `(`. A
/// quoted name where the keyword should be is no keyword (`"select"` is a
/// column), so it gives a word that matches none.
fn first_word(toks: &[Tok]) -> Option<&str> {
    toks.iter().find_map(|t| match t {
        Tok::Word(w) => Some(w.as_str()),
        Tok::Quoted(_) => Some("\""),
        _ => None,
    })
}

/// Whether the statement is a query, and so has a grid to show even when the
/// server names no columns for it. Leading comments don't count.
pub(crate) fn returns_rows(sql: &str) -> bool {
    matches!(
        first_word(&tokens(sql, MYSQLISH)),
        Some("select" | "show" | "pragma" | "explain" | "describe" | "desc" | "with")
    )
}

/// Whether the statement is a read the server can be told to stop early: it
/// starts with SELECT, WITH, VALUES or TABLE and only reads, so it can be
/// wrapped as `SELECT * FROM (…) LIMIT n`.
pub(crate) fn limitable(sql: &str) -> bool {
    matches!(
        first_word(&tokens(sql, MYSQLISH)),
        Some("select" | "with" | "values" | "table")
    ) && is_read_only(sql)
}

/// Keywords that make a statement write, wherever they appear.
const WRITE_WORDS: &[&str] = &[
    "insert", "update", "delete", "merge", "upsert", "truncate", "drop", "alter", "create",
    "rename", "grant", "revoke", // `SELECT … INTO new_table` / `INTO OUTFILE`.
    "into",
];

/// PostgreSQL functions that change state from inside a SELECT. Unlike a
/// keyword, a function can be named in quotes (`"set_config"(…)`), so these
/// count quoted too.
const WRITE_FUNCTIONS: &[&str] = &[
    "setval",
    "nextval",
    "set_config",
    "pg_terminate_backend",
    "pg_cancel_backend",
    "pg_reload_conf",
    "pg_switch_wal",
    "pg_promote",
    "lo_import",
    "lo_export",
    "lo_unlink",
    "dblink_exec",
];

/// SQLite pragmas that take an argument yet only read.
const READING_PRAGMAS: &[&str] = &[
    "table_info",
    "table_xinfo",
    "index_list",
    "index_info",
    "index_xinfo",
    "foreign_key_list",
    "foreign_key_check",
    "integrity_check",
    "quick_check",
    "table_list",
];

fn read_only_in(sql: &str, d: Dialect) -> bool {
    let toks = tokens(sql, d);
    let words = || {
        toks.iter().filter_map(|t| match t {
            Tok::Word(w) => Some(w.as_str()),
            _ => None,
        })
    };
    let writes = || {
        toks.iter().any(|t| match t {
            Tok::Word(w) => {
                WRITE_WORDS.contains(&w.as_str()) || WRITE_FUNCTIONS.contains(&w.as_str())
            }
            Tok::Quoted(name) => WRITE_FUNCTIONS.contains(&name.as_str()),
            _ => false,
        })
    };
    // Sent as one, they run as one: `SELECT 1; CALL purge()`. Only a single
    // statement can be vouched for.
    if toks.contains(&Tok::Semi) {
        return false;
    }
    match first_word(&toks) {
        Some("select" | "with" | "values" | "table" | "show" | "describe" | "desc") => !writes(),
        // A plain EXPLAIN only plans; EXPLAIN ANALYZE runs the statement.
        Some("explain") => !(words().any(|w| w == "analyze" || w == "analyse") && writes()),
        Some("pragma") => {
            if toks.contains(&Tok::Eq) {
                return false;
            }
            if !toks.contains(&Tok::Open) {
                return true; // `PRAGMA user_version` reads
            }
            // `PRAGMA [schema.]name(arg)`: the name is the word before `(`.
            let open = toks.iter().position(|t| *t == Tok::Open).unwrap_or(0);
            matches!(
                toks[..open].last(),
                Some(Tok::Word(w)) if READING_PRAGMAS.contains(&w.as_str())
            )
        }
        _ => false,
    }
}

/// Whether the statement only reads. Conservative: anything it can't vouch for
/// counts as a write.
pub fn is_read_only(sql: &str) -> bool {
    read_only_in(sql, MYSQLISH)
        && read_only_in(sql, CLICKHOUSE)
        && read_only_in(sql, STANDARD)
        && read_only_in(sql, BACKSLASH_POSTGRES)
}

fn rollback_in(sql: &str, d: Dialect) -> bool {
    let toks = tokens(sql, d);
    // Each token as a word; a quoted name as `"`, punctuation as nothing.
    let words: Vec<Option<&str>> = toks
        .iter()
        .map(|t| match t {
            Tok::Word(w) => Some(w.as_str()),
            Tok::Quoted(_) => Some("\""),
            _ => None,
        })
        .collect();
    let rest = match words.as_slice() {
        [Some("rollback" | "abort"), Some("work" | "transaction"), rest @ ..]
        | [Some("rollback" | "abort"), rest @ ..] => rest,
        _ => return false,
    };
    match rest {
        [] | [Some("and"), Some("chain")] | [Some("and"), Some("no"), Some("chain")] => true,
        // `TO [SAVEPOINT] name`.
        [Some("to"), Some("savepoint"), Some(_)] => true,
        [Some("to"), Some(name)] => *name != "savepoint",
        _ => false,
    }
}

/// Whether the statement only ends (or goes back within) the transaction:
/// `ROLLBACK`, `ABORT` or `ROLLBACK TO SAVEPOINT`, and nothing else. That
/// discards changes rather than making them, and a session left in a failed
/// transaction can do nothing else, so a read-only connection lets it
/// through. (`ROLLBACK PREPARED` throws away another transaction's work and
/// doesn't count.)
pub(crate) fn is_rollback(sql: &str) -> bool {
    rollback_in(sql, MYSQLISH)
        && rollback_in(sql, CLICKHOUSE)
        && rollback_in(sql, STANDARD)
        && rollback_in(sql, BACKSLASH_POSTGRES)
}

fn destructive_in(sql: &str, d: Dialect) -> Option<&'static str> {
    let toks = tokens(sql, d);
    let word = |i: usize| match toks.get(i) {
        Some(Tok::Word(w)) => Some(w.as_str()),
        _ => None,
    };
    for (i, t) in toks.iter().enumerate() {
        let Tok::Word(w) = t else { continue };
        match w.as_str() {
            // `DROP TABLE`, and `ALTER TABLE … DROP COLUMN` with it.
            "drop" => return Some("DROP"),
            // MySQL also has a `TRUNCATE(x, d)` number function.
            "truncate" if toks.get(i + 1) != Some(&Tok::Open) => return Some("TRUNCATE"),
            "delete" | "update" => {
                // The statement verb only: at the start, after `(` or `)` (a
                // CTE's body, the statement after a CTE) or after EXPLAIN's
                // words — not `FOR UPDATE`, `ON DELETE CASCADE` or
                // `ON DUPLICATE KEY UPDATE`.
                let verb = i == 0
                    || matches!(toks.get(i - 1), Some(Tok::Open | Tok::Close | Tok::Semi))
                    || matches!(
                        word(i - 1),
                        Some("explain" | "analyze" | "analyse" | "verbose")
                    );
                if !verb {
                    continue;
                }
                // Its own WHERE: at its own depth, before the statement (or
                // the parenthesis it sits in) ends — not one in a subquery.
                let mut depth = 0i32;
                let mut has_where = false;
                for t in &toks[i + 1..] {
                    match t {
                        Tok::Open => depth += 1,
                        Tok::Close => {
                            depth -= 1;
                            if depth < 0 {
                                break;
                            }
                        }
                        Tok::Word(w) if depth == 0 && w == "where" => {
                            has_where = true;
                            break;
                        }
                        _ => {}
                    }
                }
                if !has_where {
                    return Some(if w == "delete" {
                        "DELETE without WHERE"
                    } else {
                        "UPDATE without WHERE"
                    });
                }
            }
            _ => {}
        }
    }
    None
}

/// If the statement destroys data wholesale — DROP (also `ALTER … DROP`),
/// TRUNCATE, or a DELETE or UPDATE with no WHERE of its own — a short reason
/// for the confirmation; otherwise `None`. Comments, strings and quoted names
/// don't count, and as with [`is_read_only`] both readings are taken: either
/// one finding a reason is enough.
pub fn is_destructive(sql: &str) -> Option<&'static str> {
    destructive_in(sql, MYSQLISH)
        .or_else(|| destructive_in(sql, CLICKHOUSE))
        .or_else(|| destructive_in(sql, STANDARD))
        .or_else(|| destructive_in(sql, BACKSLASH_POSTGRES))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_mysql_runs_of_a_comment_counts() {
        for sql in [
            "SELECT 1 --1; DELETE FROM t",
            "SELECT 1 --1 INTO OUTFILE '/tmp/x'",
            "SELECT 1 /*M!; DELETE FROM t */",
            "SELECT 1 /*M!100100 INTO OUTFILE '/tmp/x' */",
        ] {
            assert!(!is_read_only(sql), "{sql}");
        }
        for sql in [
            "SELECT 1 -- delete it",
            "SELECT 1 --\n",
            "SELECT 1 --",
            "SELECT 5 --1",
            "SELECT 1 /* More: delete */",
        ] {
            assert!(is_read_only(sql), "{sql}");
        }
        // Two statements to MySQL, and one with a comment to the others.
        let sql = "SELECT 1 --1; SELECT 2";
        assert_eq!(statement_ends(sql, dialect_for("mysql")).len(), 1);
        assert!(statement_ends(sql, dialect_for("clickhouse")).is_empty());
        assert!(statement_ends(sql, dialect_for("sqlite")).is_empty());
    }

    #[test]
    fn only_one_statement_can_be_vouched_for() {
        for sql in [
            "EXPLAIN SELECT 1; DELETE FROM users",
            "SELECT 1; SET SESSION TRANSACTION READ WRITE",
            "SELECT 1; CALL p()",
            "SELECT 1; REPLACE t VALUES (1)",
            "SELECT 1 /* ; */; CALL p()",
        ] {
            assert!(!is_read_only(sql), "{sql}");
        }
        for sql in ["SELECT 1;", "SELECT 1 ; ; -- done", "SELECT ';'"] {
            assert!(is_read_only(sql), "{sql}");
        }
        assert!(is_rollback("ROLLBACK;"));
        assert!(!is_rollback("ROLLBACK; DELETE FROM t"));
        assert!(is_destructive("SELECT 1; DELETE FROM t").is_some());
    }

    #[test]
    fn what_a_statement_does_to_mysqls_transaction() {
        for (sql, want) in [
            ("begin", Some(Tx::Begins)),
            ("/* x */ START TRANSACTION READ ONLY", Some(Tx::Begins)),
            ("COMMIT", Some(Tx::Ends)),
            ("COMMIT AND CHAIN", Some(Tx::Begins)),
            ("ROLLBACK TO SAVEPOINT a", None),
            ("SET @@autocommit = 0", Some(Tx::AutocommitOff)),
            ("SET SESSION autocommit = ON", Some(Tx::AutocommitOn)),
            ("CREATE TEMPORARY TABLE t (a int)", None),
            ("ALTER TABLE t ADD b int", Some(Tx::Ends)),
            ("UPDATE t SET a = 1", None),
        ] {
            assert_eq!(mysql_tx(sql), want, "{sql}");
        }
    }

    #[test]
    fn destruction_is_found_past_comments_and_inside_statements() {
        assert_eq!(is_destructive("-- tidy up\nDROP TABLE users"), Some("DROP"));
        assert_eq!(
            is_destructive("/* nightly */ DELETE FROM orders"),
            Some("DELETE without WHERE")
        );
        assert_eq!(is_destructive("# mysql\ntruncate t"), Some("TRUNCATE"));
        assert_eq!(
            is_destructive("ALTER TABLE users DROP COLUMN email"),
            Some("DROP")
        );
        assert_eq!(
            is_destructive(
                "WITH gone AS (DELETE FROM orders RETURNING id) SELECT count(*) FROM gone"
            ),
            Some("DELETE without WHERE")
        );
        assert_eq!(
            is_destructive("WITH x AS (SELECT 1) UPDATE orders SET total = 0"),
            Some("UPDATE without WHERE")
        );
        assert_eq!(
            is_destructive("EXPLAIN ANALYZE DELETE FROM t"),
            Some("DELETE without WHERE")
        );
        // A WHERE in a subquery isn't the statement's own.
        assert_eq!(
            is_destructive("DELETE FROM t USING (SELECT id FROM u WHERE u.x = 1) s"),
            Some("DELETE without WHERE")
        );
        assert_eq!(
            is_destructive("UPDATE t SET note = 'where'"),
            Some("UPDATE without WHERE")
        );
        // MySQL runs `/*! … */`.
        assert_eq!(is_destructive("/*! DROP TABLE t */"), Some("DROP"));
    }

    #[test]
    fn what_isnt_destruction_stays_quiet() {
        assert_eq!(
            is_destructive("DELETE FROM t WHERE id IN (SELECT id FROM u)"),
            None
        );
        assert_eq!(
            is_destructive("UPDATE t SET a = (SELECT 1) WHERE id = 2"),
            None
        );
        assert_eq!(
            is_destructive("SELECT * FROM t WHERE id = 1 FOR UPDATE"),
            None
        );
        assert_eq!(
            is_destructive(
                "CREATE TABLE c (p_id INT REFERENCES p ON DELETE CASCADE ON UPDATE CASCADE)"
            ),
            None
        );
        assert_eq!(
            is_destructive("INSERT INTO t (id, n) VALUES (1, 2) ON DUPLICATE KEY UPDATE n = 2"),
            None
        );
        assert_eq!(
            is_destructive("INSERT INTO t (id) VALUES (1) ON CONFLICT (id) DO UPDATE SET n = 2"),
            None
        );
        assert_eq!(is_destructive("SELECT TRUNCATE(1.234, 1)"), None);
        assert_eq!(is_destructive("SELECT 'drop table x' AS note"), None);
        assert_eq!(is_destructive("-- DROP TABLE users\nSELECT 1"), None);
        assert_eq!(is_destructive("SELECT \"delete\" FROM t"), None);
    }

    #[test]
    fn plain_reads_are_read_only() {
        for sql in [
            "SELECT * FROM users",
            "  select 1",
            "(SELECT 1) UNION (SELECT 2)",
            "SHOW TABLES",
            "DESCRIBE users",
            "desc\nusers",
            "WITH t AS (SELECT 1) SELECT * FROM t",
            "EXPLAIN SELECT * FROM users",
            "EXPLAIN DELETE FROM users",
            "EXPLAIN ANALYZE SELECT * FROM users",
            "PRAGMA user_version",
            "PRAGMA table_info(\"users\")",
            "SELECT replace(name, 'a', 'b') FROM users",
            "SELECT 'delete from users' AS s",
            "SELECT \"update\" FROM t",
            "SELECT 1 /* drop table x */",
        ] {
            assert!(is_read_only(sql), "{sql}");
        }
    }

    #[test]
    fn writes_are_not_read_only() {
        for sql in [
            "DELETE FROM users",
            "update users set a = 1",
            "INSERT INTO t VALUES (1)",
            "DROP TABLE t",
            "SET SESSION TRANSACTION READ WRITE",
            "BEGIN",
            "CALL p()",
            "COPY t FROM '/tmp/x'",
            "WITH d AS (DELETE FROM users RETURNING *) SELECT * FROM d",
            "EXPLAIN ANALYZE DELETE FROM users",
            "EXPLAIN (ANALYZE, BUFFERS) UPDATE users SET a = 1",
            "SELECT * INTO backup FROM users",
            "SELECT * FROM users INTO OUTFILE '/tmp/u'",
            "SELECT setval('users_id_seq', 1)",
            "SELECT * FROM users FOR UPDATE",
            "PRAGMA user_version = 3",
            "PRAGMA journal_mode(WAL)",
            "SELECT 1 /*! , (SELECT 1 INTO @x) */",
        ] {
            assert!(!is_read_only(sql), "{sql}");
        }
    }

    #[test]
    fn leading_comments_dont_hide_the_verb() {
        assert!(is_read_only("-- list them\nSELECT * FROM users"));
        assert!(is_read_only("/* hi */ SELECT 1"));
        assert!(!is_read_only("-- harmless\nDELETE FROM users"));
        assert!(returns_rows("-- list them\nSELECT * FROM users"));
        assert!(returns_rows("/* hi */\nshow tables"));
        assert!(!returns_rows("-- x\nUPDATE t SET a = 1"));
    }

    #[test]
    fn a_dialect_trick_cannot_hide_a_write() {
        // PostgreSQL ends the string at `\'`; MySQL doesn't. Under the MySQL
        // reading the DELETE looks quoted, but Postgres would run it.
        let sql = "WITH a AS (SELECT 'x\\'), d AS (DELETE FROM t RETURNING 1) SELECT ''";
        assert!(!is_read_only(sql));
        // `#` is a comment to MySQL, an operator to Postgres.
        let sql = "WITH a AS (SELECT 1 # 1), d AS (DELETE FROM t RETURNING 1) SELECT 1";
        assert!(!is_read_only(sql));
    }

    #[test]
    fn a_quoted_function_name_still_counts() {
        // Turning PostgreSQL's read-only session off from inside a SELECT.
        for sql in [
            "SELECT pg_catalog.\"set_config\"('default_transaction_read_only', 'off', false)",
            "SELECT \"set_config\"('default_transaction_read_only', 'off', false)",
            "SELECT \"SetVal\"('s', 1)",
            "SELECT `nextval`('s')",
        ] {
            assert!(!is_read_only(sql), "{sql}");
        }
        // A quoted name isn't a keyword, though.
        assert!(is_read_only("SELECT \"into\", `drop` FROM t"));
        assert!(!is_read_only("\"select\" FROM t"));
    }

    #[test]
    fn dollar_quotes_are_strings_to_postgres() {
        // Read as `'…'` strings, the quotes hid the DELETE.
        for sql in [
            "WITH a AS (SELECT $$ ' $$), d AS (DELETE FROM t RETURNING 1) SELECT $$ ' $$",
            "WITH a AS (SELECT $q$ ' $q$), d AS (DELETE FROM t RETURNING 1) SELECT $q$ ' $q$",
        ] {
            assert!(!is_read_only(sql), "{sql}");
            assert_eq!(is_destructive(sql), Some("DELETE without WHERE"), "{sql}");
        }
        // To PostgreSQL what's inside one is a string. (MySQL has no dollar
        // quotes, so the statement as a whole still isn't vouched for.)
        let pg = |sql| read_only_in(sql, STANDARD);
        assert!(pg("SELECT $$delete from t$$"));
        assert!(pg("SELECT $body$ drop table x $body$ AS s"));
        assert!(!is_read_only("SELECT $$delete from t$$"));
        // A tag must match: `$a$` doesn't end at `$b$`.
        assert!(pg("SELECT $a$ $b$ drop $b$ $a$"));
        // `a$b$` is a name and `$1$` no tag, not quotes.
        assert!(!pg("SELECT a$b$ FROM t; DELETE FROM t; SELECT $b$"));
        assert!(!pg("SELECT $1$ FROM t; DELETE FROM t; SELECT $1$"));
    }

    #[test]
    fn postgres_escape_strings_and_xor_hide_nothing() {
        // To PostgreSQL `E'\''` is a quote and `#` is XOR, so the DELETE
        // runs; MySQL's reading took `#` for a comment, the standard one
        // `\'` for the end of a string. Each hid it.
        let sql = "SELECT E'\\'', 1 # 1; DELETE FROM t; --'";
        assert!(!is_read_only(sql), "{sql}");
        // With standard_conforming_strings off, a plain string escapes too.
        let sql = "SELECT 'x\\'', 1 # 1; DELETE FROM t; --'";
        assert!(!is_read_only(sql), "{sql}");
        // An escape string reads as a string; a name ending in E doesn't
        // start one.
        assert!(read_only_in("SELECT E'it\\'s' AS s", STANDARD));
        assert!(is_read_only("SELECT name FROM users WHERE note = 'safe'"));
        assert!(read_only_in("SELECT type'x' FROM t", STANDARD));
    }

    #[test]
    fn postgres_block_comments_nest() {
        // PostgreSQL's comment ends at the second `*/`, so the quote after the
        // first one is inside it and the DELETE runs.
        let sql = "WITH a AS (SELECT 1 /* /* */ ' */), d AS (DELETE FROM t RETURNING 1) SELECT '1'";
        assert!(!is_read_only(sql));
        assert_eq!(is_destructive(sql), Some("DELETE without WHERE"));
        assert!(read_only_in(
            "/* outer /* inner */ still a comment */ SELECT 1",
            STANDARD
        ));
        // `/*! … */` is SQL only to MySQL; to PostgreSQL it is a comment.
        let sql = "WITH a AS (SELECT 1 /*! ' */), d AS (DELETE FROM t RETURNING 1) SELECT '1'";
        assert!(!is_read_only(sql));
        assert_eq!(is_destructive(sql), Some("DELETE without WHERE"));
    }

    #[test]
    fn rollbacks_are_recognised() {
        for sql in [
            "ROLLBACK",
            "rollback;",
            "ROLLBACK WORK",
            "ROLLBACK TRANSACTION AND NO CHAIN",
            "ABORT",
            "ROLLBACK TO SAVEPOINT sp1",
            "ROLLBACK TO sp1",
            "ROLLBACK TRANSACTION TO SAVEPOINT \"Sp 1\"",
            "-- give up\nROLLBACK",
        ] {
            assert!(is_rollback(sql), "{sql}");
        }
        for sql in [
            "ROLLBACK PREPARED 'tx1'",
            "ROLLBACK; DELETE FROM t",
            "ROLLBACK TO SAVEPOINT",
            "SELECT 1",
            "ROLLBACK /* x */ AND DROP",
        ] {
            assert!(!is_rollback(sql), "{sql}");
        }
    }
}
