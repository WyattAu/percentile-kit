# percentile-kit

[![Estate integration](https://github.com/WyattAu/estate-integration/actions/workflows/ci.yml/badge.svg)](https://github.com/WyattAu/estate-integration/actions/workflows/ci.yml)

Latency percentile tracking and budget gates for Rust; the WyattAu estate's
P50/P99/P99.9/P99.99 workflow: track latencies at runtime from a lock-free
sliding window, gate criterion benchmark regressions against budgets
committed in `percentile-budgets.toml`.

- **Lock-free hot path**: `record` is one relaxed `fetch_add` on a
  cache-line-padded write index plus one `Release` slot store; never
  blocks, locks, or allocates.
- **Sliding window, honestly documented**: fixed-capacity ring with
  oldest-sample overwrite; nearest-rank `P50`/`P99`/`P99.9`/`P99.99`/max
  reads. NaN samples are rejected at append. For cumulative Prometheus
  histograms use [`metrics-kit`](https://github.com/WyattAu/metrics-kit).
- **Zero criterion dependency**: the report half parses criterion's
  `estimates.json` / `sample.json` with serde; P50 from the `median`
  point estimate, P99 and P99.99 nearest-rank over sampled data.
- **Committed budgets, CI enforcement**: `[[budget]]` entries in TOML with
  per-metric `max_regression_pct`; PASS/FAIL markdown tables for READMEs
  and a hard `ensure_pass()` gate for CI.
- **Loom-modelled concurrency**: two-producer/one-reader models prove
  ticket integrity (no torn index reads, no lost/duplicated appends) and
  snapshot exactness.
- **`#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`**, clippy
  `unwrap_used`/`expect_used`/`panic`/`indexing_slicing` denied.

## Install

```toml
[dependencies]
percentile-kit = "1"
```

## Example

```rust
use percentile_kit::PercentileTracker;

let tracker = PercentileTracker::<4096>::new();
for latency in [12.0, 8.0, 30.0, 25.0, 11.0] {
    tracker.record(latency);
}

assert_eq!(tracker.count(), 5);
assert_eq!(tracker.p50(), Some(12.0));
assert_eq!(tracker.p99(), Some(30.0));

// README-ready table row:
let row = tracker.render_markdown("ms");
assert!(row.contains("| P50 (ms) | P99 (ms) | P99.9 (ms) | P99.99 (ms) | Max (ms) | N |"));
```

### Tail tiers need windows to match

Nearest-rank reads resolve to a **rank**: `ceil(q · n)` of `n` samples.
When that rank clamps to `n`, the quantile *is* the maximum. So a tier is
only honest at a minimum window size:

| Tier | Minimum samples in window | Below that |
|---|---|---|
| P99.9 | ~1,000 | reads as max |
| P99.99 | **10,000** | reads as max |

`PercentileTracker`'s default capacity is 4096, so **size `N` ≥ 10_000**
and let the window fill before budgeting on `p9999()`. The `p9999()`
read is always well-defined; it just doesn't resolve above `max()` on
small windows.

## Budget gates for criterion benches

Commit the budgets next to your benches:

```toml
# percentile-budgets.toml
[[budget]]
metric = "fib_recursive"   # criterion bench directory under target/criterion
p50 = 100.0                # optional: budget for the median (ns, µs; your unit)
p99 = 250.0                # optional: budget for P99 (needs sample.json)
p999 = 300.0               # optional: budget for P99.9 (needs ≥1k samples, see below)
p9999 = 400.0              # optional: budget for P99.99 (needs ≥10k samples, see below)
max_regression_pct = 10.0  # allowed excess, percent
```

Gate them in CI:

```rust,ignore
use std::path::Path;

let report = percentile_kit::check_budgets(
    Path::new("percentile-budgets.toml"),
    Path::new("target/criterion"),
)?;
println!("{}", report.to_markdown());
report.ensure_pass()?; // Err(BudgetExceeded{..}) fails the job
```

The canonical budget table (what `to_markdown()` emits and what estate
READMEs paste):

| Metric | P50 | P99 | P99.9 | P99.99 | Regression | Status |
|---|---|---|---|---|---|---|
| fib_recursive | 98.00 / ≤100.00 | 105.00 / ≤110.00 | 108.00 / ≤115.00 | 112.00 / ≤130.00 | -2.0% | PASS |
| sort_strings | 98.00 / ≤50.00 | n/a | n/a | n/a | +96.0% | FAIL |

Cells are `observed / ≤budget`; `n/a` means the value was not measurable
(no `sample.json`) or not budgeted; Regression is the worst excess across
gated cells.

A note on `p999`/`p9999` budgets: criterion's default sample count is
100, so P99.9 and P99.99 observed values computed from default criterion
output **are the max**. Only commit a `p999` budget when the bench
collects ≥1,000 per-iteration samples, and a `p9999` budget when it
collects ≥10,000 per-iteration samples (`sample_size` in the bench
config); otherwise you are budgeting the maximum under a different name.

## Measured noise floors

Comparators that call every delta a regression need to know how much
spread a bench actually has. `measured_noise_floor` measures it from
repeated samples of the same bench:

```rust
let samples: Vec<f64> = percentile_kit::parse_criterion_sample(
    std::path::Path::new("target/criterion/fib_recursive/new/sample.json"),
)?;
if let Some(floor) = percentile_kit::measured_noise_floor(&samples) {
    println!("median {:.2}, floor ±{:.2}%", floor.median, floor.floor_pct);
}
// or, in one step:
let floor = percentile_kit::noise_floor_from_criterion(
    std::path::Path::new("target/criterion/fib_recursive/new/sample.json"),
)?;
```

The method, robust and distribution-free:

1. `median`: the median of the samples.
2. Per-sample deviation from the median, in percent.
3. `mad_pct`: the median of those deviations (MAD). Its ~50% breakdown
   point means a minority of outliers cannot move it; for roughly normal
   data `1.4826 · mad_pct` estimates the standard deviation.
4. `p95_pct`: the nearest-rank 95th percentile of the deviations.
5. `floor_pct = max(p95_pct, 0.5)`: the recommended comparator floor,
   never tighter than half a percent.

The floor is only meaningful with **≥ 10 samples** (fewer returns
`None`; prefer dozens, since the MAD and P95 get more stable with every
repeat). It is permutation invariant and unit-independent.

Honesty note: a noise floor is a **measurement of the machine**, not a
guarantee. It describes the run that produced it; a floor measured on a
quiet workstation does not transfer to a loaded CI runner. Recompute it
per bench-run instead of committing one number forever.

## Performance

### Overhead bound (L-10 observer effect)

ADR-0028 law L-10 requires instrumentation to state its overhead bound.
Measured with iai-callgrind (deterministic instruction counts under
Valgrind) on 2026-12-15, x86_64, `N = 4096` (`benches/tracker_iai.rs`;
per-op is the reported count divided by the operation count):

| Operation | Ir/op | Raw count |
|---|---|---|
| `record(x)` | **~19** | 19,124 / 1,000 appends |
| `quantile(0.99)` read, full window (copy + select) | **~183k** | 18,317,634 / 100 reads |
| `quantile(0.99)` read, empty window (fixed overhead) | ~88 | 8,833 / 100 reads |
| `render_markdown`, five quantiles (copy once + five selects) | ~538k | 5,382,375 / 10 renders |

The `record` bound applies **per recorded sample**: it multiplies by the
number of live trackers, so a service tracking K metrics or K budget-file
buckets pays K × ~19 Ir per sample. Reads are expected O(N) per call: the
window is copied under the scratch mutex and only the rank-th sample is
selected (`select_nth_unstable_by`), no sort. The ~183k figure is for
N = 4096 and scales with N; the pre-select sort measured ~982k. A
multi-quantile render copies once and selects each rank: ~538k Ir, versus
~1.0M for sorting one snapshot and ~4.9M for five separate sorted reads
(the pre-select shape).

Criterion (`benches/percentile_bench.rs`) is the feed-class wall-clock
reference, same machine and date: `record` 8.7 ns, full-window P99 read
30.3 µs (84 µs before the select path), empty read 40 ns, markdown render
127 µs. It includes scheduler, allocator and cache noise; the iai
instruction counts above are the bound.

Cost model:

| Operation | Path | Cost model |
|---|---|---|
| `tracker.record(x)` | hot | 1 relaxed `fetch_add` + 1 `Release` store, padded index |
| `tracker.p99()` | read | O(N) expected selection under a mutex; appends never block |
| `parse_criterion_estimates` | CI | serde JSON, no criterion dependency |

Reproduce: `cargo bench --bench tracker_iai` (needs valgrind and the
matching `iai-callgrind-runner`).

## Feature flags

| Feature | Default | Description |
|---|---|---|
| `tracker` | yes | `PercentileTracker`, `CachePadded` |
| `report` | yes | criterion parsing, `Budget`, `check_budgets`, `measured_noise_floor`, `ReportError` |
| `loom` | no | loom model doubles (`loom_tracker`) for exhaustive concurrency proofs |

## Stability

`percentile-kit` is 1.0. Breaking changes require a minor bump and a `#[deprecated]`
window of at least one minor release; MSRV bumps are minor releases, never
patch releases. `missing_docs` is denied and `unsafe` is forbidden. See the
changelog for the short list of explicitly non-contractual behaviours.

## License

Licensed under either of [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT)
at your option.
