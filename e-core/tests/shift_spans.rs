//! `shift_spans` / `shift_marks`: the colours and git markers kept on screen,
//! moved with an edit, while the real ones are worked out off the UI thread.
use e_core::git::{marks, shift_marks, LineMark};
use e_core::language::Language;
use e_core::syntax::{highlight_lines, shift_spans, LineSpan};

const BLADE: &str = r#"<div class="flex items-center">
    @if ($user)
        <x-button :for="$user" wire:click="save">{{ __('Save') }}</x-button>
    @endif

    <p class="text-sm">Hello, {{ $user->name }}</p>
</div>
"#;

const JS: &str = r#"import { a } from './a.js'

export function load(url, opts) {
    const s = "hello world"
    // fetch it
    return fetch(url, opts).then((r) => r.json())
}

let n = 42
"#;

fn flat(lines: &[Vec<LineSpan>]) -> Vec<Vec<(usize, usize, String)>> {
    lines
        .iter()
        .map(|l| {
            l.iter()
                .map(|s| (s.start, s.end, format!("{:?}", s.kind)))
                .collect()
        })
        .collect()
}

fn line_count(text: &str) -> usize {
    text.split_inclusive('\n').count().max(1)
}

fn edit(text: &str, at: usize, del: usize, ins: &str) -> String {
    format!("{}{}{}", &text[..at], ins, &text[at + del..])
}

fn shifted(lang: Language, old: &str, new: &str) -> Vec<Vec<LineSpan>> {
    let mut lines = highlight_lines(lang, old);
    shift_spans(&mut lines, old, new);
    lines
}

/// Edits that change no token: the shifted spans are exactly what a full
/// highlight of the new text gives.
#[test]
fn an_edit_between_tokens_shifts_to_exactly_the_new_colours() {
    for (lang, text) in [(Language::Blade, BLADE), (Language::JavaScript, JS)] {
        let cases = [
            // Enter at the end of the first line.
            (text.find('\n').unwrap(), 0, "\n"),
            // A blank line inserted, then one removed.
            (text.find("\n\n").unwrap(), 0, "\n   "),
            (text.find("\n\n").unwrap(), 1, ""),
            // Indent a line further.
            (text.find("\n    ").unwrap() + 1, 0, "    "),
        ];
        for (at, del, ins) in cases {
            let new = edit(text, at, del, ins);
            assert_eq!(
                flat(&shifted(lang, text, &new)),
                flat(&highlight_lines(lang, &new)),
                "{lang:?}: {ins:?} at {at} (deleting {del})"
            );
        }
    }
}

#[test]
fn typing_inside_a_string_keeps_its_colour() {
    let at = JS.find("hello").unwrap() + 2;
    let new = edit(JS, at, 0, "XYZ");
    let row = JS[..at].matches('\n').count();
    assert_eq!(
        flat(&shifted(Language::JavaScript, JS, &new))[row],
        flat(&highlight_lines(Language::JavaScript, &new))[row]
    );
}

/// Whatever the edit, the spans fit the new text: one entry per line, each
/// span inside its line; and one git marker per line.
#[test]
fn any_edit_leaves_spans_that_fit_the_new_text() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n.max(1) as u64) as usize
    };
    let inserts = ["x", "\n", "\n\n  ", "\"", "{{ ", "é", "", "<p>\n"];
    for (lang, text) in [(Language::Blade, BLADE), (Language::JavaScript, JS)] {
        let mut old = text.to_string();
        let mut lines = highlight_lines(lang, &old);
        let mut m = marks(text, &old, line_count(&old));
        for _ in 0..3000 {
            let mut at = next(old.len() + 1);
            while !old.is_char_boundary(at) {
                at -= 1;
            }
            let mut end = (at + next(8)).min(old.len());
            while !old.is_char_boundary(end) {
                end -= 1;
            }
            let new = edit(&old, at, end - at, inserts[next(inserts.len())]);
            shift_spans(&mut lines, &old, &new);
            shift_marks(&mut m, &old, &new);
            assert_eq!(lines.len(), line_count(&new), "lines for {new:?}");
            assert_eq!(m.len(), line_count(&new), "markers for {new:?}");
            for (row, (spans, line)) in lines.iter().zip(new.split_inclusive('\n')).enumerate() {
                let len = line.trim_end_matches('\n').trim_end_matches('\r').len();
                for s in spans {
                    assert!(
                        s.start < s.end && s.end <= len,
                        "row {row}: {s:?} in {line:?}"
                    );
                }
            }
            old = new;
            // Now and then the real colours land, as the worker would.
            if next(10) == 0 {
                lines = highlight_lines(lang, &old);
                m = marks(text, &old, line_count(&old));
            }
        }
    }
}

#[test]
fn git_markers_move_with_the_lines() {
    let head = "a\nb\nc\nd\n";
    let old = "a\nB\nc\nd\n";
    let mut m = marks(head, old, line_count(old));
    // Enter after "B": the markers below move down a line, and the edited
    // lines show as changed until the real markers land.
    let new = "a\nB\n\nc\nd\n";
    shift_marks(&mut m, old, new);
    let real = marks(head, new, line_count(new));
    assert_eq!(m.len(), real.len());
    assert_eq!(m[1], Some(LineMark::Modified));
    assert!(m[2].is_some());
    assert_eq!(m[3..], real[3..]);

    // A line removed above a change.
    let old = "a\nb\nc\nD\n";
    let mut m = marks(head, old, line_count(old));
    let new = "a\nc\nD\n";
    shift_marks(&mut m, old, new);
    assert_eq!(m.len(), line_count(new));
    assert_eq!(
        m[2],
        marks(head, new, line_count(new))[2],
        "D keeps its marker"
    );
}
