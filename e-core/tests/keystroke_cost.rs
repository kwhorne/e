//! What one keystroke costs on the UI thread, piece by piece, on real files.
//! Opt-in: `E_CORPUS_DIR=… cargo test --release -p e-core --test
//! keystroke_cost -- --ignored --nocapture` (the corpus CI fetches).
use std::path::Path;
use std::time::Instant;

use e_core::language::Language;
use e_core::syntax::{highlight_lines, SyntaxTree};

fn ms(runs: u32, mut f: impl FnMut(u32)) -> f64 {
    f(0);
    let start = Instant::now();
    for i in 0..runs {
        f(i);
    }
    start.elapsed().as_secs_f64() * 1000.0 / runs as f64
}

fn one(path: &Path) {
    let text = std::fs::read_to_string(path).unwrap();
    let lang = Language::from_path(path);
    let mid = (text.len() / 2..text.len())
        .find(|&i| text.as_bytes()[i] == b' ')
        .unwrap_or(text.len());
    let typed = format!("{}x{}", &text[..mid], &text[mid..]);
    let lc = text.split_inclusive('\n').count().max(1);

    let full = ms(10, |_| {
        let _ = highlight_lines(lang, &typed);
    });
    let incr = SyntaxTree::new(lang, &text).map(|(mut tree, mut lines)| {
        ms(100, |i| {
            tree.update(if i % 2 == 0 { &typed } else { &text }, &mut lines)
        })
    });
    let marks = ms(50, |_| {
        let _ = e_core::git::marks(&text, &typed, lc);
    });
    // A file far from HEAD: every third line changed.
    let far: String = text
        .split_inclusive('\n')
        .enumerate()
        .map(|(i, l)| {
            if i % 3 == 0 {
                format!("// {i}\n")
            } else {
                l.to_string()
            }
        })
        .collect();
    let marks_far = ms(20, |_| {
        let _ = e_core::git::marks(&far, &typed, lc);
    });
    let mut undo = e_core::undotree::UndoTree::new(text.clone());
    let record = ms(100, |i| {
        undo.record(
            if i % 2 == 0 { &typed } else { &text },
            i as u64 * 1000,
            700,
        );
    });
    // A lower bound for the editor's rope-to-String copy.
    let copy = ms(100, |_| {
        let _ = std::hint::black_box(text.clone());
    });
    let json = ms(10, |_| {
        let _ = undo.json();
    });
    println!(
        "{:<44} {:>4} KB {:?}\n    full highlight {:>7.2} ms | incremental {:>7} | git marks {:>6.2} ms (far from HEAD {:>6.2} ms) | undo record {:>6.2} ms | text copy {:>5.2} ms | undo json {:>5.2} ms",
        path.file_name().unwrap().to_string_lossy(),
        text.len() / 1024,
        lang,
        full,
        incr.map(|v| format!("{v:.2} ms")).unwrap_or_else(|| "-".into()),
        marks,
        marks_far,
        record,
        copy,
        json,
    );
}

#[test]
#[ignore]
fn cost_of_one_keystroke_on_real_files() {
    let dir = std::env::var("E_CORPUS_DIR").expect("E_CORPUS_DIR");
    let dir = Path::new(&dir);
    println!();
    for rel in [
        "laravel/resources/views/welcome.blade.php",
        "livewire/src/Features/SupportPagination/views/tailwind.blade.php",
        "livewire/js/request/index.js",
        "livewire/src/Features/SupportNavigate/BrowserTest.php",
        "livewire/src/Features/SupportMorphAwareBladeCompilation/UnitTest.php",
    ] {
        one(&dir.join(rel));
    }
}
