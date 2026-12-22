# Changelog

All notable changes to this project are documented here. Format: [Keep a
Changelog](https://keepachangelog.com/): versions follow [semver](https://semver.org).

## [Unreleased]

## [1.2.0] - 2026-12-15

### Added

- `report` feature: `measured_noise_floor` derives a robust,
  distribution-free noise floor from repeated benchmark samples: median,
  MAD-based spread, P95 deviation, and `max(p95, 0.5%)` as the
  recommended floor (requires >= 10 samples). `noise_floor_from_criterion`
  applies it to criterion output by reusing `parse_criterion_sample`, so
  comparators stop relying on flat default floors (2% criterion, 0.5%
  iai).

### Changed

- `tracker`: single-quantile reads (`quantile`, `p50`, `p99`, `p999`,
  `p9999`, `max`) now select the nearest-rank sample with
  `select_nth_unstable_by` instead of sorting the window: expected O(N)
  instead of O(N log N), ~183k vs ~982k Ir per P99 read at N = 4096.
  `render_markdown` copies the window once and selects each of its five
  ranks (~538k vs ~4.9M Ir). Returned values are unchanged; the scratch
  buffer is still reused across reads.

### Documented

- Benchmarks now state the observer-effect bound for the tracker hot path
  (ADR-0028 L-10): `record()` at ~19 Ir per sample, a P99 read at ~982k Ir
  before the O(N) read path, and ~71 Ir fixed overhead for an empty-window
  read, so instrumentation overhead can be reasoned about explicitly.

## [1.1.0] - 2026-12-09

### Added

- `tracker` feature: `PercentileTracker::p9999()`: nearest-rank P99.99
  over the sliding window, plus a `P99.99` column in
  `render_markdown(unit)`. Honest by construction: nearest-rank P99.99
  needs **≥10,000 samples in the window** to resolve above the maximum;
  below that threshold it reads as `max` (documented on the method, in
  `nearest_rank`, and in the README).
- `report` feature: `p9999` per-metric field on `[[budget]]` TOML
  entries, `p9999_observed`/`p9999_budget` on `BudgetRow`, a `P99.99`
  column in the budget table, and P99.99 gating in `check_budgets` /
  `ensure_pass` (computed nearest-rank over `sample.json` when present).
  Criterion's default sample size is 100, so a P99.99 budget on default
  output budgets the max; the module docs and README say so.
- `report` feature: native `p999` per-metric budget field on `[[budget]]`
  TOML entries (P99.9), with `p999_observed`/`p999_budget` on `BudgetRow`,
  a `P99.9` column in the budget table, and P99.9 gating in
  `check_budgets` / `ensure_pass`. Honesty note: nearest-rank P99.9 needs
  **≥1,000 samples in the window** to resolve above the maximum; below
  that it reads as `max`. This unblocks downstream consumers (ferro,
  kestrel) that previously carried local `Budget.p999` serde schema
  extensions against the published crate.

### Changed

- `BudgetReport::to_markdown` / `BudgetRow::to_markdown_row` emit a
  six-column table (`Metric | P50 | P99 | P99.9 | P99.99 | Regression |
  Status`); downstream parsers of that table must accept the extra
  column. `BudgetRow` gained public fields (additive; struct-literal
  construction outside the crate needs the new fields).

## [1.0.0] - 2026-10-29

### Declared stable

First 1.0. `percentile-kit` enforces production latency budgets; this release commits the P50/P99 computation, the criterion-output parsing, and the CI budget-gate surface as API-stable.

### Guarantees from here on

- Breaking changes to public items require a minor bump plus a `#[deprecated]`
  window of at least one minor release.
- MSRV bumps are minor releases, not patch releases.
- `#![deny(missing_docs)]` and `#![forbid(unsafe_code)]` are enforced.
- Committed budgets are enforced identically on any 1.x release; a gate that passes today passes on every later 1.x.

### Explicitly not guaranteed

- New percentile kinds (P90, P999) may arrive in minors behind new methods; existing percentile semantics will not change.

## [0.1.0] - 2026-09-15

### Added

- `tracker` feature: `PercentileTracker<const N = 4096>`; fixed-capacity
  sliding window of `f64` samples with wait-free append (one relaxed
  `fetch_add` on a cache-line-padded write index + one `Release` slot
  store), NaN rejection, oldest-sample overwrite semantics, nearest-rank
  `quantile`/`p50`/`p99`/`p999`/`max` reads, and a README-ready
  `render_markdown(unit)` table.
- `report` feature: criterion `estimates.json`/`sample.json` parsing
  (zero criterion dependency), committed `percentile-budgets.toml`
  budgets with per-metric `max_regression_pct`, `check_budgets` gating,
  PASS/FAIL `BudgetReport` markdown tables, and a hard
  `BudgetReport::ensure_pass()` CI gate; `ReportError` (thiserror,
  `non_exhaustive`).
- Loom models (`loom` feature): two-producer/one-reader proofs of ticket
  integrity and snapshot exactness under every interleaving.
- Proptest suite (quantile vs sorted reference, 1000 cases; NaN
  rejection; count capping), golden-file report tests, budget
  pass/fail matrix, markdown snapshots, criterion benches
  (record throughput, full-ring quantile, report parse).
