//! The statistics the analysis takes from numpy and pandas, computed the same way.

/// Rounds as Python's `round(x, digits)` does: from the exact binary value, ties to even.
pub fn round(x: f64, digits: usize) -> f64 {
    if x.is_finite() {
        format!("{x:.digits$}")
            .parse()
            .expect("a formatted number parses")
    } else {
        x
    }
}

/// Python's built-in `sum` of floats (compensated, since 3.12).
pub fn py_sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let (mut total, mut lost) = (0.0f64, 0.0f64);
    for v in values {
        let next = total + v;
        lost += if total.abs() >= v.abs() {
            (total - next) + v
        } else {
            (v - next) + total
        };
        total = next;
    }
    if lost != 0.0 && lost.is_finite() {
        total + lost
    } else {
        total
    }
}

/// NumPy's pairwise summation, so that sums agree with it to the last bit.
pub fn sum(values: &[f64]) -> f64 {
    let n = values.len();
    if n < 8 {
        return values.iter().fold(0.0, |total, v| total + v);
    }
    if n <= 128 {
        let mut part = [0.0; 8];
        part.copy_from_slice(&values[..8]);
        let whole = n - n % 8;
        for chunk in values[8..whole].as_chunks::<8>().0 {
            part.iter_mut().zip(chunk).for_each(|(p, v)| *p += v);
        }
        let total = ((part[0] + part[1]) + (part[2] + part[3]))
            + ((part[4] + part[5]) + (part[6] + part[7]));
        return values[whole..].iter().fold(total, |total, v| total + v);
    }
    let half = n / 2 - (n / 2) % 8;
    sum(&values[..half]) + sum(&values[half..])
}

pub fn mean(values: &[f64]) -> f64 {
    sum(values) / values.len() as f64
}

/// Sample variance (n - 1); NaN for fewer than two values.
pub fn variance(values: &[f64]) -> f64 {
    if values.len() < 2 {
        return f64::NAN;
    }
    let m = mean(values);
    let squares: Vec<f64> = values.iter().map(|v| (v - m) * (v - m)).collect();
    sum(&squares) / (values.len() - 1) as f64
}

pub fn std_dev(values: &[f64]) -> f64 {
    variance(values).sqrt()
}

pub fn covariance(a: &[f64], b: &[f64]) -> f64 {
    let (ma, mb) = (mean(a), mean(b));
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - ma) * (y - mb))
        .sum::<f64>()
        / (a.len() - 1) as f64
}

/// Pearson correlation; NaN when either side does not vary.
pub fn correlation(a: &[f64], b: &[f64]) -> f64 {
    let r = covariance(a, b) / (variance(a) * variance(b)).sqrt();
    r.clamp(-1.0, 1.0)
}

fn sorted(values: &[f64]) -> Vec<f64> {
    let mut out = values.to_vec();
    out.sort_by(f64::total_cmp);
    out
}

/// Linearly interpolated percentile, `q` from 0 to 100.
pub fn percentile(values: &[f64], q: f64) -> f64 {
    percentile_of_sorted(&sorted(values), q)
}

pub fn percentile_of_sorted(sorted: &[f64], q: f64) -> f64 {
    let position = q / 100.0 * (sorted.len() - 1) as f64;
    let below = position.floor() as usize;
    let above = (below + 1).min(sorted.len() - 1);
    let fraction = position - below as f64;
    sorted[below] + (sorted[above] - sorted[below]) * fraction
}

pub fn median(values: &[f64]) -> f64 {
    percentile(values, 50.0)
}

/// 1-based ranks in ascending order, equal values sharing their average rank.
pub fn average_ranks(values: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|&i, &j| values[i].total_cmp(&values[j]));
    let mut ranks = vec![0.0; values.len()];
    let mut start = 0;
    while start < order.len() {
        let mut end = start + 1;
        while end < order.len() && values[order[end]] == values[order[start]] {
            end += 1;
        }
        let rank = (start + 1 + end) as f64 / 2.0;
        for &i in &order[start..end] {
            ranks[i] = rank;
        }
        start = end;
    }
    ranks
}

/// Indices ordered by value, highest first, equal values in their original order.
pub fn order_descending(values: &[f64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|&i, &j| values[j].total_cmp(&values[i]));
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_follows_the_exact_binary_value() {
        assert_eq!(round(2.675, 2), 2.67);
        assert_eq!(round(0.125, 2), 0.12);
        assert_eq!(round(-1.005, 2), -1.0);
        assert!(round(f64::NAN, 2).is_nan());
    }

    #[test]
    fn python_sums_lose_nothing_to_order() {
        assert_eq!(py_sum([1e16, 1.0, -1e16]), 1.0);
        assert_eq!(py_sum([0.1; 10]), 1.0);
        assert_eq!(py_sum([]), 0.0);
        assert!(py_sum([f64::INFINITY, 1.0]).is_infinite());
    }

    #[test]
    fn sums_add_up_at_every_length() {
        for n in [0, 1, 7, 8, 9, 127, 128, 129, 1000] {
            let values: Vec<f64> = (0..n).map(f64::from).collect();
            assert_eq!(sum(&values), f64::from(n * (n - 1).max(0) / 2));
        }
    }

    #[test]
    fn statistics_match_numpy() {
        assert_eq!(percentile(&[3.0, 1.0, 2.0, 4.0], 5.0), 1.15);
        assert_eq!(percentile(&[7.0], 90.0), 7.0);
        assert_eq!(median(&[4.0, 1.0]), 2.5);
        assert_eq!(average_ranks(&[10.0, 20.0, 10.0]), [1.5, 3.0, 1.5]);
        assert_eq!(order_descending(&[1.0, 3.0, 1.0, 2.0]), [1, 3, 0, 2]);
        assert!(variance(&[1.0]).is_nan());
        assert!(correlation(&[1.0, 1.0], &[1.0, 2.0]).is_nan());
        assert!((correlation(&[1.0, 2.0, 3.0], &[2.0, 4.0, 6.0]) - 1.0).abs() < 1e-12);
    }
}
