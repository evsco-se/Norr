//! Isolated, alternating measurements for profile operations. No browser startup.
use std::{hint::black_box, time::Instant};

pub fn compare<T, R>(
    label: &str,
    prepare: impl Fn() -> T,
    before: impl Fn(T) -> R,
    after: impl Fn(T) -> R,
) {
    let mut samples = [Vec::new(), Vec::new()];
    for i in 0..32 {
        for j in [i % 2, 1 - i % 2] {
            let input = black_box(prepare());
            let start = Instant::now();
            let output = black_box(if j == 0 { before(input) } else { after(input) });
            let dt = start.elapsed().as_nanos() as u64;
            if i != 0 {
                samples[j].push(dt);
            }
            drop(output);
        }
    }
    let wins = samples[0]
        .iter()
        .zip(&samples[1])
        .filter(|(old, new)| new < old)
        .count();
    let mut med = [0; 2];
    for j in 0..2 {
        samples[j].sort_unstable();
        med[j] = samples[j][15];
    }
    eprintln!("{label} ns old={} new={} wins={wins}/31", med[0], med[1]);
}
