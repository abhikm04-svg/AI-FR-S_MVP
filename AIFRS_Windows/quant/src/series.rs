//! A dated price series, and the alignment rules used to compare several of them.

use crate::dates::Day;

/// Values on strictly increasing days (once `cleaned`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Series {
    pub days: Vec<Day>,
    pub values: Vec<f64>,
}

impl Series {
    pub fn new(days: Vec<Day>, values: Vec<f64>) -> Self {
        assert_eq!(days.len(), values.len(), "one value per day");
        Self { days, values }
    }

    pub fn len(&self) -> usize {
        self.days.len()
    }

    pub fn is_empty(&self) -> bool {
        self.days.is_empty()
    }

    /// Drops missing and non-positive prices, sorts by day, keeps the last of any duplicates.
    pub fn cleaned(&self) -> Self {
        let mut rows: Vec<(Day, f64)> =
            self.days.iter().copied().zip(self.values.iter().copied()).filter(|(_, v)| *v > 0.0).collect();
        if !rows.is_sorted_by_key(|r| r.0) {
            rows.sort_by_key(|r| r.0);
        }
        let mut out = Self { days: Vec::with_capacity(rows.len()), values: Vec::with_capacity(rows.len()) };
        for (day, value) in rows {
            if out.days.last() == Some(&day) {
                out.values.pop();
                out.days.pop();
            }
            out.days.push(day);
            out.values.push(value);
        }
        out
    }

    /// The rows from `from` to `to`, both included.
    pub fn between(&self, from: Day, to: Day) -> Self {
        let a = self.days.partition_point(|d| *d < from);
        let b = self.days.partition_point(|d| *d <= to).max(a);
        Self { days: self.days[a..b].to_vec(), values: self.values[a..b].to_vec() }
    }

    pub fn up_to(&self, to: Day) -> Self {
        self.between(Day::MIN, to)
    }

    /// The last value on or before `day`.
    pub fn as_of(&self, day: Day) -> Option<f64> {
        self.days.partition_point(|d| *d <= day).checked_sub(1).map(|i| self.values[i])
    }

    /// Change from each row to the next (one shorter than the series).
    pub fn returns(&self) -> Vec<f64> {
        returns(&self.values)
    }
}

pub fn returns(values: &[f64]) -> Vec<f64> {
    values.windows(2).map(|w| w[1] / w[0] - 1.0).collect()
}

/// Several series on one set of days, without gaps. `columns[i][row]`.
#[derive(Debug, Clone, Default)]
pub struct Aligned {
    pub days: Vec<Day>,
    pub columns: Vec<Vec<f64>>,
}

/// Longest run of missing rows a price is carried over (stock and fund calendars differ).
pub const MAX_GAP: usize = 5;

/// Aligns series on the union of their days, carrying prices over short gaps and dropping
/// the days on which any series still has none.
pub fn align(series: &[&Series]) -> Aligned {
    let cleaned: Vec<Series> = series.iter().map(|s| s.cleaned()).collect();
    let mut union: Vec<Day> = cleaned.iter().flat_map(|s| s.days.iter().copied()).collect();
    union.sort_unstable();
    union.dedup();

    let mut next = vec![0usize; cleaned.len()];
    let mut gap = vec![0usize; cleaned.len()];
    let mut out = Aligned { days: Vec::new(), columns: vec![Vec::new(); cleaned.len()] };
    for day in union {
        for (i, s) in cleaned.iter().enumerate() {
            if s.days.get(next[i]) == Some(&day) {
                next[i] += 1;
                gap[i] = 0;
            } else {
                gap[i] += 1;
            }
        }
        if (0..cleaned.len()).all(|i| next[i] > 0 && gap[i] <= MAX_GAP) {
            out.days.push(day);
            for (i, s) in cleaned.iter().enumerate() {
                out.columns[i].push(s.values[next[i] - 1]);
            }
        }
    }
    out
}

/// The series read on each day of `window`: its own price that day, or the previous one
/// carried forward to at most `MAX_GAP` later days.
pub fn reindex(series: &Series, window: &[Day]) -> Vec<Option<f64>> {
    let s = series.cleaned();
    let mut source = usize::MAX;
    let mut filled = 0;
    window
        .iter()
        .map(|day| {
            let i = s.days.partition_point(|d| d <= day).checked_sub(1)?;
            if i != source {
                source = i;
                filled = 0;
            }
            if s.days[i] != *day {
                filled += 1;
            }
            (filled <= MAX_GAP).then(|| s.values[i])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleaning_sorts_and_drops_bad_rows() {
        let s = Series::new(vec![3, 1, 2, 2, 4], vec![3.0, 1.0, 9.0, 2.0, f64::NAN]).cleaned();
        assert_eq!(s, Series::new(vec![1, 2, 3], vec![1.0, 2.0, 3.0]));
        assert!(Series::new(vec![1], vec![0.0]).cleaned().is_empty());
    }

    #[test]
    fn slicing_and_lookup_include_both_ends() {
        let s = Series::new(vec![1, 3, 5], vec![1.0, 3.0, 5.0]);
        assert_eq!(s.between(3, 5).days, [3, 5]);
        assert_eq!(s.up_to(4).len(), 2);
        assert!(s.between(6, 2).is_empty());
        assert_eq!(s.as_of(4), Some(3.0));
        assert_eq!(s.as_of(0), None);
    }

    #[test]
    fn alignment_carries_prices_over_short_gaps_only() {
        let long = Series::new((0..12).collect(), vec![1.0; 12]);
        let gappy = Series::new(vec![1, 9], vec![2.0, 3.0]);
        let frame = align(&[&long, &gappy]);
        assert_eq!(frame.days, [1, 2, 3, 4, 5, 6, 9, 10, 11]);
        assert_eq!(frame.columns[1], [2.0, 2.0, 2.0, 2.0, 2.0, 2.0, 3.0, 3.0, 3.0]);
    }

    #[test]
    fn reindexing_stops_after_the_longest_allowed_gap() {
        let s = Series::new(vec![1, 9], vec![2.0, 3.0]);
        let read = reindex(&s, &(0..11).collect::<Vec<_>>());
        assert_eq!(read[0], None);
        assert_eq!(read[6], Some(2.0));
        assert_eq!(read[7], None);
        assert_eq!(read[10], Some(3.0));
    }
}
