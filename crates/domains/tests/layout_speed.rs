#[path = "fixtures/ladder_50.rs"]
mod fixture;

use plzdiagram_domains::electrical::layout::layout;
use std::time::{Duration, Instant};

#[test]
fn large_ladder_lays_out_quickly() {
    let spec = fixture::ladder(20, 20);
    assert_eq!(spec.nodes.len(), 401);
    let start = Instant::now();
    let diagram = layout(&spec).unwrap();
    let elapsed = start.elapsed();
    diagram.check_geometry().unwrap();
    assert!(
        elapsed < Duration::from_millis(150),
        "layout took {elapsed:?}"
    );
}
