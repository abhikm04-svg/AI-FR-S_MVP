//! Daily price series and the few pandas operations the analysis needs from them.

use chrono::{Datelike, Months, NaiveDate};

/// Values by date. Dates are unique and ascending.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Series {
    pub dates: Vec<NaiveDate>,
    pub values: Vec<f64>,
}

impl Series {
    /// Builds a series from points in any order; a later point wins over an earlier
    /// one for the same date.
    pub fn from_points(mut points: Vec<(NaiveDate, f64)>) -> Self {
        points.sort_by_key(|p| p.0); // stable, so the last of equal dates stays last
        let mut series = Self::default();
        for (date, value) in points {
            if series.dates.last() == Some(&date) {
                *series.values.last_mut().expect("same length") = value;
            } else {
                series.dates.push(date);
                series.values.push(value);
            }
        }
        series
    }

    pub fn len(&self) -> usize {
        self.dates.len()
    }

    pub fn is_empty(&self) -> bool {
        self.dates.is_empty()
    }

    pub fn first_date(&self) -> Option<NaiveDate> {
        self.dates.first().copied()
    }

    pub fn last_date(&self) -> Option<NaiveDate> {
        self.dates.last().copied()
    }

    /// The part with dates in `from..=to`.
    pub fn between(&self, from: Option<NaiveDate>, to: Option<NaiveDate>) -> Self {
        let start = from.map_or(0, |d| self.dates.partition_point(|x| *x < d));
        let end = to.map_or(self.len(), |d| self.dates.partition_point(|x| *x <= d));
        let end = end.max(start);
        Self {
            dates: self.dates[start..end].to_vec(),
            values: self.values[start..end].to_vec(),
        }
    }

    /// The last value on or before `date`.
    pub fn asof(&self, date: NaiveDate) -> Option<f64> {
        let after = self.dates.partition_point(|x| *x <= date);
        after.checked_sub(1).map(|i| self.values[i])
    }

    /// Period-on-period changes; one shorter than the series.
    pub fn returns(&self) -> Vec<f64> {
        self.values.windows(2).map(|w| w[1] / w[0] - 1.0).collect()
    }

    /// The last point of each calendar month.
    pub fn month_ends(&self) -> Self {
        let mut out = Self::default();
        for i in 0..self.len() {
            let month = (self.dates[i].year(), self.dates[i].month());
            let last = self
                .dates
                .get(i + 1)
                .is_none_or(|next| (next.year(), next.month()) != month);
            if last {
                out.dates.push(self.dates[i]);
                out.values.push(self.values[i]);
            }
        }
        out
    }

    /// The last value of each week ending on Sunday, dated that Sunday.
    pub fn weekly(&self) -> Self {
        let mut points = Vec::new();
        for (date, value) in self.dates.iter().zip(&self.values) {
            let to_sunday = 6 - u64::from(date.weekday().num_days_from_monday());
            points.push((*date + chrono::Days::new(to_sunday), *value));
        }
        Self::from_points(points)
    }
}

/// Whole days from `from` to `to`.
pub fn days_between(from: NaiveDate, to: NaiveDate) -> i64 {
    (to - from).num_days()
}

pub fn iso(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

/// `date` moved by whole months, keeping the day where the month has it and the
/// month's last day where it does not.
pub fn add_months(date: NaiveDate, months: i32) -> NaiveDate {
    let step = Months::new(months.unsigned_abs());
    if months < 0 {
        date.checked_sub_months(step)
    } else {
        date.checked_add_months(step)
    }
    .expect("dates of market data are far from the calendar's limits")
}

/// Series side by side on the union of their dates; `None` where one has no value.
pub fn outer_join(series: &[&Series]) -> (Vec<NaiveDate>, Vec<Vec<Option<f64>>>) {
    let mut dates: Vec<NaiveDate> = series
        .iter()
        .flat_map(|s| s.dates.iter().copied())
        .collect();
    dates.sort_unstable();
    dates.dedup();
    let columns = series
        .iter()
        .map(|s| {
            let mut next = 0;
            dates
                .iter()
                .map(|d| {
                    if s.dates.get(next) == Some(d) {
                        next += 1;
                        Some(s.values[next - 1])
                    } else {
                        None
                    }
                })
                .collect()
        })
        .collect();
    (dates, columns)
}

/// Columns of values on one shared index, without gaps.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub dates: Vec<NaiveDate>,
    pub columns: Vec<Vec<f64>>,
}

impl Frame {
    pub fn len(&self) -> usize {
        self.dates.len()
    }

    pub fn is_empty(&self) -> bool {
        self.dates.is_empty()
    }

    /// Keeps the rows where every column has a value.
    pub fn complete_rows(dates: &[NaiveDate], columns: &[Vec<Option<f64>>]) -> Self {
        let mut frame = Self {
            dates: Vec::new(),
            columns: vec![Vec::new(); columns.len()],
        };
        for (row, date) in dates.iter().enumerate() {
            if columns.iter().all(|c| c[row].is_some()) {
                frame.dates.push(*date);
                for (out, column) in frame.columns.iter_mut().zip(columns) {
                    out.push(column[row].expect("checked above"));
                }
            }
        }
        frame
    }

    pub fn column(&self, i: usize) -> Series {
        Series {
            dates: self.dates.clone(),
            values: self.columns[i].clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn points_are_sorted_and_the_last_of_a_date_wins() {
        let s = Series::from_points(vec![
            (d(2024, 1, 2), 2.0),
            (d(2024, 1, 1), 1.0),
            (d(2024, 1, 2), 3.0),
        ]);
        assert_eq!(s.dates, [d(2024, 1, 1), d(2024, 1, 2)]);
        assert_eq!(s.values, [1.0, 3.0]);
        assert_eq!(s.asof(d(2023, 12, 31)), None);
        assert_eq!(s.asof(d(2024, 3, 1)), Some(3.0));
        assert!(
            s.between(Some(d(2025, 1, 1)), Some(d(2024, 1, 1)))
                .is_empty()
        );
    }

    #[test]
    fn weeks_end_on_sunday() {
        let s = Series::from_points(vec![
            (d(2024, 1, 5), 1.0),
            (d(2024, 1, 7), 2.0),
            (d(2024, 1, 8), 3.0),
        ]);
        let w = s.weekly();
        assert_eq!(w.dates, [d(2024, 1, 7), d(2024, 1, 14)]);
        assert_eq!(w.values, [2.0, 3.0]);
    }

    #[test]
    fn months_are_clipped_to_their_last_day() {
        assert_eq!(add_months(d(2024, 2, 29), 12), d(2025, 2, 28));
        assert_eq!(add_months(d(2024, 2, 29), -12), d(2023, 2, 28));
    }
}
