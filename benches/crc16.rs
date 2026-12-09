//! The CRC-16 over the audio, by each road.
//!
//! Three lines a size, to read the gain off adjacent rows:
//!
//! - `bytewise` — one table, a byte a step: LAME's `CRC_update_lookup` and
//!   the shape of FFmpeg's `av_crc` for this polynomial;
//! - `scalar` — slicing by eight, the fallback every target has;
//! - `dispatched` — what `mpegoat::crc::crc16` takes on this CPU: the
//!   carry-less multiply where it has one (the group's name says which).
//!
//! The sizes are frames a writer sums: 104 bytes (32 kbit/s at 44.1 kHz),
//! 417 (128 kbit/s at 44.1 kHz), 1440 (the largest layer III frame), and
//! 64 KiB, where the folding's steady state shows.
//!
//! The ratio between the rows is the sum's alone. `benches/writer.rs`
//! measures the same gain where it is spent — a stream's frames through
//! the writer, by each road — and there it is a tenth to a fifth of a
//! microsecond a frame: no faster a muxer by any measure a caller takes.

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

fn roads() -> [(&'static str, Road); 3] {
  [
    ("bytewise", crc::bytewise),
    ("scalar", crc::scalar),
    ("dispatched", crc::crc16),
  ]
}

fn bench(c: &mut Criterion) {
  let sizes: &[usize] = &[104, 417, 1440, 64 * 1024];
  let mut group = c.benchmark_group(format!("crc16/{:?}", crc::backend()));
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
