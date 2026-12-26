//! How the Markdown preview follows the editor: line by line, so the text at
//! the top of the editor is at the top of the preview, however much taller an
//! image or a table is drawn than written. The rules are plain numbers, tested
//! below; `markdown_view` feeds them the layout.

use std::ops::Range;

/// Pairs of a source line (0-based) and where it is drawn, both rising. A line
/// between two of them is drawn in proportion.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Anchors(Vec<(f64, f64)>);

impl Anchors {
    /// From the lines each block is written on and the top and bottom it is
    /// drawn at, and the number of lines and the height of it all.
    pub fn new(
        blocks: impl IntoIterator<Item = (Range<usize>, (f64, f64))>,
        lines: usize,
        height: f64,
    ) -> Self {
        let mut at = vec![(0.0, 0.0)];
        // Whether the last pair is the end of a block, which the start of the
        // next one, below the gap between them, goes before.
        let mut ended = false;
        for (source, (top, bottom)) in blocks {
            let last = at.last_mut().expect("never empty");
            let start = source.start as f64;
            if start > last.0 {
                at.push((start, top));
            } else if start == last.0 && ended {
                last.1 = top;
            }
            let last = at.last_mut().expect("never empty");
            let end = source.end as f64;
            if end > last.0 {
                at.push((end, bottom));
            } else if end == last.0 {
                // Another block on the same line: an image after its text.
                last.1 = last.1.max(bottom);
            }
            ended = true;
        }
        let last = at.last_mut().expect("never empty");
        if lines as f64 > last.0 {
            at.push((lines as f64, height));
        } else {
            last.1 = height;
        }
        Anchors(at)
    }

    /// Where a line is drawn.
    pub fn y_of(&self, line: f64) -> f64 {
        between(&self.0, line, |p| *p)
    }

    /// The line drawn at `y`.
    pub fn line_at(&self, y: f64) -> f64 {
        between(&self.0, y, |p| (p.1, p.0))
    }
}

/// The value at `x` on the line through `points`, read as `(x, y)` by `f`.
fn between(points: &[(f64, f64)], x: f64, f: impl Fn(&(f64, f64)) -> (f64, f64)) -> f64 {
    let after = points.partition_point(|p| f(p).0 <= x);
    let Some(before) = after.checked_sub(1).map(|i| f(&points[i])) else {
        return points.first().map_or(0.0, |p| f(p).1);
    };
    match points.get(after).map(f) {
        Some(next) => before.1 + (next.1 - before.1) * (x - before.0) / (next.0 - before.0),
        None => before.1,
    }
}

/// What the editor shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditorView {
    /// The line at its top, 0-based; 3.5 is halfway through line 3.
    pub line: f64,
    /// How far it is scrolled, and how far it can be.
    pub y: f64,
    pub max: f64,
    pub height: f64,
}

/// How far to scroll the preview, which can go to `max`. Over the editor's last
/// screenful it gains on the text, so that both reach their end together.
pub fn synced(anchors: &Anchors, ed: EditorView, max: f64) -> f64 {
    if ed.max <= 0.0 {
        return 0.0;
    }
    let y = anchors.y_of(ed.line).clamp(0.0, max.max(0.0));
    let last_screen = ed.height.min(ed.max).max(1.0);
    let t = (1.0 - (ed.max - ed.y) / last_screen).clamp(0.0, 1.0);
    y + (max.max(0.0) - y) * t
}

/// Whether the preview is where the editor put it or where the reader did.
/// Outlives the preview's view, which is built anew on every change to the
/// text: a box ticked further down than the editor is stays in sight.
#[derive(Debug, Default)]
pub struct Follow {
    /// Where the editor was scrolled to when last asked.
    editor: Option<f64>,
    /// Where the preview was last told to go, and where it is.
    asked: f64,
    y: f64,
    /// Where the reader scrolled it, until the editor scrolls.
    own: Option<f64>,
}

impl Follow {
    /// A new view starts at the top.
    pub fn rebuilt(&mut self) {
        self.y = 0.0;
    }

    /// Where the preview goes, with the editor scrolled to `editor`; `synced`
    /// is the place that matches it.
    pub fn place(&mut self, editor: f64, synced: f64, max: f64) -> f64 {
        if self.editor.replace(editor) != Some(editor) {
            self.own = None;
        }
        self.asked = self.own.unwrap_or(synced).clamp(0.0, max.max(0.0));
        self.asked
    }

    /// The reader followed a link to `y`: theirs, as if they had scrolled there.
    pub fn go(&mut self, y: f64, max: f64) -> f64 {
        self.asked = y.clamp(0.0, max.max(0.0));
        self.own = Some(self.asked);
        self.asked
    }

    /// The preview moved to `y`: as told, by the reader, or because what it
    /// shows got shorter.
    pub fn scrolled(&mut self, y: f64, max: f64) {
        if y == self.y {
            return;
        }
        self.y = y;
        let as_told = (y - self.asked).abs() <= 1.0;
        let shorter = y < self.asked && max - y <= 1.0;
        if self.own.is_some() || !(as_told || shorter) {
            self.own = Some(y);
        }
    }

