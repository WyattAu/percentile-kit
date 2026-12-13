//! Allocation budgets for the tracker hot paths (measurement standard
//! MS-4, audit 2026-12-09 wave 2).
//!
//! Installs alloc-kit's counting allocator and enforces committed
//! ceilings for `record` (wait-free: ticket + slot store, must not
//! allocate) and for the snapshot path behind `quantile` (the Mutex
//! scratch is where the first window's sort buffer comes from; warm
//! snapshots reuse it).

// Budget-file reads and the counting allocator are native-only (io-lanes
// 2026-12-13): the wasmtime runner has no preopened dir for `alloc.budget`.
#![cfg(not(target_family = "wasm"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use alloc_kit::{load_budget_file, reset, snapshot, Budget};
use percentile_kit::PercentileTracker;

#[global_allocator]
static TRACKING: alloc_kit::Tracking = alloc_kit::Tracking;

/// Window capacity; the test fills it exactly.
const N: usize = 64;

fn budget(name: &str) -> Budget {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/alloc.budget");
    load_budget_file(&path)
        .expect("tests/alloc.budget parses")
        .into_iter()
        .find_map(|(n, b)| (n == name).then_some(b))
        .expect("budget entry exists")
}

#[test]
fn tracker_record_and_snapshot_alloc_budget() {
    let tracker = PercentileTracker::<N>::new();

    reset();
    let mut value = 0.5_f64;
    for _ in 0..N {
        tracker.record(value);
        value += 1.0;
    }
    let record = snapshot();
    println!(
        "MEASURED record-window: allocs={} live_bytes={}",
        record.total_allocs, record.live_bytes
    );
    budget("record-window")
        .check("record-window", record)
        .expect("record-window within budget");

    reset();
    let cold = tracker.p99().expect("window is non-empty");
    let cold_snapshot = snapshot();
    println!(
        "MEASURED snapshot-cold: allocs={} live_bytes={} p99={cold}",
        cold_snapshot.total_allocs, cold_snapshot.live_bytes
    );
    budget("snapshot-cold")
        .check("snapshot-cold", cold_snapshot)
        .expect("snapshot-cold within budget");

    reset();
    let warm = tracker.p50().expect("window is non-empty");
    let warm_snapshot = snapshot();
    println!(
        "MEASURED snapshot-warm: allocs={} live_bytes={} p50={warm}",
        warm_snapshot.total_allocs, warm_snapshot.live_bytes
    );
    budget("snapshot-warm")
        .check("snapshot-warm", warm_snapshot)
        .expect("snapshot-warm within budget");
}
