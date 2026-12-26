//! Small statistics with NumPy's and pandas' conventions.

pub fn mean(x: &[f64]) -> f64 {
    x.iter().sum::<f64>() / x.len() as f64
}

/// Sample variance (n - 1).
pub fn variance(x: &[f64]) -> f64 {
    covariance(x, x)
}

pub fn std_dev(x: &[f64]) -> f64 {
    variance(x).sqrt()
}

pub fn covariance(a: &[f64], b: &[f64]) -> f64 {
    let (ma, mb) = (mean(a), mean(b));
    a.iter().zip(b).map(|(x, y)| (x - ma) * (y - mb)).sum::<f64>() / (a.len() as f64 - 1.0)
}

/// Pearson correlation, limited to [-1, 1].
pub fn correlation(a: &[f64], b: &[f64]) -> f64 {
    (covariance(a, b) / (variance(a) * variance(b)).sqrt()).clamp(-1.0, 1.0)
}

/// Linear-interpolation percentile of unsorted values, `q` in 0..=100.
pub fn percentile(x: &[f64], q: f64) -> f64 {
    let mut sorted = x.to_vec();
    sorted.sort_by(f64::total_cmp);
    let at = q / 100.0 * (sorted.len() - 1) as f64;
    let (lo, hi) = (sorted[at.floor() as usize], sorted[at.ceil() as usize]);
    lo + (hi - lo) * at.fract()
}

pub fn median(x: &[f64]) -> f64 {
    percentile(x, 50.0)
}

/// 1-based ranks; equal values share the average of their places.
pub fn ranks(x: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..x.len()).collect();
    order.sort_by(|a, b| x[*a].total_cmp(&x[*b]));
    let mut out = vec![0.0; x.len()];
    let mut start = 0;
    while start < order.len() {
        let value = x[order[start]];
        let end = start + order[start..].iter().take_while(|i| x[**i] == value).count();
        for i in &order[start..end] {
            out[*i] = (start + 1 + end) as f64 / 2.0;
        }
        start = end;
    }
    out
}

/// Share of a group each value ranks at or above, in (0, 1]; missing values get none.
pub fn percentile_ranks(x: &[Option<f64>], ascending: bool) -> Vec<Option<f64>> {
    let known: Vec<f64> = x.iter().flatten().map(|v| if ascending { *v } else { -*v }).collect();
    let mut ranked = ranks(&known).into_iter().map(|r| r / known.len() as f64);
    x.iter().map(|v| v.and_then(|_| ranked.next())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ties_share_a_rank() {
        assert_eq!(ranks(&[3.0, 1.0, 3.0, 2.0]), [3.5, 1.0, 3.5, 2.0]);
        assert_eq!(percentile_ranks(&[Some(1.0), None, Some(2.0)], false), [Some(1.0), None, Some(0.5)]);
    }

    #[test]
    fn percentiles_interpolate() {
        assert_eq!(percentile(&[4.0, 1.0, 3.0, 2.0], 50.0), 2.5);
        assert_eq!(median(&[5.0]), 5.0);
    }
}
