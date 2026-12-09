//! The writer end to end: what a frame costs, and what the two ends do.
//!
//! - `frames` — a stream of ten thousand frames handed to
//!   [`Writer::frame`], each yield read; beside it `crc-alone`, the CRC-16
//!   over the same bytes and nothing else. The gap between the two is
//!   everything a frame costs that is not its sum: the header's parse, the
//!   judging, the counts and the bag. `unseekable` is the same stream with
//!   no Xing frame, and so no sum: that gap alone.
//! - `sink` — the same stream through the adapter (with `std`) into
//!   memory that is already there: a frame's cost with its copy, beside
//!   `copy-alone`.
//! - `head` — opening a stream whose ID3v2 tag holds a picture of one
//!   mebibyte and draining the head: the picture is the caller's own
//!   slice, handed back, so the cost does not grow with it; `head-unsync`
//!   is the same tag unsynchronised, which reads every byte once.
//! - `finish` — the table of contents and the tag's CRC: the same work
//!   whatever the stream's length.
//!
//! The group's name says which road the CRC takes on this CPU; build with
//! `RUSTFLAGS='--cfg mpegoat_force_scalar'` for the other. Read `frames`
//! by the frame, not as a ratio: the folding takes a tenth to a fifth of
//! a microsecond off each of ten thousand frames, and that is all it
//! takes off a stream.

// Built under Miri, and not run there (see the foot of the file).
#![cfg_attr(miri, allow(dead_code, unused_imports))]

use std::hint::black_box;

use criterion::{BatchSize, Criterion, Throughput, criterion_group, criterion_main};
use mpegoat::{FrameId, Id3v2, Layer, Options, Picture, Sink, TextFrame, Writer, crc};

/// The frames of a stream: MPEG-1 layer III at 44.1 kHz, the bit rate
/// turning through 96, 128 and 160 kbit/s, bytes of no pattern after each
/// header.
fn frames(count: usize) -> Vec<Vec<u8>> {
  let mut seed = 0x9E37_79B9u32;
  (0..count)
    .map(|index| {
      // The bit rate's index, and the frame's length at 44.1 kHz.
      let (rate, len) = [(7u8, 313usize), (9, 417), (10, 522)][index % 3];
      let mut frame: Vec<u8> = (0..len)
        .map(|_| {
          seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
          (seed >> 24) as u8
        })
        .collect();
      frame[..4].copy_from_slice(&[0xFF, 0xFB, rate << 4, 0x00]);
      frame
    })
    .collect()
}

fn bench(c: &mut Criterion) {
  let frames = frames(10_000);
  let bytes: u64 = frames.iter().map(|frame| frame.len() as u64).sum();
  let mut group = c.benchmark_group(format!("writer/{:?}", crc::backend()));

  group.throughput(Throughput::Bytes(bytes));
  for (name, sink) in [("frames", Sink::Seekable), ("unseekable", Sink::Unseekable)] {
    let options = Options::new(Layer::III).with_sink(sink);
    group.bench_function(name, |b| {
      b.iter(|| {
        let (mut writer, _) = Writer::open(&options).expect("opened");
        for frame in &frames {
          let yielded = writer.frame(black_box(frame)).expect("a frame");
          black_box(yielded.slices());
        }
        black_box(writer.finish().len())
      })
    });
  }
  group.bench_function("crc-alone", |b| {
    b.iter(|| {
      frames
        .iter()
        .fold(0, |sum, frame| crc::crc16(sum, black_box(frame)))
    })
  });
  let mut memory = vec![0u8; bytes as usize + 4096];
  #[cfg(feature = "std")]
  group.bench_function("sink", |b| {
    use mpegoat::io::SinkWriter;
    use std::io::Cursor;

    let options = Options::new(Layer::III);
    b.iter(|| {
      let mut writer = SinkWriter::open(Cursor::new(&mut memory[..]), &options).expect("opened");
      for frame in &frames {
        writer.write_frame(black_box(frame)).expect("a frame");
      }
      black_box(writer.finish().expect("finished").1.len())
    })
  });
  group.bench_function("copy-alone", |b| {
    b.iter(|| {
      let mut at = 0;
      for frame in &frames {
        memory[at..at + frame.len()].copy_from_slice(black_box(frame));
        at += frame.len();
      }
      black_box(at)
    })
  });

  // The head of a tag with a picture of one mebibyte.
  let picture: Vec<u8> = (0..1 << 20)
    .map(|index: u32| (index.wrapping_mul(2_654_435_761) >> 24) as u8)
    .collect();
  let text = [
    TextFrame::new(FrameId::TIT2, "A title"),
    TextFrame::new(FrameId::TPE1, "An artist — ☃"),
  ];
  let pictures = [Picture::new("image/jpeg", &picture)];
  group.throughput(Throughput::Bytes(picture.len() as u64));
  for (name, unsynchronised) in [("head", false), ("head-unsync", true)] {
    let tag = Id3v2::new()
      .with_unsynchronisation(unsynchronised)
      .with_text(&text)
      .with_pictures(&pictures);
    let options = Options::new(Layer::III).with_id3v2(tag);
    group.bench_function(name, |b| {
      b.iter(|| {
        let (_, mut head) = Writer::open(black_box(&options)).expect("opened");
        let mut len = 0;
        while let Some(run) = head.next() {
          len += black_box(run).len();
        }
        len
      })
    });
  }

  // The end of a stream: of a hundred frames, and of all of them.
  for (name, count) in [("finish/100", 100), ("finish/all", frames.len())] {
    let options = Options::new(Layer::III);
    group.throughput(Throughput::Elements(1));
    group.bench_function(name, |b| {
      b.iter_batched(
        || {
          let (mut writer, _) = Writer::open(&options).expect("opened");
          for frame in frames.iter().take(count) {
            writer.frame(frame).expect("a frame");
          }
          writer
        },
        |writer| black_box(writer.finish()),
        BatchSize::LargeInput,
      )
    });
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
