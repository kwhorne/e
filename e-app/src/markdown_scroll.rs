//! How the Markdown preview and the editor follow one another: line by line, so
//! the text at the top of one is at the top of the other, however much taller an
//! image or a table is drawn than written. The one being scrolled leads. The rules are plain numbers, tested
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

/// How far to scroll the editor for a preview scrolled to `y` of `max`: where
/// `synced` gives `y`. `y_of` is where the editor has a line, and `rows` the
/// tops of its rows from some way down, as `(y, line)`.
pub fn matching(
    anchors: &Anchors,
    y: f64,
    max: f64,
    ed: EditorView,
    y_of: impl Fn(f64) -> f64,
    rows: impl Fn(f64) -> Vec<(f64, f64)>,
) -> f64 {
    if max <= 0.0 {
        return ed.y; // all of it is in sight
    }
    if ed.max <= 0.0 || y <= 0.0 {
        return 0.0;
    }
    if y >= max {
        return ed.max;
    }
    let last_screen = ed.max - ed.height.min(ed.max).max(1.0);
    let at = y_of(anchors.line_at(y));
    if at <= last_screen {
        return at.max(0.0);
    }
    // Over the last screenful there is the gain on the text to undo, and
    // `synced` only ever rises.
    let rows = rows(last_screen.max(0.0));
    let (mut low, mut high) = (last_screen.max(0.0), ed.max);
    for _ in 0..30 {
        let mid = (low + high) / 2.0;
        let there = EditorView {
            line: between(&rows, mid, |p| *p),
            y: mid,
            ..ed
        };
        if synced(anchors, there, max) < y {
            low = mid;
        } else {
            high = mid;
        }
    }
    high
}

/// How often the editor is sent on for one scroll of the preview. Lines it has
/// not shown yet count as one row each, so it can have to go twice.
const TRIES: usize = 8;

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
    /// All it was told and hasn't done yet: it can be told twice before it has
    /// moved once.
    told: Vec<f64>,
    /// Where the reader scrolled it, until the editor scrolls by itself.
    own: Option<f64>,
    /// Whether the editor is to follow, and how often it can yet be sent on.
    tries: usize,
    /// Where the editor was sent and hasn't been seen yet.
    sent: Vec<f64>,
}

impl Follow {
    /// A new view starts at the top. The text has changed: the editor stays
    /// where it is, someone may be writing there.
    pub fn rebuilt(&mut self) {
        self.y = 0.0;
        self.told.clear();
        self.stay();
    }

    /// The editor is not to follow, until the reader scrolls again.
    pub fn stay(&mut self) {
        self.tries = 0;
        self.sent.clear();
    }

    /// Where the preview goes, with the editor scrolled to `editor`; `synced`
    /// is the place that matches it.
    pub fn place(&mut self, editor: f64, synced: f64, max: f64) -> f64 {
        if self.editor.replace(editor) != Some(editor) {
            // Where it was sent, or somewhere of its own?
            match self.sent.iter().position(|s| (s - editor).abs() <= 1.0) {
                Some(i) => drop(self.sent.drain(..=i)),
                None => {
                    self.own = None;
                    self.stay();
                }
            }
        }
        self.ask(self.own.unwrap_or(synced), max)
    }

    fn ask(&mut self, y: f64, max: f64) -> f64 {
        self.asked = y.clamp(0.0, max.max(0.0));
        let there = self.told.last().unwrap_or(&self.y);
        if (self.asked - there).abs() > 1.0 {
            self.told.push(self.asked);
        }
        self.asked
    }

    /// The reader followed a link to `y`: theirs, as if they had scrolled there.
    pub fn go(&mut self, y: f64, max: f64) -> f64 {
        self.own = Some(self.ask(y, max));
        self.tries = TRIES;
        self.asked
    }

    /// Where to send the editor, which is at `editor`, if it is to follow the
    /// preview and isn't at `matching`, the place for that, already.
    pub fn send(&mut self, editor: f64, matching: f64) -> Option<f64> {
        let there = self.sent.last().unwrap_or(&editor);
        if self.tries == 0 || (there - matching).abs() <= 1.0 {
            return None;
        }
        self.tries -= 1;
        self.sent.push(matching);
        Some(matching)
    }

    pub fn leads(&self) -> bool {
        self.tries > 0
    }

