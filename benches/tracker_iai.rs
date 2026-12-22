//! Deterministic instruction-count bounds for the tracker hot path (L-10).
//!
//! iai-callgrind counts instructions (`Ir`) under Valgrind, so these
//! numbers are reproducible for a given binary: they are the authoritative
//! observer-effect bound. Each benchmark runs its operation `*_OPS` times
//! on fixed inputs, so the per-operation bound is the reported `Ir`
//! divided by that constant:
//!
//! - `record`: `Ir/op` of one `record()` on a full 4096-slot ring.
//! - `snapshot_p99`: `Ir/op` of one `quantile(0.99)` read on a full ring.
//!   The window copy dominates: the rank-th sample is selected in O(N)
//!   (`select_nth_unstable_by`), no sort.
//! - `snapshot_p99_empty`: the fixed read overhead (mutex + rank on an
//!   empty buffer); subtract it from `snapshot_p99` for the window copy
//!   and selection cost alone.
//! - `render_markdown_full`: `Ir` per five-quantile render (one window
//!   copy, five selections).
//!
//! The criterion benches in `percentile_bench.rs` are the feed-class
//! wall-clock reference (scheduler, allocator and cache noise included);
//! these counts are the bound.
#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::hint::black_box;

use iai_callgrind::{library_benchmark, library_benchmark_group, main};
use percentile_kit::PercentileTracker;

/// Ring capacity under test: the tracker's default.
const CAP: usize = 4096;
/// Records per benchmark run; per-op Ir = reported Ir / RECORD_OPS.
const RECORD_OPS: usize = 1_000;
/// Reads per benchmark run; per-op Ir = reported Ir / READ_OPS.
const READ_OPS: usize = 100;
/// Markdown renders per benchmark run (each render is five quantile
/// reads); per-op Ir = reported Ir / RENDER_OPS.
const RENDER_OPS: usize = 10;

/// Full ring holding pseudo-random samples (deterministic xorshift), so
/// the read-side sort sees a realistic unsorted window instead of an
/// already-sorted best case.
fn filled() -> PercentileTracker<CAP> {
    let tracker = PercentileTracker::new();
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    for _ in 0..CAP {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        tracker.record((state >> 11) as f64);
    }
    tracker
}

fn empty_tracker() -> PercentileTracker<CAP> {
    PercentileTracker::new()
}

// Per-record cost: `RECORD_OPS` wait-free appends into a full ring.
#[library_benchmark]
#[bench::full_ring(setup = filled)]
fn record(tracker: PercentileTracker<CAP>) {
    for i in 0..RECORD_OPS {
        black_box(&tracker).record(black_box(i as f64));
    }
}

// Per-read cost: `READ_OPS` `quantile(0.99)` calls on a full ring. Each
// call locks the scratch mutex, snapshots and sorts the window, then
// takes one nearest-rank lookup.
#[library_benchmark]
#[bench::full_ring(setup = filled)]
fn snapshot_p99(tracker: PercentileTracker<CAP>) {
    for _ in 0..READ_OPS {
        black_box(black_box(&tracker).quantile(black_box(0.99)));
    }
}

// Fixed read overhead: the same read on an empty ring (lock + empty
// sort + rank). Subtract from `snapshot_p99` to isolate the window
// snapshot itself.
#[library_benchmark]
#[bench::empty(setup = empty_tracker)]
fn snapshot_p99_empty(tracker: PercentileTracker<CAP>) {
    for _ in 0..READ_OPS {
        black_box(black_box(&tracker).quantile(black_box(0.99)));
    }
}

// Multi-quantile read: one markdown render reads P50/P99/P99.9/P99.99/max.
// This is the snapshot-read shape: one window copy, one sort, five O(1)
// rank lookups (versus five independent single-quantile reads).
#[library_benchmark]
#[bench::full_ring(setup = filled)]
fn render_markdown_full(tracker: PercentileTracker<CAP>) {
    for _ in 0..RENDER_OPS {
        black_box(black_box(&tracker).render_markdown(black_box("ms")));
    }
}

library_benchmark_group!(
    name = tracker_iai;
    benchmarks = record, snapshot_p99, snapshot_p99_empty, render_markdown_full
);

main!(library_benchmark_groups = tracker_iai);
