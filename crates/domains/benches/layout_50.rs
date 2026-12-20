//! Run with `cargo bench --locked -p plzdiagram-domains --bench layout_50`.
#[path = "../tests/fixtures/ladder_50.rs"]
mod fixture;

use plzdiagram_domains::electrical::layout::layout;
use std::{hint::black_box, time::Instant};

fn main() {
    let spec = fixture::ladder(7, 7);
    // Exclude JSON construction and first-use catalog setup.
    layout(&spec).unwrap().check_geometry().unwrap();
    let mut samples = Vec::with_capacity(101);
    for _ in 0..101 {
        let start = Instant::now();
        let result = layout(black_box(&spec)).unwrap();
        samples.push(start.elapsed());
        black_box(result);
    }
    samples.sort_unstable();
    println!(
        "50-part ladder (101 runs)  median {:?}  p95 {:?}  max {:?}",
        samples[50], samples[95], samples[100]
    );
}
