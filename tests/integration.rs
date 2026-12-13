//! Integration tests: tracker lifecycle under concurrency, and the full
//! committed-budget → criterion-output → PASS/FAIL gate on synthetic
//! criterion trees.

// Threads and tempfile are native-only (io-lanes 2026-12-13).
#![cfg(all(feature = "tracker", feature = "report", not(target_family = "wasm")))]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use percentile_kit::{check_budgets, PercentileTracker, ReportError};
use std::path::Path;
use std::sync::Arc;

const BUDGETS_TOML: &str = "\
[[budget]]
metric = \"fib_recursive\"
p50 = 100.0
p99 = 110.0
max_regression_pct = 5.0

[[budget]]
metric = \"sort_strings\"
p50 = 50.0
max_regression_pct = 0.0
";

/// Writes a synthetic criterion tree for one bench from the golden
/// fixtures.
fn write_bench(root: &Path, bench: &str, with_sample: bool) {
    let new_dir = root.join(bench).join("new");
    std::fs::create_dir_all(&new_dir).expect("mkdir");
    let manifest = env!("CARGO_MANIFEST_DIR");
    std::fs::copy(
        format!("{manifest}/tests/fixtures/estimates.json"),
        new_dir.join("estimates.json"),
    )
    .expect("copy estimates");
    if with_sample {
        std::fs::copy(
            format!("{manifest}/tests/fixtures/sample.json"),
            new_dir.join("sample.json"),
        )
        .expect("copy sample");
    }
}

#[test]
fn tracker_service_lifecycle_under_concurrency() {
    let tracker = Arc::new(PercentileTracker::<1024>::new());
    let handles: Vec<_> = (0..4)
        .map(|worker| {
            let tracker = Arc::clone(&tracker);
            std::thread::spawn(move || {
                for i in 0..500u64 {
                    // 0.25-style binary-exact values keep order-independent
                    // sums deterministic; values stay in the worker's band.
                    tracker.record(1.0 + (worker * 500 + i) as f64 * 0.25);
                }
            })
        })
        .collect();
    for h in handles {
        h.join().expect("join");
    }

    assert_eq!(tracker.count(), 1024);
    let p50 = tracker.p50().expect("non-empty");
    let p99 = tracker.p99().expect("non-empty");
    let p9999 = tracker.p9999().expect("non-empty");
    let max = tracker.max().expect("non-empty");
    assert!(p50 <= p99 && p99 <= p9999 && p9999 <= max);
    assert!(p99 <= tracker.p999().expect("non-empty"));
    // 1024 samples < 10_000: P99.99 is documented to read as the max.
    assert_eq!(p9999, max);

    let markdown = tracker.render_markdown("us");
    assert!(markdown.contains("| P50 (us) | P99 (us) | P99.9 (us) | P99.99 (us) | Max (us) | N |"));
    assert!(markdown.contains("| 1024 |"));
}

#[test]
fn budget_gate_full_pass() {
    let dir = tempfile::tempdir().expect("tempdir");
    let criterion = dir.path().join("criterion");
    write_bench(&criterion, "fib_recursive", true);
    write_bench(&criterion, "sort_strings", false); // no sample.json → P99 n/a

    let budgets = dir.path().join("percentile-budgets.toml");
    std::fs::write(&budgets, BUDGETS_TOML).expect("write budgets");

    let report = check_budgets(&budgets, &criterion).expect("report");
    assert!(
        !report.pass,
        "sort_strings must fail the report: {report:?}"
    );
    assert_eq!(report.rows.len(), 2);
    let fib = report.rows.first().expect("two rows");
    assert_eq!(fib.metric, "fib_recursive");
    assert_eq!(fib.p50_observed, Some(98.0));
    assert_eq!(fib.p99_observed, Some(105.0));
    let sort = report.rows.get(1).expect("two rows");
    // sort_strings: P50 98.0 vs 50.0 budget at 0% allowed → FAIL.
    assert!(!sort.pass);
    assert!(!report.pass);
    assert!(report.ensure_pass().is_err());

    // Markdown snapshot of the full table.
    assert_eq!(
        report.to_markdown(),
        "| Metric | P50 | P99 | P99.9 | P99.99 | Regression | Status |\n\
         |---|---|---|---|---|---|---|\n\
         | fib_recursive | 98.00 / ≤100.00 | 105.00 / ≤110.00 | 105.00 / — | 105.00 / — | -2.0% | PASS |\n\
         | sort_strings | 98.00 / ≤50.00 | n/a | n/a | n/a | +96.0% | FAIL |"
    );
}

