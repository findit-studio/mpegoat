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
//! `cold` sums a 417-byte frame after 64 KiB of other memory was walked,
//! as a muxer sums one frame between an encoder's passes: the scalar road
//! reads its four kibibytes of tables from wherever they were pushed to,
//! and the folding reads none.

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
  let sizes: &[usize] = if cfg!(miri) {
    &[104]
  } else {
    &[104, 417, 1440, 64 * 1024]
  };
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

  let mut group = c.benchmark_group(format!("crc16-cold/{:?}", crc::backend()));
  let frame = noise(417, 0x1234_5678);
  // Larger than a first-level data cache, walked between two frames.
  let mut other = noise(if cfg!(miri) { 256 } else { 256 * 1024 }, 0x0BAD_CAFE);
  group.throughput(Throughput::Bytes(frame.len() as u64));
  for (name, road) in roads() {
    group.bench_function(BenchmarkId::new(name, frame.len()), |b| {
      b.iter(|| {
        for byte in other.iter_mut().step_by(64) {
          *byte = byte.wrapping_add(1);
        }
        road(black_box(0), black_box(&frame))
      })
    });
  }
  // The walk alone, to subtract.
  group.bench_function("walk-alone", |b| {
    b.iter(|| {
      for byte in other.iter_mut().step_by(64) {
        *byte = byte.wrapping_add(1);
      }
      black_box(&other);
    })
  });
  group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
