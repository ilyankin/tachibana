//! Geometry of a candidate relative to the tapped token. Callers supply a known token.
use crate::Utf8Span;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EdgeRelation {
    Inside,
    Aligned,
    Outside,
}

/// Each edge can align independently. A longer span can cover a token without matching it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SpanAlignment {
    start: EdgeRelation,
    end: EdgeRelation,
    overlaps: bool,
}

impl SpanAlignment {
    pub(crate) fn new(span: Range<usize>, token: Utf8Span) -> Self {
        use EdgeRelation::*;
        use std::cmp::Ordering::*;
        let token = token.range();
        Self {
            start: match span.start.cmp(&token.start) {
                Less => Outside,
                Equal => Aligned,
                Greater => Inside,
            },
            end: match span.end.cmp(&token.end) {
                Less => Inside,
                Equal => Aligned,
                Greater => Outside,
            },
            overlaps: span.start < token.end && token.start < span.end,
        }
    }

    pub(crate) fn covers_token(self) -> bool {
        self.start != EdgeRelation::Inside && self.end != EdgeRelation::Inside
    }

    pub(crate) fn is_exact(self) -> bool {
        self.start == EdgeRelation::Aligned && self.end == EdgeRelation::Aligned
    }

    pub(crate) fn crosses_end(self) -> bool {
        self.overlaps && self.start == EdgeRelation::Inside && self.end == EdgeRelation::Outside
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_edge_is_relative_to_the_tapped_token() {
        let text = "堀代表側";
        let token = |start, end| Utf8Span::new(text, start..end).unwrap();
        let first = SpanAlignment::new(3..9, token(0, 6));
        let last = SpanAlignment::new(3..9, token(6, 12));
        assert!(first.crosses_end());
        assert!(!last.crosses_end());
        assert!(!first.covers_token() && !last.covers_token());
        assert!(SpanAlignment::new(0..12, token(3, 9)).covers_token());
        assert!(!SpanAlignment::new(0..12, token(3, 9)).is_exact());
        assert!(SpanAlignment::new(3..9, token(3, 9)).is_exact());
        assert!(!SpanAlignment::new(0..3, token(3, 9)).crosses_end());
        assert!(!SpanAlignment::new(9..12, token(3, 9)).crosses_end());
    }
}
