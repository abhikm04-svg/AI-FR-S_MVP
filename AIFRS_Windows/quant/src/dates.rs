//! Calendar dates as days since 1970-01-01, with the few operations the backtest needs.

/// Days since the Unix epoch.
pub type Day = i32;

/// (year, month, day) of a day number (proleptic Gregorian).
pub fn civil(day: Day) -> (i32, u32, u32) {
    let z = i64::from(day) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let y = (yoe + era * 400) as i32 + i32::from(m <= 2);
    (y, m, d)
}

pub fn from_civil(year: i32, month: u32, day: u32) -> Day {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468) as Day
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (y, m) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    (from_civil(y, m, 1) - from_civil(year, month, 1)) as u32
}

/// Calendar-month arithmetic; a day the target month lacks becomes its last day.
pub fn add_months(day: Day, months: i32) -> Day {
    let (y, m, d) = civil(day);
    let total = y * 12 + m as i32 - 1 + months;
    let (year, month) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
    from_civil(year, month, d.min(days_in_month(year, month)))
}

pub fn add_years(day: Day, years: i32) -> Day {
    add_months(day, years * 12)
}

/// `YYYY-MM-DD`
pub fn iso(day: Day) -> String {
    let (y, m, d) = civil(day);
    format!("{y:04}-{m:02}-{d:02}")
}

/// A number that changes with each calendar month.
pub fn month_key(day: Day) -> i32 {
    let (y, m, _) = civil(day);
    y * 12 + m as i32
}

pub fn year(day: Day) -> i32 {
    civil(day).0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates_round_trip() {
        for day in (-800_000..800_000).step_by(37) {
            let (y, m, d) = civil(day);
            assert_eq!(from_civil(y, m, d), day);
        }
        assert_eq!(iso(0), "1970-01-01");
        assert_eq!(iso(from_civil(2024, 2, 29)), "2024-02-29");
    }

    #[test]
    fn month_arithmetic_clamps_to_the_end_of_the_month() {
        let leap = from_civil(2024, 2, 29);
        assert_eq!(iso(add_years(leap, -1)), "2023-02-28");
        assert_eq!(iso(add_years(leap, 4)), "2028-02-29");
        assert_eq!(iso(add_months(from_civil(2025, 10, 31), 4)), "2026-02-28");
        assert_eq!(iso(add_months(from_civil(2025, 12, 31), 12)), "2026-12-31");
    }

    #[test]
    fn month_and_year_keys() {
        assert_eq!(month_key(from_civil(2025, 12, 31)) + 1, month_key(from_civil(2026, 1, 1)));
        assert_eq!(year(from_civil(2025, 12, 31)), 2025);
    }
}
