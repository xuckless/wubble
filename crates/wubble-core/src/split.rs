//! Split view: two or three rows of a space side by side, and where the seams between them rest.
//! The reducer runs the design's actions (`splitWith`, `openBeside`, `splitNext`, `unsplit`); this is
//! the group itself. Geometry (springs, pixel minimums) is the shell's.
//!
// Ported from the design, xuckless/the-wallpaper-project `src/wubble/browser/model.ts` (`SplitGroup`,
// `even`, `act.splitWith`, `act.unsplit`) and `split.ts` (`SPLIT.maxPanes`), the owner's own.

use serde::{Deserialize, Serialize};

use crate::state::ItemId;

pub const MAX_PANES: usize = 3;

/// Rows left to right, and the seams between them as fractions of the width (`rows.len() - 1`
/// of them, increasing, inside 0..1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Split {
    pub rows: Vec<ItemId>,
    pub stops: Vec<f64>,
}

/// Even shares for `n` panes.
pub fn even(n: usize) -> Vec<f64> {
    (1..n).map(|j| j as f64 / n as f64).collect()
}

impl Split {
    /// `row` added right of `beside`; `None` when full or already in.
    pub fn with(&self, beside: ItemId, row: ItemId) -> Option<Split> {
        let at = self.rows.iter().position(|r| *r == beside)? + 1;
        self.at(at, row)
    }

    /// `row` added as pane `index` (0: the left end; past the end: the right end), the panes
    /// even again; `None` when full or already in.
    pub fn at(&self, index: usize, row: ItemId) -> Option<Split> {
        if self.rows.len() >= MAX_PANES || self.rows.contains(&row) {
            return None;
        }
        let mut rows = self.rows.clone();
        rows.insert(index.min(rows.len()), row);
        let stops = even(rows.len());
        Some(Split { rows, stops })
    }

    /// The group without `row` (its seam goes with it), and the row that grew into its place;
    /// a split of one is no split.
    pub fn without(&self, row: ItemId) -> (Option<Split>, Option<ItemId>) {
        let Some(i) = self.rows.iter().position(|r| *r == row) else {
            return (Some(self.clone()), None);
        };
        let mut rows = self.rows.clone();
        rows.remove(i);
        let mut stops = self.stops.clone();
        stops.remove(i.min(stops.len() - 1));
        let heir = rows.get(i.min(rows.len() - 1)).copied();
        ((rows.len() >= 2).then_some(Split { rows, stops }), heir)
    }

    /// The group without any of `rows`.
    pub fn without_rows(self, rows: &[ItemId]) -> Option<Split> {
        rows.iter()
            .try_fold(self, |split, row| split.without(*row).0)
    }

    /// Whether `stops` fit this group: one per seam, increasing, inside 0..1.
    pub fn fits(&self, stops: &[f64]) -> bool {
        stops.len() + 1 == self.rows.len()
            && stops.iter().all(|s| *s > 0.0 && *s < 1.0)
            && stops.windows(2).all(|w| w[0] < w[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: &[u64]) -> Vec<ItemId> {
        n.iter().map(|&i| ItemId(i)).collect()
    }

    fn split(rows: &[u64], stops: &[f64]) -> Split {
        Split {
            rows: ids(rows),
            stops: stops.to_vec(),
        }
    }

    #[test]
    fn even_shares() {
        assert_eq!(even(2), [0.5]);
        assert_eq!(even(3), [1.0 / 3.0, 2.0 / 3.0]);
    }

    #[test]
    fn with_adds_right_of_the_focused_row() {
        let two = split(&[1, 2], &even(2));
        let cases = [
            ("beside the left", 1, 3, Some(split(&[1, 3, 2], &even(3)))),
            ("beside the right", 2, 3, Some(split(&[1, 2, 3], &even(3)))),
            ("already in", 1, 2, None),
            ("beside a row not in it", 9, 3, None),
        ];
        for (name, beside, row, want) in cases {
            assert_eq!(two.with(ItemId(beside), ItemId(row)), want, "{name}");
        }
        let full = split(&[1, 2, 3], &even(3));
        assert_eq!(full.with(ItemId(1), ItemId(4)), None, "three is full");
    }

    #[test]
    fn at_adds_at_either_end() {
        let one = split(&[1], &[]);
        let two = split(&[1, 2], &even(2));
        let cases = [
            ("one, left", &one, 0, 3, Some(split(&[3, 1], &even(2)))),
            ("one, right", &one, 1, 3, Some(split(&[1, 3], &even(2)))),
            ("two, left", &two, 0, 3, Some(split(&[3, 1, 2], &even(3)))),
            (
                "two, past the end",
                &two,
                9,
                3,
                Some(split(&[1, 2, 3], &even(3))),
            ),
            ("already in", &two, 0, 2, None),
        ];
        for (name, group, index, row, want) in cases {
            assert_eq!(group.at(index, ItemId(row)), want, "{name}");
        }
        let full = split(&[1, 2, 3], &even(3));
        assert_eq!(full.at(0, ItemId(4)), None, "three is full");
    }

    #[test]
    fn without_drops_a_seam_and_names_the_heir() {
        let three = split(&[1, 2, 3], &[0.2, 0.7]);
        let cases = [
            ("left", 1, Some(split(&[2, 3], &[0.7])), Some(2)),
            ("middle", 2, Some(split(&[1, 3], &[0.2])), Some(3)),
            ("right", 3, Some(split(&[1, 2], &[0.2])), Some(2)),
            ("not in it", 9, Some(three.clone()), None),
        ];
        for (name, row, want, heir) in cases {
            assert_eq!(
                three.without(ItemId(row)),
                (want, heir.map(ItemId)),
                "{name}"
            );
        }
        let two = split(&[1, 2], &even(2));
        assert_eq!(
            two.without(ItemId(2)),
            (None, Some(ItemId(1))),
            "one left is no split"
        );
    }

    #[test]
    fn stops_fit() {
        let three = split(&[1, 2, 3], &even(3));
        let cases: [(&str, &[f64], bool); 7] = [
            ("even", &[0.3, 0.6], true),
            ("too few", &[0.3], false),
            ("too many", &[0.2, 0.4, 0.6], false),
            ("not increasing", &[0.6, 0.3], false),
            ("equal", &[0.5, 0.5], false),
            ("at zero", &[0.0, 0.5], false),
            ("not a number", &[f64::NAN, 0.5], false),
        ];
        for (name, stops, want) in cases {
            assert_eq!(three.fits(stops), want, "{name}");
        }
    }
}