    pub fn y(&self) -> f64 {
        self.y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A heading, a paragraph on lines 2–3, a tall image on line 5, two items.
    fn anchors() -> Anchors {
        Anchors::new(
            [
                (0..1, (28.0, 60.0)),
                (2..4, (70.0, 90.0)),
                (5..6, (100.0, 500.0)),
                (7..8, (510.0, 530.0)),
                (8..9, (540.0, 560.0)),
            ],
            10,
            590.0,
        )
    }

    #[test]
    fn blocks_are_drawn_where_they_are_written() {
        let a = anchors();
        assert_eq!(a.y_of(0.0), 0.0);
        assert_eq!(a.y_of(2.0), 70.0);
        assert_eq!(a.y_of(3.0), 80.0);
        assert_eq!(a.y_of(5.0), 100.0);
        assert_eq!(a.y_of(5.5), 300.0);
        assert_eq!(a.y_of(7.0), 510.0);
        // An item's own top, not the end of the one before it.
        assert_eq!(a.y_of(8.0), 540.0);
        assert_eq!(a.y_of(10.0), 590.0);
        assert_eq!(a.y_of(99.0), 590.0);
        for line in [0.0, 2.5, 5.25, 8.0, 10.0] {
            assert!((a.line_at(a.y_of(line)) - line).abs() < 1e-9, "{line}");
        }
    }

    #[test]
    fn blocks_on_one_line_are_one_stretch() {
        // Text, an image and text again on line 1.
        let a = Anchors::new(
            [
                (1..2, (10.0, 20.0)),
                (1..2, (30.0, 230.0)),
                (1..2, (240.0, 250.0)),
                (3..4, (260.0, 270.0)),
            ],
            4,
            300.0,
        );
        assert_eq!(a.y_of(1.0), 10.0);
        assert_eq!(a.y_of(1.5), 130.0);
        assert_eq!(a.y_of(2.0), 250.0);
        assert_eq!(a.y_of(3.0), 260.0);
        assert_eq!(Anchors::new([], 1, 56.0).y_of(0.5), 28.0);
    }

    #[test]
    fn the_preview_starts_ends_and_moves_with_the_editor() {
        let a = Anchors::new(
            [(0..50, (28.0, 4000.0)), (51..100, (4010.0, 5000.0))],
            100,
            5000.0,
        );
        let (max, height) = (1500.0, 500.0);
        let at = |y: f64| {
            let ed = EditorView {
                line: y / 20.0,
                y,
                max,
                height,
            };
            synced(&a, ed, 4500.0)
        };
        assert_eq!(at(0.0), 0.0);
        assert_eq!(at(max), 4500.0);
        // Line by line until the last screenful.
        assert_eq!(at(500.0), a.y_of(25.0));
        let mut last = 0.0;
        for y in 0..=1500 {
            let now = at(y as f64);
            assert!(now >= last, "{y}: {now} < {last}");
            last = now;
        }
        // A short text that needs a little scrolling, and one that needs none.
        let ed = |y, max| EditorView {
            line: y / 20.0,
            y,
            max,
            height,
        };
        assert_eq!(synced(&a, ed(0.0, 40.0), 4500.0), 0.0);
        assert_eq!(synced(&a, ed(40.0, 40.0), 4500.0), 4500.0);
        assert_eq!(synced(&a, ed(0.0, 0.0), 4500.0), 0.0);
    }

    #[test]
    fn a_reader_s_own_place_lasts_until_the_editor_scrolls() {
        let mut f = Follow::default();
        assert_eq!(f.place(100.0, 300.0, 900.0), 300.0);
        f.scrolled(300.0, 900.0);
        // Text changed above, say: still with the editor.
        assert_eq!(f.place(100.0, 320.0, 900.0), 320.0);
        f.scrolled(320.0, 900.0);
        // The reader scrolls on and ticks a box: the view is built anew.
        f.scrolled(700.0, 900.0);
        f.rebuilt();
        f.scrolled(0.0, 900.0);
        assert_eq!(f.place(100.0, 320.0, 900.0), 700.0);
        f.scrolled(700.0, 900.0);
        // And back to where the editor had it: that is their place now.
        f.scrolled(320.0, 900.0);
        f.rebuilt();
        assert_eq!(f.place(100.0, 330.0, 900.0), 320.0);
        // The editor scrolls: back to following.
        assert_eq!(f.place(120.0, 360.0, 900.0), 360.0);
    }

    #[test]
    fn a_link_followed_is_the_reader_s_own_place() {
        let mut f = Follow::default();
        f.place(100.0, 300.0, 900.0);
        assert_eq!(f.go(5000.0, 900.0), 900.0);
        f.scrolled(900.0, 900.0);
        assert_eq!(f.go(700.0, 900.0), 700.0);
        f.scrolled(700.0, 900.0);
        f.rebuilt();
        assert_eq!(f.place(100.0, 300.0, 900.0), 700.0);
        assert_eq!(f.place(110.0, 310.0, 900.0), 310.0);
    }

    #[test]
    fn a_shorter_text_is_not_the_reader_scrolling() {
        let mut f = Follow::default();
        assert_eq!(f.place(100.0, 900.0, 900.0), 900.0);
        f.scrolled(900.0, 900.0);
        f.scrolled(600.0, 600.0);
        assert_eq!(f.place(100.0, 500.0, 600.0), 500.0);
    }
}
