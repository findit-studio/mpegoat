//! The CRC-16 over the audio.
//!
//! Two lines a size, to read what the four kibibytes of tables buy off
//! adjacent rows:
//!
//! - `bytewise` — one table, a byte a step: LAME's `CRC_update_lookup` and
//!   the shape of FFmpeg's `av_crc` for this polynomial;
//! - `crc16` — slicing by eight, what the writer sums with.
//!
//! The sizes are frames a writer sums: 104 bytes (32 kbit/s at 44.1 kHz),
//! 417 (128 kbit/s at 44.1 kHz), 1440 (the largest layer III frame), and
//! 64 KiB, where the steady state shows. `benches/writer.rs` measures the
//! sum where it is spent: a stream's frames through the writer.

// Built under Miri, and not run there (see the foot of the file).
#![cfg_attr(miri, allow(dead_code, unused_imports))]

use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use mpegoat::crc;

/// Bytes of no pattern, the same on every run.
fn noise(len: usize, mut seed: u32) -> Vec<u8> {
  (0..len)
    .map(|_| {
      seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
      (seed >> 24) as u8
    })
    .collect()
}

/// One road to the sum.
type Road = fn(u16, &[u8]) -> u16;

fn roads() -> [(&'static str, Road); 2] {
  [("bytewise", crc::bytewise), ("crc16", crc::crc16)]
}

fn bench(c: &mut Criterion) {
  let sizes: &[usize] = &[104, 417, 1440, 64 * 1024];
  let mut group = c.benchmark_group("crc16");
  for &size in sizes {
    let data = noise(size, 0x9E37_79B9);
    group.throughput(Throughput::Bytes(size as u64));
    for (name, road) in roads() {
      group.bench_with_input(BenchmarkId::new(name, size), &data, |b, data| {
        b.iter(|| road(black_box(0), black_box(data)))
      });
    }
  }
  group.finish();
}

criterion_group!(benches, bench);

// Criterion times a routine through a C shim (its `alloca` dependency),
// and Miri calls no C: under Miri a bench is built, and its `main` is
// empty.
#[cfg(not(miri))]
criterion_main!(benches);

#[cfg(miri)]
fn main() {}