#[test]
fn budget_gate_all_within_budget_passes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let criterion = dir.path().join("criterion");
    write_bench(&criterion, "fib_recursive", true);

    let budgets = dir.path().join("percentile-budgets.toml");
    std::fs::write(
        &budgets,
        "[[budget]]\nmetric = \"fib_recursive\"\np50 = 100.0\np99 = 110.0\nmax_regression_pct = 5.0\n",
    )
    .expect("write budgets");

    let report = check_budgets(&budgets, &criterion).expect("report");
    assert!(report.pass);
    assert!(report.ensure_pass().is_ok());
}

#[test]
fn missing_bench_is_a_hard_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let criterion = dir.path().join("criterion");
    write_bench(&criterion, "fib_recursive", true);

    let budgets = dir.path().join("percentile-budgets.toml");
    std::fs::write(
        &budgets,
        "[[budget]]\nmetric = \"ghost_bench\"\np50 = 1.0\nmax_regression_pct = 0.0\n",
    )
    .expect("write budgets");

    let err = check_budgets(&budgets, &criterion).unwrap_err();
    assert!(
        matches!(err, ReportError::MissingEstimates { ref bench } if bench == "ghost_bench"),
        "unexpected error: {err:?}"
    );
}

#[test]
fn malformed_budget_file_is_reported() {
    let dir = tempfile::tempdir().expect("tempdir");
    let budgets = dir.path().join("percentile-budgets.toml");
    std::fs::write(&budgets, "[[budget]]\nmetricx = \"oops\"\n").expect("write budgets");

    let err = check_budgets(&budgets, dir.path().join("criterion").as_path()).unwrap_err();
    assert!(matches!(err, ReportError::MalformedBudget { .. }));
}

#[test]
fn corrupted_estimates_json_is_reported() {
    let dir = tempfile::tempdir().expect("tempdir");
    let criterion = dir.path().join("criterion");
    let new_dir = criterion.join("fib_recursive").join("new");
    std::fs::create_dir_all(&new_dir).expect("mkdir");
    std::fs::write(new_dir.join("estimates.json"), "[]").expect("write");

    let budgets = dir.path().join("percentile-budgets.toml");
    std::fs::write(
        &budgets,
        "[[budget]]\nmetric = \"fib_recursive\"\np50 = 1.0\nmax_regression_pct = 0.0\n",
    )
    .expect("write budgets");

    let err = check_budgets(&budgets, &criterion).unwrap_err();
    assert!(matches!(err, ReportError::InvalidJson { .. }));
}

#[test]
fn p9999_budget_gates_only_when_sample_is_large_enough() {
    let dir = tempfile::tempdir().expect("tempdir");
    let criterion = dir.path().join("criterion");
    let new_dir = criterion.join("fib_recursive").join("new");
    std::fs::create_dir_all(&new_dir).expect("mkdir");
    std::fs::copy(
        format!(
            "{}/tests/fixtures/estimates.json",
            env!("CARGO_MANIFEST_DIR")
        ),
        new_dir.join("estimates.json"),
    )
    .expect("copy estimates");

    // 10,000 per-iteration samples: values 1..=10_000 ns, one iteration
    // each — iters[i] pairs with times[i] in criterion's schema.
    let ones: Vec<&str> = std::iter::repeat_n("1.0", 10_000).collect();
    let times: Vec<String> = (1..=10_000).map(|i| i.to_string()).collect();
    std::fs::write(
        new_dir.join("sample.json"),
        format!(
            "{{\"iters\": [{}], \"times\": [{}]}}",
            ones.join(","),
            times.join(",")
        ),
    )
    .expect("write sample");

    let budgets = dir.path().join("percentile-budgets.toml");
    // p9999 observed = 9999.0 (rank ceil(0.9999 * 10_000) = 9_999th
    // smallest). Budget 9_000 at 0% → +11.1% → FAIL.
    std::fs::write(
        &budgets,
        "[[budget]]\nmetric = \"fib_recursive\"\np50 = 100.0\np9999 = 9000.0\nmax_regression_pct = 0.0\n",
    )
    .expect("write budgets");
    let report = check_budgets(&budgets, &criterion).expect("report");
    let row = report.rows.first().expect("one row");
    assert_eq!(row.p9999_observed, Some(9_999.0));
    assert!(!row.pass);
    assert!((row.regression_pct - 11.1).abs() < 1e-9); // (9999-9000)/9000 * 100
    assert!(report.ensure_pass().is_err());

    // Budget above the observed tail → PASS, and an unused p9999 cell
    // renders as `observed / —`.
    std::fs::write(
        &budgets,
        "[[budget]]\nmetric = \"fib_recursive\"\np50 = 100.0\nmax_regression_pct = 0.0\n",
    )
    .expect("write budgets");
    let report = check_budgets(&budgets, &criterion).expect("report");
    assert!(report.pass);
    assert!(report
        .rows
        .first()
        .expect("one row")
        .to_markdown_row()
        .contains("9999.00 / —"));
}
