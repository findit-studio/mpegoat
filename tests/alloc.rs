//! The law of the writer's memory: it asks the allocator for none.
//!
//! This file is a test binary of its own, so that it may install an
//! allocator that counts what each thread asks of it.

mod support;

use std::{
  alloc::{GlobalAlloc, Layout, System},
  backtrace::Backtrace,
  cell::{Cell, RefCell},
};

use mpegoat::{
  ChannelMode, Chapter, Encoder, FrameId, Gain, Gapless, Id3v1, Id3v2, Id3v2Version, Layer,
  Options, Picture, PictureType, ReplayGain, Sink, TextFrame, Uncarried, Version, Writer,
};
use support::{filled, header};

thread_local! {
  /// Whether this thread's requests are being counted.
  static WATCHED: Cell<bool> = const { Cell::new(false) };
  /// The requests this thread made while it was watched.
  static ASKED: Cell<u64> = const { Cell::new(0) };
  /// Where the first of them came from.
  static FIRST: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The system's allocator, counting what a watched thread asks of it and
/// keeping where the first request came from.
struct Counting;

impl Counting {
  /// Counts one request for memory.
  fn asked() {
    // `try_with`: a thread's last requests come after its locals are gone.
    if !WATCHED.try_with(Cell::get).unwrap_or(false) {
      return;
    }
    // What follows asks for memory itself, and is not the writer's.
    WATCHED.with(|watched| watched.set(false));
    ASKED.with(|asked| asked.set(asked.get() + 1));
    FIRST.with(|first| {
      let mut first = first.borrow_mut();
      if first.is_none() {
        *first = Some(Backtrace::force_capture().to_string());
      }
    });
    WATCHED.with(|watched| watched.set(true));
  }
}

// SAFETY: every request is handed to the system's allocator unchanged,
// and its answer handed back.
unsafe impl GlobalAlloc for Counting {
  unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
    Self::asked();
    // SAFETY: the caller's contract, handed on.
    unsafe { System.alloc(layout) }
  }

  unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
    // SAFETY: the caller's contract, handed on.
    unsafe { System.dealloc(ptr, layout) }
  }

  unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
    Self::asked();
    // SAFETY: the caller's contract, handed on.
    unsafe { System.alloc_zeroed(layout) }
  }

  unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
    Self::asked();
    // SAFETY: the caller's contract, handed on.
    unsafe { System.realloc(ptr, layout, new_size) }
  }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Runs `work` with this thread watched, and answers what it made, how
/// many requests for memory it made, and where the first came from.
fn watched<R>(work: impl FnOnce() -> R) -> (R, u64, String) {
  ASKED.with(|asked| asked.set(0));
  FIRST.with(|first| first.borrow_mut().take());
  WATCHED.with(|watched| watched.set(true));
  let made = work();
  WATCHED.with(|watched| watched.set(false));
  let first = FIRST
    .with(|first| first.borrow_mut().take())
    .unwrap_or_default();
  (made, ASKED.with(Cell::get), first)
}

/// A sink over the caller's buffer that appends, as a file opened to
/// append does: it seeks wherever it is sent, and writes at its end.
#[cfg(feature = "std")]
#[derive(Debug)]
struct Appending<'a> {
  buffer: &'a mut [u8],
  len: usize,
  at: u64,
}

#[cfg(feature = "std")]
impl std::io::Write for Appending<'_> {
  fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
    let taken = bytes.len().min(self.buffer.len() - self.len);
    self.buffer[self.len..self.len + taken].copy_from_slice(&bytes[..taken]);
    self.len += taken;
    self.at = self.len as u64;
    Ok(taken)
  }

  fn flush(&mut self) -> std::io::Result<()> {
    Ok(())
  }
}

#[cfg(feature = "std")]
impl std::io::Seek for Appending<'_> {
  fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
    self.at = match to {
      std::io::SeekFrom::Start(at) => at,
      std::io::SeekFrom::Current(by) => self.at.checked_add_signed(by).expect("in the sink"),
      std::io::SeekFrom::End(by) => (self.len as u64)
        .checked_add_signed(by)
        .expect("in the sink"),
    };
    Ok(self.at)
  }
}

