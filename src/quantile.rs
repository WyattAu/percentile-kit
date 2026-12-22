//! Nearest-rank percentile over samples.
//!
//! Shared by the runtime tracker (which selects a single rank from a
//! snapshot of the ring, or sorts once for a multi-quantile render) and
//! the report gate (which computes P99 from criterion's sampled data), so
//! every caller in the crate uses one rank definition.

/// Zero-based index of the nearest-rank element in an `n`-sample window.
///
/// The rank is `ceil(q * n)` clamped to `[1, n]`, so the index is always
/// in `0..n`. Returns `None` for an empty window or for `q` outside
/// `0.0..=1.0` (including NaN).
fn rank_index(n: usize, q: f64) -> Option<usize> {
    if n == 0 || !(0.0..=1.0).contains(&q) {
        return None;
    }
    let rank = (q * n as f64).ceil().clamp(1.0, n as f64) as usize;
    Some(rank - 1)
}

/// Nearest-rank percentile of an **unsorted** sample slice.
///
/// Same definition as [`nearest_rank`], but for one quantile it only
/// needs the rank-th element: `select_nth_unstable_by` partitions the
/// slice in expected O(n) instead of sorting it in O(n log n). The slice
/// is left partially reordered. Use [`nearest_rank`] on a sorted slice
/// when several quantiles are read from one snapshot.
pub(crate) fn select_rank(samples: &mut [f64], q: f64) -> Option<f64> {
    let n = samples.len();
    let idx = rank_index(n, q)?;
    match idx {
        0 => samples.iter().copied().min_by(f64::total_cmp),
        i if i == n - 1 => samples.iter().copied().max_by(f64::total_cmp),
        i => {
            let (_, value, _) = samples.select_nth_unstable_by(i, f64::total_cmp);
            Some(*value)
        }
    }
}

/// Nearest-rank percentile of a **sorted-ascending** sample slice.
///
/// The rank is `ceil(q * n)` clamped to `[1, n]`; the result is the
/// rank-th smallest sample. `q = 0.0` yields the minimum, `q = 1.0` the
/// maximum. Returns `None` for an empty slice or for `q` outside
/// `0.0..=1.0` (including NaN).
///
/// Passing an unsorted slice is a logic error: the function does not sort
/// (and in debug builds asserts sortedness) because both in-crate callers
/// sort exactly once per snapshot.
///
/// # Extreme quantiles need windows to match
///
/// A nearest-rank quantile with `q` resolves to a **rank**, and the tail
/// resolution is bounded by the sample count: `rank = ceil(q * n)` equals
/// `n` (the maximum) whenever `n < 1 / (1 - q)`. Concretely, P99.9
/// (`q = 0.999`) reads as the maximum for windows under 1,000 samples,
/// and P99.99 (`q = 0.9999`) under **10,000** samples. Below that
/// threshold the read is well-defined but degenerates toward `max` —
/// size the window (or collect longer) before budgeting on it.
pub fn nearest_rank(sorted: &[f64], q: f64) -> Option<f64> {
    let idx = rank_index(sorted.len(), q)?;
    debug_assert!(
        sorted.windows(2).all(|w| matches!(w, [a, b] if a <= b)),
        "nearest_rank requires a sorted-ascending slice"
    );
    sorted.get(idx).copied()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn empty_slice_is_none() {
        assert_eq!(nearest_rank(&[], 0.5), None);
    }

    #[test]
    fn invalid_q_is_none() {
        let s = [1.0, 2.0, 3.0];
        assert_eq!(nearest_rank(&s, -0.1), None);
        assert_eq!(nearest_rank(&s, 1.1), None);
        assert_eq!(nearest_rank(&s, f64::NAN), None);
    }

    #[test]
    fn ranks_hit_min_median_max() {
        let s = [10.0, 20.0, 30.0, 40.0];
        assert_eq!(nearest_rank(&s, 0.0), Some(10.0));
        assert_eq!(nearest_rank(&s, 0.5), Some(20.0)); // ceil(2.0) = 2
        assert_eq!(nearest_rank(&s, 0.51), Some(30.0)); // ceil(2.04) = 3
        assert_eq!(nearest_rank(&s, 1.0), Some(40.0));
    }

    #[test]
    fn single_sample_is_every_quantile() {
        assert_eq!(nearest_rank(&[42.0], 0.0), Some(42.0));
        assert_eq!(nearest_rank(&[42.0], 0.999), Some(42.0));
        assert_eq!(nearest_rank(&[42.0], 1.0), Some(42.0));
    }

    #[test]
    fn select_matches_sorted_reference() {
        let data = [30.0, 8.0, 12.0, 25.0, 11.0, 8.0, 100.0, -4.0];
        for q in [0.0, 0.1, 0.5, 0.51, 0.99, 1.0] {
            let mut sorted = data;
            sorted.sort_by(f64::total_cmp);
            let mut selected = data;
            assert_eq!(
                select_rank(&mut selected, q),
                nearest_rank(&sorted, q),
                "q = {q}"
            );
        }
    }

    #[test]
    fn select_rejects_empty_and_invalid_q() {
        assert_eq!(select_rank(&mut [], 0.5), None);
        let mut s = [1.0, 2.0, 3.0];
        assert_eq!(select_rank(&mut s, -0.1), None);
        assert_eq!(select_rank(&mut s, 1.1), None);
        assert_eq!(select_rank(&mut s, f64::NAN), None);
    }
}
