//! Daily price series and the few pandas operations the analysis needs from them.

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp, ToSpan, Zoned, tz::TimeZone};

const EPOCH: Date = Date::constant(1970, 1, 1);

/// Values by date. Dates are unique and ascending.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Series {
    pub dates: Vec<Date>,
    pub values: Vec<f64>,
}

impl Series {
    /// Builds a series from points in any order; a later point wins over an earlier
    /// one for the same date.
    pub fn from_points(mut points: Vec<(Date, f64)>) -> Self {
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

    pub fn first_date(&self) -> Option<Date> {
        self.dates.first().copied()
    }

    pub fn last_date(&self) -> Option<Date> {
        self.dates.last().copied()
    }

    /// The part with dates in `from..=to`.
    pub fn between(&self, from: Option<Date>, to: Option<Date>) -> Self {
        let start = from.map_or(0, |d| self.dates.partition_point(|x| *x < d));
        let end = to.map_or(self.len(), |d| self.dates.partition_point(|x| *x <= d));
        let end = end.max(start);
        Self {
            dates: self.dates[start..end].to_vec(),
            values: self.values[start..end].to_vec(),
        }
    }

    /// The last value on or before `date`.
    pub fn asof(&self, date: Date) -> Option<f64> {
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

    /// The last value of each week ending on Sunday, dated that Sunday; the newest is dated by
    /// its own price, as its week may not be over.
    pub fn weekly(&self) -> Self {
        let mut points = Vec::new();
        for (date, value) in self.dates.iter().zip(&self.values) {
            let to_sunday = 6 - i64::from(date.weekday().to_monday_zero_offset());
            points.push((add_days(*date, to_sunday), *value));
        }
        let mut weeks = Self::from_points(points);
        if let (Some(shown), Some(priced)) = (weeks.dates.last_mut(), self.dates.last()) {
            *shown = *priced;
        }
        weeks
    }
}

/// Whole days from `from` to `to`.
pub fn days_between(from: Date, to: Date) -> i64 {
    from.duration_until(to).as_hours() / 24
}

/// `date` moved by whole days; it stops at the calendar's limits.
pub fn add_days(date: Date, days: i64) -> Date {
    date.saturating_add(SignedDuration::from_secs(days.saturating_mul(86_400)))
}

/// Days since 1970, and back.
pub fn day_number(date: Date) -> i64 {
    days_between(EPOCH, date)
}

pub fn from_day_number(day: i64) -> Date {
    add_days(EPOCH, day)
}

/// The date in UTC at a count of seconds since 1970, if the calendar has it.
pub fn date_at(seconds: i64) -> Option<Date> {
    let at = Timestamp::from_second(seconds).ok()?;
    Some(at.to_zoned(TimeZone::UTC).date())
}

pub fn today_utc() -> Date {
    Timestamp::now().to_zoned(TimeZone::UTC).date()
}

/// Today where this PC is.
pub fn today_local() -> Date {
    Zoned::now().date()
}

pub fn iso(date: Date) -> String {
    date.strftime("%Y-%m-%d").to_string()
}

/// `date` moved by whole months, keeping the day where the month has it and the
/// month's last day where it does not.
pub fn add_months(date: Date, months: i32) -> Date {
    date.saturating_add(i64::from(months).clamp(-200_000, 200_000).months())
}

/// Series side by side on the union of their dates; `None` where one has no value.
pub fn outer_join(series: &[&Series]) -> (Vec<Date>, Vec<Vec<Option<f64>>>) {
    let mut dates: Vec<Date> = series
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
    pub dates: Vec<Date>,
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
    pub fn complete_rows(dates: &[Date], columns: &[Vec<Option<f64>>]) -> Self {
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

    fn d(y: i16, m: i8, day: i8) -> Date {
        Date::new(y, m, day).unwrap()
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
        // The newest price is a Monday's, and is not said to be of the Sunday still to come.
        assert_eq!(w.dates, [d(2024, 1, 7), d(2024, 1, 8)]);
        assert_eq!(w.values, [2.0, 3.0]);
    }

    #[test]
    fn months_are_clipped_to_their_last_day() {
        assert_eq!(add_months(d(2024, 2, 29), 12), d(2025, 2, 28));
        assert_eq!(add_months(d(2024, 2, 29), -12), d(2023, 2, 28));
    }
}