    /// The preview moved to `y`: as told, by the reader, or because what it
    /// shows got shorter. Whether it was the reader.
    pub fn scrolled(&mut self, y: f64, max: f64) -> bool {
        if y == self.y {
            return false;
        }
        self.y = y;
        let near = |told: &f64| (y - told).abs() <= 1.0;
        // One at a time: told 0, 500 and 0 again, it goes to all three.
        let done = self.told.iter().position(near);
        let as_told = done.is_some() || near(&self.asked);
        if let Some(i) = done {
            self.told.drain(..=i);
        }
        let shorter = y < self.asked && max - y <= 1.0;
        let reader = !(as_told || shorter);
        if self.own.is_some() || reader {
            self.own = Some(y);
        }
        if reader {
            self.told.clear();
            self.tries = TRIES;
        }
        reader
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
    fn the_editor_goes_where_the_preview_would_have_followed_it() {
        // Lines of 20, the odd ones wrapped to three rows.
        let rows_of = |line: usize| if line % 2 == 1 { 3 } else { 1 };
        let row_tops: Vec<(f64, f64)> = (0..100)
            .flat_map(|l| (0..rows_of(l)).map(move |r| l as f64 + r as f64 / rows_of(l) as f64))
            .chain([100.0])
            .enumerate()
            .map(|(row, line)| (row as f64 * 20.0, line))
            .collect();
        let y_of = |line: f64| between(&row_tops, line, |p| (p.1, p.0));
        let rows = |from: f64| {
            let first = row_tops.partition_point(|r| r.0 <= from) - 1;
            row_tops[first..].to_vec()
        };
        // An image on line 30 and hidden lines at 60.
        let a = Anchors::new(
            [
                (0..30, (28.0, 900.0)),
                (30..31, (910.0, 1900.0)),
                (31..60, (1910.0, 2500.0)),
                (70..100, (2510.0, 3400.0)),
            ],
            100,
            3428.0,
        );
        for (height, max) in [(500.0, 2928.0), (3900.0, 400.0)] {
            let ed = |y: f64| EditorView {
                line: between(&row_tops, y, |p| *p),
                y,
                max: 4000.0 - height,
                height,
            };
            for y in 0..=max as usize {
                let y = y as f64;
                let to = matching(&a, y, max, ed(7.0), y_of, rows);
                assert!((0.0..=4000.0 - height).contains(&to), "{y}: {to}");
                let back = synced(&a, ed(to), max);
                assert!((back - y).abs() < 0.01, "{y} -> {to} -> {back}");
            }
            // A preview all in sight leaves the editor alone.
            assert_eq!(matching(&a, 0.0, 0.0, ed(7.0), y_of, rows), 7.0);
        }
    }

    #[test]
    fn the_editor_follows_the_reader_and_does_not_lead_back() {
        let mut f = Follow::default();
        f.place(0.0, 0.0, 900.0);
        assert_eq!(f.send(0.0, 0.0), None);
        // Two turns of the wheel before the editor is seen to move.
        assert!(f.scrolled(300.0, 900.0));
        assert_eq!(f.send(0.0, 100.0), Some(100.0));
        assert_eq!(f.send(0.0, 100.0), None, "sent there already");
        assert!(f.scrolled(400.0, 900.0));
        assert_eq!(f.send(0.0, 150.0), Some(150.0));
        for editor in [100.0, 150.0] {
            assert_eq!(f.place(editor, 77.0, 900.0), 400.0, "{editor}");
        }
        // It wasn't quite there: a line above turned out to be two rows.
        assert_eq!(f.send(150.0, 170.0), Some(170.0));
        assert_eq!(f.place(170.0, 77.0, 900.0), 400.0);
        assert_eq!(f.send(170.0, 170.0), None);
        // The editor scrolls by itself: the preview follows, and doesn't lead.
        assert_eq!(f.place(200.0, 500.0, 900.0), 500.0);
        assert!(!f.scrolled(500.0, 900.0));
        assert_eq!(f.send(200.0, 0.0), None);
        // Nor does it once the text has changed, or for ever.
        assert!(f.scrolled(600.0, 900.0));
        f.rebuilt();
        assert_eq!(f.send(200.0, 0.0), None);
        assert!(f.scrolled(650.0, 900.0));
        let sent = (0..100).filter(|n| f.send(200.0, (n % 2) as f64 * 90.0).is_some());
        assert_eq!(sent.count(), TRIES);
        // A link leads too.
        f.go(700.0, 900.0);
        assert!(f.leads());
    }

    #[test]
    fn told_twice_before_it_has_moved_is_not_the_reader_scrolling() {
        let mut f = Follow::default();
        assert_eq!(f.place(100.0, 300.0, 900.0), 300.0);
        assert_eq!(f.place(200.0, 600.0, 900.0), 600.0);
        assert!(!f.scrolled(300.0, 900.0));
        assert!(!f.scrolled(600.0, 900.0));
        assert_eq!(f.place(210.0, 620.0, 900.0), 620.0);
        assert!(!f.scrolled(620.0, 900.0));
        // There, back and there again.
        for y in [0.0, 500.0, 0.0] {
            f.place(y, y, 900.0);
        }
        for y in [0.0, 500.0, 0.0] {
            assert!(!f.scrolled(y, 900.0), "{y}");
        }
        // Back to a place it was once told is the reader, though.
        assert!(f.scrolled(300.0, 900.0));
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