/// A sink over the caller's buffer that fails every write once it has
/// been sent back: the patch's first byte, at its place. Its error is a
/// kind alone, which asks for no memory.
#[cfg(feature = "std")]
#[derive(Debug)]
struct FailsBack<'a> {
  inner: std::io::Cursor<&'a mut [u8]>,
  sent_back: bool,
}

#[cfg(feature = "std")]
impl std::io::Write for FailsBack<'_> {
  fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
    if self.sent_back {
      return Err(std::io::ErrorKind::Other.into());
    }
    self.inner.write(bytes)
  }

  fn flush(&mut self) -> std::io::Result<()> {
    Ok(())
  }
}

#[cfg(feature = "std")]
impl std::io::Seek for FailsBack<'_> {
  fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
    self.sent_back |= matches!(to, std::io::SeekFrom::Start(_));
    self.inner.seek(to)
  }
}

/// A sink over the caller's buffer that, once sent back to the patch's
/// place, takes its first byte and `keep` bytes more, seven a write, and
/// then fails every write; or, of `keep` past the patch, takes it whole
/// and fails the seek back. Its error is a kind alone.
#[cfg(feature = "std")]
#[derive(Debug)]
struct Tears<'a> {
  inner: std::io::Cursor<&'a mut [u8]>,
  back: bool,
  keep: usize,
}

#[cfg(feature = "std")]
impl std::io::Write for Tears<'_> {
  fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
    if !self.back {
      return self.inner.write(bytes);
    }
    if self.keep == 0 {
      return Err(std::io::ErrorKind::Other.into());
    }
    let took = self
      .inner
      .write(&bytes[..bytes.len().min(7).min(self.keep)])?;
    self.keep -= took;
    Ok(took)
  }

  fn flush(&mut self) -> std::io::Result<()> {
    Ok(())
  }
}

#[cfg(feature = "std")]
impl std::io::Seek for Tears<'_> {
  fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
    if let std::io::SeekFrom::Start(_) = to {
      if self.back {
        return Err(std::io::ErrorKind::Other.into());
      }
      self.back = true;
    }
    self.inner.seek(to)
  }
}

/// A sink over the caller's buffer that another hand writes a byte to, at
/// its end, once `after` bytes are in — the frames, before `finish` — as
/// a second handle to a file does: it then stands a byte past where the
/// stream ends.
#[cfg(feature = "std")]
#[derive(Debug)]
struct Meddled<'a> {
  inner: std::io::Cursor<&'a mut [u8]>,
  after: u64,
}

#[cfg(feature = "std")]
impl std::io::Write for Meddled<'_> {
  fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
    let taken = self.inner.write(bytes)?;
    if self.inner.position() == self.after {
      self.inner.write_all(b"!")?;
    }
    Ok(taken)
  }

  fn flush(&mut self) -> std::io::Result<()> {
    Ok(())
  }
}

#[cfg(feature = "std")]
impl std::io::Seek for Meddled<'_> {
  fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
    self.inner.seek(to)
  }
}

/// A checksum of the bytes a stream yields, so that the law keeps none.
fn fold(sum: u64, bytes: &[u8]) -> u64 {
  bytes.iter().fold(sum, |sum, &byte| {
    (sum ^ byte as u64).wrapping_mul(0x0100_0000_01B3)
  })
}

