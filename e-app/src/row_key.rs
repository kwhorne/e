//! Keys for `dyn_stack` rows.
//!
//! floem builds a row once and keeps it for as long as its key stays in the
//! list. Keyed by index alone, a list that changed kept the old rows: new
//! search hits, code actions or debugger variables showed the old text and
//! clicked through to the old target.

use std::fmt::{self, Write};
use std::hash::{DefaultHasher, Hasher};

/// The key of row `i` showing `item`: its place and what it shows, so a
/// row is rebuilt when either changes, and kept when neither does.
pub fn row_key<T: fmt::Debug>(i: usize, item: &T) -> (usize, u64) {
    struct H(DefaultHasher);
    impl Write for H {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            self.0.write(s.as_bytes());
            Ok(())
        }
    }
    let mut h = H(DefaultHasher::new());
    let _ = write!(h, "{item:?}");
    (i, h.0.finish())
}

#[cfg(test)]
mod tests {
    use super::row_key;

    #[test]
    fn a_row_is_kept_only_while_place_and_content_are() {
        assert_eq!(row_key(0, &"a"), row_key(0, &"a"));
        assert_ne!(row_key(0, &"a"), row_key(0, &"b"));
        assert_ne!(row_key(0, &"a"), row_key(1, &"a"));
    }
}
