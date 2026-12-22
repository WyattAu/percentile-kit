//! Criterion benches: hot-path recording, full-ring quantile reads, and
//! report parsing.
//!
//! These are the feed-class wall-clock reference: useful for trends, but
//! they include scheduler, allocator and cache noise. The authoritative
//! L-10 observer-effect bound is the deterministic instruction count in
//! `benches/tracker_iai.rs`.
#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use criterion::{criterion_group, criterion_main, Criterion};
use percentile_kit::{CriterionEstimates, PercentileTracker};
use std::hint::black_box;

const ESTIMATES_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/estimates.json"
));

/// Fill a tracker with pseudo-random samples (deterministic xorshift), so
/// read benches sort a realistic unsorted window instead of an
/// already-sorted best case.
fn fill(tracker: &PercentileTracker<4096>) {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    for _ in 0..4096 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        tracker.record((state >> 11) as f64);
    }
}

fn bench_record_overwrite(c: &mut Criterion) {
    let tracker = PercentileTracker::<4096>::new();
    fill(&tracker);
    c.bench_function("record_overwrite_full_ring", |b| {
        b.iter(|| black_box(&tracker).record(black_box(1.5)))
    });
}

fn bench_quantile_full_ring(c: &mut Criterion) {
    let tracker = PercentileTracker::<4096>::new();
    fill(&tracker);
    c.bench_function("quantile_p99_full_ring", |b| {
        b.iter(|| black_box(&tracker).p99())
    });
}

fn bench_quantile_empty(c: &mut Criterion) {
    let tracker = PercentileTracker::<4096>::new();
    c.bench_function("quantile_p99_empty", |b| {
        b.iter(|| black_box(&tracker).quantile(black_box(0.99)))
    });
}

fn bench_render_markdown(c: &mut Criterion) {
    let tracker = PercentileTracker::<4096>::new();
    fill(&tracker);
    c.bench_function("render_markdown_full_ring", |b| {
        b.iter(|| black_box(&tracker).render_markdown("ns"))
    });
}

fn bench_parse_estimates(c: &mut Criterion) {
    c.bench_function("parse_criterion_estimates", |b| {
        b.iter(|| serde_json::from_str::<CriterionEstimates>(black_box(ESTIMATES_JSON)))
    });
}

criterion_group!(
    benches,
    bench_record_overwrite,
    bench_quantile_full_ring,
    bench_quantile_empty,
    bench_render_markdown,
    bench_parse_estimates
);
criterion_main!(benches);