/// **M1 — the writer allocates nothing: not at open, not for a tag with
/// pictures and chapters, not for a frame, not at the end.** Under an
/// allocator that counts each request made of it, a stream is opened with an ID3v2 tag of either version — text in every encoding, a
/// picture many times the head's buffer, chapters, unsynchronised and not
/// — and an ID3v1 tag; its head is drained; thousands of frames of a
/// variable bit rate are handed in; refusals are met; and it is finished
/// and its patch read. Not one request reaches the allocator — so there
/// is no allocation to fail, on any path, and none that grows with the
/// stream. The adapter over a sink (with `std`), writing the same stream
/// into a buffer of the caller's, asks for none either — nor where
/// `finish` fails: at the tail, of a sink a byte short; at the patch, of
/// a sink another hand wrote a byte to before `finish`, of a sink that
/// appends and of one whose write of the patch's first byte fails; each
/// error handing back the sink and what the stream was — nor where a sink
/// takes part of the patch and fails, or takes it whole and fails the
/// seek back, whose errors hand back no account of the stream.
#[test]
fn m1_the_writer_allocates_nothing() {
  // Everything the stream is made from, before the count starts.
  let picture: Vec<u8> = (0..if cfg!(miri) { 3_000 } else { 40_000u32 })
    .map(|index| (index % 251) as u8 | 0xE0)
    .collect();
  let frames: Vec<Vec<u8>> = (0..if cfg!(miri) { 12 } else { 5_000u64 })
    .map(|index| {
      let rate = 1 + (index % 14) as u32;
      filled(
        header(
          Version::Mpeg1,
          Layer::III,
          rate,
          0,
          index % 3 == 0,
          ChannelMode::JointStereo,
        ),
        index,
      )
    })
    .collect();
  let other = filled(
    header(Version::Mpeg2, Layer::III, 5, 0, false, ChannelMode::Mono),
    9,
  );
  let titles = [
    [TextFrame::new(FrameId::TIT2, "Opening")],
    [TextFrame::new(FrameId::TIT2, "Zwischenspiel — entr’acte ♫")],
  ];
  let chapters = [
    Chapter::new(0, 1000, &titles[0]),
    Chapter::new(1000, 9000, &titles[1]),
  ];
  let text = [
    TextFrame::new(FrameId::TIT2, "No memory"),
    TextFrame::new(FrameId::TPE1, "Motörhead ☃ \u{FFFD}"),
    TextFrame::user("mood", "café \u{FFE0}"),
  ];
  let pictures = [Picture::new("image/jpeg", &picture)
    .with_kind(PictureType::FrontCover)
    .with_description("Front — ÿ")];
  #[cfg(feature = "std")]
  let mut sink = vec![0u8; 64 + 60_000 + frames.iter().map(Vec::len).sum::<usize>() + 2_000];

  for version in [Id3v2Version::V3, Id3v2Version::V4] {
    for unsynchronisation in [false, true] {
      for sink_kind in [Sink::Seekable, Sink::Unseekable] {
        let tag = Id3v2::new()
          .with_version(version)
          .with_unsynchronisation(unsynchronisation)
          .with_text(&text)
          .with_pictures(&pictures)
          .with_chapters(&chapters);
        let options = Options::new(Layer::III)
          .with_sink(sink_kind)
          .with_encoder(Encoder::LAVF_LAME)
          .with_bit_rate(128_000)
          .with_id3v2(tag)
          .with_id3v1(
            Id3v1::new()
              .with_title("No memory")
              .with_artist("Motörhead"),
          );
        let what = format!("{version:?}, unsynchronised: {unsynchronisation}, {sink_kind:?}");

        // The writer itself.
        let ((sum, len, patched), asked, first) = watched(|| {
          let (mut writer, mut head) = Writer::open(&options).expect("opened");
          let mut sum = 0;
          while let Some(run) = head.next() {
            sum = fold(sum, run);
          }
          for frame in &frames {
            let yielded = writer.frame(frame).expect("a frame");
            sum = fold(fold(sum, yielded.reserved()), yielded.frame());
          }
          assert!(writer.frame(&other).is_err());
          assert!(writer.frame(&frames[0][..100]).is_err());
          writer.set_gapless(Gapless::new(576, 1105).expect("in range"));
          writer.set_replay_gain(
            ReplayGain::new().with_track(Gain::from_tenths(-30).expect("in range")),
          );
          let finished = writer.finish();
          sum = fold(sum, finished.tail());
          let patched = finished
            .patch()
            .map(|patch| (patch.offset(), fold(patch.offset(), patch.bytes())));
          // Nothing to report but a sink that cannot seek, the version
          // 2.3 tag that unsynchronisation changed, and what a reader is
          // known to drop of every such stream: the chapters, to mpg123,
          // the ID3v1 tag beside ID3v2 text, to FFmpeg, and the count of
          // frames, to FFmpeg over a pipe.
          let misread = matches!(version, Id3v2Version::V3) && unsynchronisation;
          let dropped = |line: &Uncarried| {
            matches!(
              line,
              Uncarried::Id3v2ChaptersUnread
                | Uncarried::Id3v1Unread
                | Uncarried::FrameCountUnheeded { by_path: false, .. }
            )
          };
          let report = finished.report().uncarried();
          assert!(report.contains(&Uncarried::Id3v1Unread), "{report:?}");
          assert_eq!(
            report.iter().all(dropped),
            sink_kind == Sink::Seekable && !misread,
            "{report:?}"
          );
          (sum, finished.len(), patched)
        });
        assert_eq!(
          asked, 0,
          "{what}: the writer asked for memory, first at\n{first}"
        );
        assert!(sum != 0 && len > picture.len() as u64, "{what}");
        assert_eq!(patched.is_some(), sink_kind == Sink::Seekable, "{what}");

        // The adapter, into the caller's buffer.
        #[cfg(feature = "std")]
        {
          use mpegoat::io::SinkWriter;
          use std::io::Cursor;

          let (written, asked, first) = watched(|| {
            let mut writer = match sink_kind {
              Sink::Seekable => SinkWriter::open(Cursor::new(&mut sink[..]), &options),
              Sink::Unseekable => SinkWriter::open_unseekable(Cursor::new(&mut sink[..]), &options),
            }
            .expect("opened");
            for frame in &frames {
              writer.write_frame(frame).expect("a frame");
            }
            assert!(writer.write_frame(&other).is_err());
            writer.set_gapless(Gapless::new(576, 1105).expect("in range"));
            let (cursor, finished) = writer.finish().expect("finished");
            assert_eq!(cursor.position(), finished.len());
            finished.len()
          });
          assert_eq!(
            asked, 0,
            "{what}: the adapter asked for memory, first at\n{first}"
          );
          assert_eq!(written, len, "{what}");

          // And a sink one byte short fails `finish` at the tail, and the
          // error hands back the sink and what the stream was, by value.
          let (handed, asked, first) = watched(|| {
            let short = Cursor::new(&mut sink[..len as usize - 1]);
            let mut writer = match sink_kind {
              Sink::Seekable => SinkWriter::open(short, &options),
              Sink::Unseekable => SinkWriter::open_unseekable(short, &options),
            }
            .expect("opened");
            for frame in &frames {
              writer.write_frame(frame).expect("a frame");
            }
            writer.set_gapless(Gapless::new(576, 1105).expect("in range"));
            let error = writer.finish().expect_err("a byte short");
            let stage = error.fault().stage();
            let (_, cursor, finished) = error.into_parts();
            (
              stage,
              cursor.position(),
              finished.map(|finished| finished.len()),
            )
          });
          assert_eq!(
            asked, 0,
            "{what}: the adapter's fault asked for memory, first at\n{first}"
          );
          assert_eq!(
            handed,
            (
              mpegoat::io::Stage::Tail,
              len - 1,
              // After the patch, over a sink that seeks, the frame may be
              // torn: no account of the stream.
              (sink_kind == Sink::Unseekable).then_some(len)
            ),
            "{what}"
          );

          // A stream that owes a patch, over a sink another hand wrote a
          // byte to: told of before a byte more, where `finish` finds it
          // standing past the frames' end. Over a sink that appends: told
          // of at the patch's first byte, it takes the tail after the
          // byte. And over one whose write of that byte fails.
          if sink_kind == Sink::Seekable {
            // The frames end before the ID3v1 tag's 128 bytes.
            let end = len - 128;
            let (handed, asked, first) = watched(|| {
              let meddled = Meddled {
                inner: Cursor::new(&mut sink[..]),
                after: end,
              };
              let mut writer = SinkWriter::open(meddled, &options).expect("opened");
              for frame in &frames {
                writer.write_frame(frame).expect("a frame");
              }
              writer.set_gapless(Gapless::new(576, 1105).expect("in range"));
              let error = writer.finish().expect_err("another hand wrote");
              let (stage, moved) = (error.fault().stage(), error.fault().is_moved());
              let (_, meddled, finished) = error.into_parts();
              (
                stage,
                moved,
                meddled.inner.position(),
                finished.map(|finished| finished.len()),
              )
            });
            assert_eq!(
              asked, 0,
              "{what}: the adapter's sink written to by another asked for memory, first \
               at\n{first}"
            );
            assert_eq!(
              handed,
              (mpegoat::io::Stage::Patch, true, end + 1, Some(len)),
              "{what}"
            );

            let (handed, asked, first) = watched(|| {
              let appending = Appending {
                buffer: &mut sink[..],
                len: 0,
                at: 0,
              };
              let mut writer = SinkWriter::open(appending, &options).expect("opened");
              for frame in &frames {
                writer.write_frame(frame).expect("a frame");
              }
              writer.set_gapless(Gapless::new(576, 1105).expect("in range"));
              let error = writer.finish().expect_err("the sink appends");
              let (stage, moved) = (error.fault().stage(), error.fault().is_moved());
              let (_, appending, finished) = error.into_parts();
              (
                stage,
                moved,
                appending.len as u64,
                finished.map(|finished| finished.len()),
              )
            });
            assert_eq!(
              asked, 0,
              "{what}: the adapter's moved sink asked for memory, first at\n{first}"
            );
            assert_eq!(
              handed,
              (mpegoat::io::Stage::Patch, true, len + 1, Some(len)),
              "{what}"
            );

            let (handed, asked, first) = watched(|| {
              let fails = FailsBack {
                inner: Cursor::new(&mut sink[..]),
                sent_back: false,
              };
              let mut writer = SinkWriter::open(fails, &options).expect("opened");
              for frame in &frames {
                writer.write_frame(frame).expect("a frame");
              }
              writer.set_gapless(Gapless::new(576, 1105).expect("in range"));
              let error = writer.finish().expect_err("the patch's write fails");
              let fault = error.fault();
              let (stage, io) = (fault.stage(), fault.io_error().is_some());
              let (_, fails, finished) = error.into_parts();
              (
                stage,
                io,
                fails.inner.position(),
                finished.map(|finished| finished.len()),
              )
            });
            assert_eq!(
              asked, 0,
              "{what}: the adapter's fault at the patch asked for memory, first at\n{first}"
            );
            // The sink stands at the patch's place, where its write failed.
            let at = patched.map(|(at, _)| at).expect("a patch");
            assert_eq!(
              handed,
              (mpegoat::io::Stage::Patch, true, at, Some(len)),
              "{what}"
            );

            // A sink that takes part of the patch and fails — torn — and
            // one that takes it whole and fails the seek back: neither hands
            // back an account of the stream.
            for (keep, torn) in [(1 + 20, true), (usize::MAX, false)] {
              let (handed, asked, first) = watched(|| {
                let tears = Tears {
                  inner: Cursor::new(&mut sink[..]),
                  back: false,
                  keep,
                };
                let mut writer = SinkWriter::open(tears, &options).expect("opened");
                for frame in &frames {
                  writer.write_frame(frame).expect("a frame");
                }
                writer.set_gapless(Gapless::new(576, 1105).expect("in range"));
                let error = writer.finish().expect_err("the sink fails");
                let fault = error.fault();
                let handed = (fault.stage(), fault.is_torn(), error.may_be_torn());
                let (_, _, finished) = error.into_parts();
                (handed, finished.is_none())
              });
              assert_eq!(
                asked, 0,
                "{what}: the adapter's torn patch asked for memory, first at\n{first}"
              );
              assert_eq!(
                handed,
                ((mpegoat::io::Stage::Patch, torn, true), true),
                "{what}, {keep}"
              );
            }
          }
        }
      }
    }
  }

  // The allocator does count: the law is not vacuous.
  let (len, asked, first) = watched(|| vec![0u8; 64].len());
  assert_eq!((len, asked), (64, 1));
  assert!(first.contains("m1_the_writer_allocates_nothing"), "{first}");
}
