//! The laws of the adapter over a sink: its stream is the writer's, a
//! sink's fault names its stage, carries the account of the stream and is
//! never written over, a refusal writes nothing, and the patch goes where
//! the stream began, or the stream is not delivered.

#![cfg(feature = "std")]

mod support;

use std::{
  cell::RefCell,
  io::{self, Cursor, Read, Seek, SeekFrom, Write},
  rc::Rc,
};

use mpegoat::{
  BitRateKind, ChannelMode, Encoder, Finished, FrameId, FrameRefusal, Gapless, Id3v1, Id3v2,
  Id3v2Refusal, Layer, OpenError, Options, Picture, Sink, TextFrame, Uncarried, Version, Writer,
  io::{SinkFault, SinkOpenError, SinkWriter, Stage, WriteError},
};
use support::{Parsed, filled, header, write};

/// The frames of a stream of layer `layer`: a variable bit rate, and
/// padding on some.
fn frames(layer: Layer, count: u64) -> Vec<Vec<u8>> {
  (0..count)
    .map(|index| {
      // 96 to 320 kbit/s in layer III, to 384 in layer II: rates every
      // layer allows two channels (ISO/IEC 11172-3 2.4.2.3).
      let rate = 6 + (index % 9) as u32;
      filled(
        header(
          Version::Mpeg1,
          layer,
          rate,
          0,
          index % 4 == 1,
          ChannelMode::Stereo,
        ),
        index,
      )
    })
    .collect()
}

/// What a finished stream was, as far as two can be compared.
fn stated(finished: &Finished) -> impl PartialEq + core::fmt::Debug + use<> {
  (
    finished.len(),
    finished.frames(),
    finished.samples(),
    finished.header(),
    *finished.report(),
    finished.tail().to_vec(),
    finished
      .patch()
      .map(|patch| (patch.offset(), patch.bytes().to_vec())),
  )
}

/// One thing asked of a sink.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
  Write(usize),
  Seek(SeekFrom),
  Flush,
}

/// A sink in memory that keeps what was asked of it, takes at most
/// `most` bytes a write, and fails the request numbered `fails`. What it
/// kept outlives it: a sink is dropped with its fault.
#[derive(Debug)]
struct Watched {
  inner: Cursor<Vec<u8>>,
  asked: Rc<RefCell<Vec<Asked>>>,
  held: Rc<RefCell<Vec<u8>>>,
  most: usize,
  fails: Option<usize>,
}

impl Watched {
  fn new(most: usize, fails: Option<usize>) -> Self {
    Self {
      inner: Cursor::new(Vec::new()),
      asked: Rc::default(),
      held: Rc::default(),
      most,
      fails,
    }
  }

  /// Keeps one request, and fails it if it is the one to fail.
  fn ask(&mut self, asked: Asked) -> io::Result<()> {
    let mut all = self.asked.borrow_mut();
    all.push(asked);
    if self.fails == Some(all.len() - 1) {
      return Err(io::Error::other(format!("request {} fails", all.len() - 1)));
    }
    Ok(())
  }
}

impl Write for Watched {
  fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
    self.ask(Asked::Write(bytes.len()))?;
    let taken = self.inner.write(&bytes[..bytes.len().min(self.most)])?;
    self.held.borrow_mut().clone_from(self.inner.get_ref());
    Ok(taken)
  }

  fn flush(&mut self) -> io::Result<()> {
    self.ask(Asked::Flush)
  }
}

impl Seek for Watched {
  fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
    self.ask(Asked::Seek(to))?;
    self.inner.seek(to)
  }
}

/// **A1 — over a sink that seeks, the adapter's stream is the writer's,
/// from wherever the sink stood.** The same options and frames, through
/// the adapter over a cursor that already holds bytes and stands past
/// them, over a borrowed cursor, over a sink that takes seven bytes a
/// write, and over a file: what lay before is untouched; what follows is
/// byte for byte the stream the writer's three steps make, patch applied;
/// the sink is handed back standing at the stream's end; and the finished
/// stream states the same. So with tags and without, for layer III and
/// for a layer that has no Xing frame, and with the options saying the
/// sink does not seek.
#[test]
fn a1_the_adapters_stream_is_the_writers() {
  let picture = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3, 4, 5, 6, 7, 8, 9];
  let text = [TextFrame::new(FrameId::TIT2, "A1")];
  let pictures = [Picture::new(&picture)];
  let tagged = Options::new(Layer::III)
    .with_encoder(Encoder::LAVF)
    .with_id3v2(Id3v2::new().with_text(&text).with_pictures(&pictures))
    .with_id3v1(Id3v1::new().with_title("A1"));
  for (what, options, layer) in [
    ("layer III", Options::new(Layer::III), Layer::III),
    ("layer III, tagged", tagged, Layer::III),
    (
      "layer III, said not to seek",
      tagged.with_sink(Sink::Unseekable),
      Layer::III,
    ),
    ("layer II", Options::new(Layer::II), Layer::II),
    ("layer I", Options::new(Layer::I), Layer::I),
  ] {
    let frames = frames(layer, if cfg!(miri) { 12 } else { 300 });
    let gapless = Gapless::new(576, 900).unwrap();
    let (expected, model) = write(&options, frames.iter().map(Vec::as_slice), |writer| {
      writer.set_gapless(gapless);
    });
    assert_eq!(
      model.patch().is_some(),
      layer == Layer::III && options.sink() == Sink::Seekable,
      "{what}"
    );

    // Over a cursor that holds bytes already, and stands past them.
    let before = b"what lay in the sink before the stream".to_vec();
    let mut cursor = Cursor::new(before.clone());
    cursor.seek(SeekFrom::End(0)).unwrap();
    let mut writer = SinkWriter::open(cursor, &options).expect("opened");
    for frame in &frames {
      writer.write_frame(frame).expect("a frame");
    }
    assert_eq!(writer.writer().frames(), frames.len() as u64);
    assert_eq!(
      writer.get_ref().position(),
      before.len() as u64 + writer.writer().len()
    );
    writer.set_gapless(gapless);
    let (cursor, finished) = writer.finish().expect("finished");
    assert_eq!(
      cursor.position(),
      (before.len() + expected.len()) as u64,
      "{what}"
    );
    let held = cursor.into_inner();
    assert_eq!(held[..before.len()], before[..], "{what}: what lay before");
    assert!(held[before.len()..] == expected[..], "{what}: the stream");
    assert_eq!(stated(&finished), stated(&model), "{what}");

    // Over a borrowed sink, and one that takes seven bytes a write.
    let mut cursor = Cursor::new(Vec::new());
    let mut writer = SinkWriter::open(&mut cursor, &options).expect("opened");
    for frame in &frames {
      writer.write_frame(frame).expect("a frame");
    }
    writer.set_gapless(gapless);
    writer.finish().expect("finished");
    assert!(cursor.get_ref() == &expected, "{what}: a borrowed sink");

    let sink = Watched::new(7, None);
    let held = Rc::clone(&sink.held);
    let mut writer = SinkWriter::open(sink, &options).expect("opened");
    for frame in &frames {
      writer.write_frame(frame).expect("a frame");
    }
    writer.set_gapless(gapless);
    writer.finish().expect("finished");
    assert!(*held.borrow() == expected, "{what}: seven bytes a write");

    // Over a file.
    if !cfg!(miri) {
      let mut file = tempfile::tempfile().expect("a file");
      file.write_all(&before).unwrap();
      let mut writer = SinkWriter::open(file, &options).expect("opened");
      for frame in &frames {
        writer.write_frame(frame).expect("a frame");
      }
      writer.set_gapless(gapless);
      let (mut file, _) = writer.finish().expect("finished");
      assert_eq!(
        file.stream_position().unwrap(),
        (before.len() + expected.len()) as u64
      );
      let mut held = Vec::new();
      file.seek(SeekFrom::Start(0)).unwrap();
      file.read_to_end(&mut held).unwrap();
      assert_eq!(
        held[..before.len()],
        before[..],
        "{what}: what lay before, in a file"
      );
      assert!(
        held[before.len()..] == expected[..],
        "{what}: the stream, in a file"
      );
    }
  }
}

/// **A2 — over a sink that is only written to, the stream has no Xing
/// frame, whatever the options say, and its loss is reported from open.**
/// The sink here is a `Vec<u8>`, which cannot seek — the adapter asks a
/// sink only for `Write`. The bytes are those the writer makes for
/// [`Sink::Unseekable`]: the tags and the frames, each written once and
/// never returned to; and the report names the count, the seek table and
/// the checksum at open, and the encoder and the gapless figures at the
/// end — after the ID3v1 title, which FFmpeg reads none of beside the
/// ID3v2 one, known at open whatever the sink.
#[test]
fn a2_a_sink_that_does_not_seek_gets_no_xing_frame() {
  let text = [TextFrame::new(FrameId::TIT2, "A2")];
  let options = Options::new(Layer::III)
    .with_encoder(Encoder::LAVF)
    .with_id3v2(Id3v2::new().with_text(&text))
    .with_id3v1(Id3v1::new().with_title("A2"));
  assert_eq!(options.sink(), Sink::Seekable);
  let frames = frames(Layer::III, 40);
  let gapless = Gapless::new(576, 900).unwrap();
  let (expected, model) = write(
    &options.with_sink(Sink::Unseekable),
    frames.iter().map(Vec::as_slice),
    |writer| writer.set_gapless(gapless),
  );

  let mut writer = SinkWriter::open_unseekable(Vec::new(), &options).expect("opened");
  assert_eq!(
    writer.report().uncarried(),
    [
      Uncarried::Id3v1Unread,
      Uncarried::FrameCount,
      Uncarried::SeekTable,
      Uncarried::AudioChecksum,
      Uncarried::Encoder
    ]
  );
  for frame in &frames {
    writer.write_frame(frame).expect("a frame");
    // Never returned to: the sink only grows, by the frame.
    assert_eq!(writer.get_ref().len() as u64, writer.writer().len());
  }
  writer.set_gapless(gapless);
  let (sink, finished) = writer.finish().expect("finished");
  assert!(sink == expected);
  assert!(finished.patch().is_none());
  assert_eq!(stated(&finished), stated(&model));
  assert_eq!(
    finished.report().uncarried(),
    [
      Uncarried::Id3v1Unread,
      Uncarried::FrameCount,
      Uncarried::SeekTable,
      Uncarried::AudioChecksum,
      Uncarried::Encoder,
      // Of frames of more than one bit rate, whose kind nobody stated.
      Uncarried::BitRateKind {
        read: BitRateKind::Constant
      },
      Uncarried::Gapless {
        delay: 576,
        padding: 900
      },
    ]
  );
  let parsed = Parsed::read(&sink);
  assert!(parsed.xing().is_none());
  assert_eq!(parsed.frames.len(), frames.len());
}

/// **A3 — a sink's fault names its stage, carries the sink's own error and
/// the account of the stream, and is never written over.** A stream with
/// both tags is written once over a sink that keeps every request made of
/// it, and takes a write whole, or at most 100 bytes of it; then once more
/// for each of those requests, with that one failing. `finish` asks where
/// the sink stands, seeks to the patch's place, writes the patch, asks
/// where the sink stands, seeks to where the frames end, writes the tail,
/// and flushes. Each time the fault names the stage the request belonged
/// to — asking where the sink stands at open, the head, a frame, before the
/// patch, the patch, after it, the tail, the flush — and holds the sink's
/// error; the failing request is the last the sink ever sees, through every
/// later frame and `finish`, which answer that an earlier write failed, at
/// the frame, where the stream stopped; and the sink holds what it took
/// before that request: up to the patch, the stream with its Xing frame as
/// reserved. `finish` hands over the frame's error with that answer: a
/// caller that keeps `finish`'s alone knows what failed. Its error hands
/// back the account of the stream the
/// writer meant to write, always — of every frame handed in, its report
/// among it, with the line only `finish` learns of — whatever the sink
/// holds.
#[test]
fn a3_a_sinks_fault_names_its_stage_and_is_never_written_over() {
  let text = [TextFrame::new(FrameId::TIT2, "A3")];
  let options = Options::new(Layer::III)
    .with_encoder(Encoder::LAVF)
    .with_id3v2(Id3v2::new().with_text(&text))
    .with_id3v1(Id3v1::new().with_title("A3"));
  let gapless = Gapless::new(576, 100).expect("a delay and padding");
  let frames = frames(Layer::III, 6);
  // The stream of each count of the frames.
  let models: Vec<(Vec<u8>, Finished)> = (0..=frames.len())
    .map(|taken| {
      let taken = frames[..taken].iter().map(Vec::as_slice);
      write(&options, taken, |writer| writer.set_gapless(gapless))
    })
    .collect();

  // The stream, unpatched and patched.
  let (patched, whole) = models.last().expect("the whole stream");
  let line = Uncarried::PaddingBelowDecoderDelay { padding: 100 };
  assert!(whole.report().uncarried().contains(&line));
  let patch = whole.patch().expect("a patch");
  let (head, bytes) = (patch.offset() as usize, patch.bytes());
  let end = patched.len() - whole.tail().len();
  let mut unfinished = patched[..end].to_vec();
  unfinished[head..head + bytes.len()].copy_from_slice(&support::reserved(bytes, &frames[0]));

  // Under Miri, the sink that takes a write whole alone.
  let mosts: &[usize] = if cfg!(miri) {
    &[usize::MAX]
  } else {
    &[usize::MAX, 100]
  };
  for &most in mosts {
    let sink = Watched::new(most, None);
    let (asked, held) = (Rc::clone(&sink.asked), Rc::clone(&sink.held));
    let mut writer = SinkWriter::open(sink, &options).expect("opened");
    for frame in &frames {
      writer.write_frame(frame).expect("a frame");
    }
    writer.set_gapless(gapless);
    let finishes = asked.borrow().len();
    writer.finish().expect("finished");
    assert!(*held.borrow() == *patched);
    let clean = asked.borrow().clone();

    // Each request: its stage, and what the sink holds before it. Before
    // `finish`, where the sink stands and then writes alone, the head's
    // and the frames', by where they lie.
    let mut steps: Vec<(Stage, Asked, Vec<u8>)> = Vec::new();
    let mut at = 0;
    for &asked in &clean[..finishes] {
      let (stage, taken) = match asked {
        Asked::Seek(SeekFrom::Current(0)) if steps.is_empty() => (Stage::Open, 0),
        Asked::Write(len) if at < head => (Stage::Head, len.min(most)),
        Asked::Write(len) => (Stage::Frame, len.min(most)),
        other => panic!("{other:?} before `finish`"),
      };
      steps.push((stage, asked, unfinished[..at].to_vec()));
      at += taken;
    }
    assert_eq!(at, end);
    // `finish`'s.
    let mut now = unfinished.clone();
    for to in [SeekFrom::Current(0), SeekFrom::Start(head as u64)] {
      steps.push((Stage::BeforePatch, Asked::Seek(to), now.clone()));
    }
    for taken in (0..bytes.len()).step_by(most) {
      now[head..head + taken].copy_from_slice(&bytes[..taken]);
      steps.push((Stage::Patch, Asked::Write(bytes.len() - taken), now.clone()));
    }
    now[head..head + bytes.len()].copy_from_slice(bytes);
    for to in [SeekFrom::Current(0), SeekFrom::Start(end as u64)] {
      steps.push((Stage::AfterPatch, Asked::Seek(to), now.clone()));
    }
    for taken in (0..whole.tail().len()).step_by(most) {
      let left = Asked::Write(whole.tail().len() - taken);
      steps.push((Stage::Tail, left, patched[..end + taken].to_vec()));
    }
    steps.push((Stage::Flush, Asked::Flush, patched.clone()));
    let asked: Vec<Asked> = steps.iter().map(|step| step.1).collect();
    assert_eq!(clean, asked, "{most} a write");
    for stage in [Stage::Open, Stage::Head, Stage::Frame] {
      assert!(steps.iter().any(|step| step.0 == stage), "{stage:?}");
    }

    for (fails, (stage, _, before)) in steps.iter().enumerate() {
      let sink = Watched::new(most, Some(fails));
      let (asked, held) = (Rc::clone(&sink.asked), Rc::clone(&sink.held));
      let what = format!("{most} a write, request {fails}, of {stage:?}");
      let own = format!("request {fails} fails");

      let fault = match SinkWriter::open(sink, &options) {
        Err(SinkOpenError::Fault(fault)) => fault,
        Err(other) => panic!("{what}: {other}"),
        Ok(mut writer) => {
          let mut fault = None;
          // The frames the writer took: to the one whose write failed.
          let mut taken = 0;
          for frame in &frames {
            match (writer.write_frame(frame), &fault) {
              (Ok(()), None) => taken += 1,
              (Err(WriteError::Fault(first)), None) => {
                taken += 1;
                fault = Some(first);
              }
              // Every frame after the fault: nothing is written over it.
              (Err(WriteError::Fault(later)), Some(_)) => {
                assert_eq!(later.stage(), Stage::Frame, "{what}");
                assert!(
                  later.is_after_failure() && later.io_error().is_none(),
                  "{what}"
                );
              }
              (other, _) => panic!("{what}: {other:?}"),
            }
          }
          writer.set_gapless(gapless);
          let error = match writer.finish() {
            Ok(_) => panic!("{what}: finished"),
            Err(error) => error,
          };
          // The account of the stream the writer meant to write, whatever
          // failed, and by value the same.
          assert_eq!(stated(error.finished()), stated(&models[taken].1), "{what}");
          let (later, sink, finished) = error.into_parts();
          assert_eq!(stated(&finished), stated(&models[taken].1), "{what}");
          assert!(Rc::ptr_eq(&sink.held, &held), "{what}");
          match fault {
            Some(fault) => {
              assert_eq!(later.stage(), Stage::Frame, "{what}");
              assert!(later.is_after_failure() && !later.is_moved(), "{what}");
              let kept = later.io_error().expect("the first write's error");
              assert_eq!(kept.kind(), io::ErrorKind::Other, "{what}");
              assert_eq!(kept.to_string(), own, "{what}");
              assert!(later.to_string().contains(&own), "{what}: {later}");
              fault
            }
            None => {
              assert_eq!(taken, frames.len(), "{what}");
              later
            }
          }
        }
      };
      assert_eq!(fault.stage(), *stage, "{what}");
      assert!(!fault.is_after_failure() && !fault.is_moved(), "{what}");
      assert_eq!(
        fault.io_error().expect("the sink's own").to_string(),
        own,
        "{what}"
      );
      assert!(fault.to_string().contains(&own), "{what}: {fault}");

      // The failing request was the last the sink saw, and the sink holds
      // what it took before it.
      assert_eq!(*asked.borrow(), clean[..=fails], "{what}");
      assert!(*held.borrow() == *before, "{what}: what the sink holds");
    }
  }
}

/// **A4 — a refusal writes nothing, and is no fault.** Options that are
/// refused leave the sink unasked — not even where it stands. A frame
/// that is refused reaches the sink with no request at all, and the next
/// frame is written as if the refused one had never been offered: the
/// stream is that of the frames taken.
#[test]
fn a4_a_refusal_writes_nothing() {
  let bad = [TextFrame::new(FrameId::new(*b"tit2"), "A4")];
  let refused = Options::new(Layer::III).with_id3v2(Id3v2::new().with_text(&bad));
  for open in [SinkWriter::open, SinkWriter::open_unseekable] {
    let sink = Watched::new(usize::MAX, None);
    let asked = Rc::clone(&sink.asked);
    match open(sink, &refused) {
      Err(SinkOpenError::Refused(OpenError::Id3v2(Id3v2Refusal::FrameId { at }))) => {
        assert_eq!(at, mpegoat::Place::Text(0));
      }
      other => panic!("{:?}", other.map(|_| ())),
    }
    assert!(
      asked.borrow().is_empty(),
      "a refusal asked the sink: {:?}",
      asked.borrow()
    );
  }

  let options = Options::new(Layer::III);
  let frames = frames(Layer::III, 8);
  let other = filled(
    header(Version::Mpeg2, Layer::III, 5, 0, false, ChannelMode::Mono),
    1,
  );
  let layer2 = filled(
    header(Version::Mpeg1, Layer::II, 5, 0, false, ChannelMode::Stereo),
    1,
  );
  let (expected, _) = write(&options, frames.iter().map(Vec::as_slice), |_| {});

  let sink = Watched::new(usize::MAX, None);
  let (asked, held) = (Rc::clone(&sink.asked), Rc::clone(&sink.held));
  let mut writer = SinkWriter::open(sink, &options).expect("opened");
  for (index, frame) in frames.iter().enumerate() {
    let before = asked.borrow().len();
    for (refused, what) in [
      (&frame[..frame.len() - 1], "a frame short of its length"),
      (&frame[..2], "no header"),
      (&layer2[..], "another layer"),
      (&[0u8; 417][..], "no sync"),
    ] {
      match writer.write_frame(refused) {
        Err(WriteError::Refused(_)) => {}
        other => panic!("{what}: {other:?}"),
      }
    }
    if index > 0 {
      match writer.write_frame(&other) {
        Err(WriteError::Refused(FrameRefusal::Stream { .. })) => {}
        other => panic!("another stream's frame: {other:?}"),
      }
    }
    assert_eq!(asked.borrow().len(), before, "a refusal asked the sink");
    writer.write_frame(frame).expect("the next frame is taken");
  }
  let (_, finished) = writer.finish().expect("finished");
  assert_eq!(finished.frames(), frames.len() as u64);
  assert!(*held.borrow() == expected);
}

/// **A5 — a sink that does not stand where the frames end when `finish`
/// asks is not written to.** [`SinkWriter::open`] requires that nothing but
/// the writer moves the sink until `finish`; a handle that shares the
/// sink's place breaks that. Where it did so before `finish`, `finish`
/// finds the sink elsewhere than open's place plus the stream's bytes, and
/// answers so
/// ([`SinkFault::is_moved`](mpegoat::io::SinkFault::is_moved)) before the
/// patch: the file is byte for byte what it was when `finish` was called,
/// its Xing frame as reserved and no tail, and the error hands back the
/// account of the stream the writer meant to write.
#[test]
#[cfg_attr(miri, ignore = "a file")]
fn a5_a_moved_sink_is_not_written_to() {
  let options = Options::new(Layer::III).with_id3v1(Id3v1::new().with_title("A5"));
  let frames = frames(Layer::III, 10);
  let (patched, model) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  let patch = model.patch().expect("a patch").bytes();
  // The file as `finish` finds it: the reserved frame, and the frames.
  let mut unfinished = patched[..patched.len() - model.tail().len()].to_vec();
  unfinished[..patch.len()].copy_from_slice(&support::reserved(patch, &frames[0]));
  let end = unfinished.len() as u64;

  type Meddle = fn(&mut std::fs::File) -> io::Result<()>;
  let hands: [(&str, Meddle, &[u8], u64); 3] = [
    (
      "moved back",
      |file| file.seek(SeekFrom::Start(100)).map(|_| ()),
      b"",
      100,
    ),
    (
      "moved on",
      |file| file.seek(SeekFrom::Current(7)).map(|_| ()),
      b"",
      end + 7,
    ),
    (
      "written to",
      |file| file.write_all(b"another hand"),
      b"another hand",
      end + 12,
    ),
  ];
  for (what, meddle, more, found) in hands {
    let file = tempfile::tempfile().expect("a file");
    let mut other = file.try_clone().expect("a second handle");
    let mut writer = SinkWriter::open(&file, &options).expect("opened");
    for frame in &frames {
      writer.write_frame(frame).expect("a frame");
    }
    meddle(&mut other).expect("meddled");
    let error = writer.finish().expect_err("the sink was moved");
    let fault = error.fault();
    assert_eq!(fault.stage(), Stage::BeforePatch, "{what}");
    assert!(fault.is_moved() && !fault.is_after_failure(), "{what}");
    assert!(fault.io_error().is_none(), "{what}");
    assert_eq!(
      fault.to_string(),
      format!("BeforePatch: the sink stands at byte {found}, and the stream has it at {end}"),
      "{what}"
    );
    assert_eq!(stated(error.finished()), stated(&model), "{what}");

    let mut held = Vec::new();
    other.seek(SeekFrom::Start(0)).unwrap();
    other.read_to_end(&mut held).unwrap();
    assert!(
      held[..unfinished.len()] == unfinished[..],
      "{what}: the stream"
    );
    assert_eq!(&held[unfinished.len()..], more, "{what}: what follows it");
  }

  // Unmoved, the same file is finished and patched.
  let file = tempfile::tempfile().expect("a file");
  let mut other = file.try_clone().expect("a second handle");
  let mut writer = SinkWriter::open(&file, &options).expect("opened");
  for frame in &frames {
    writer.write_frame(frame).expect("a frame");
  }
  writer.finish().expect("finished");
  let mut held = Vec::new();
  other.seek(SeekFrom::Start(0)).unwrap();
  other.read_to_end(&mut held).unwrap();
  assert!(held == patched);
}

/// Where an [`Elsewhere`] sink goes, sent to a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goes {
  /// There, and writes at its end all the same, as a file opened to append
  /// does.
  Appends,
  /// To its start.
  ToItsStart,
}

/// A sink in memory that does not write where it was sent.
#[derive(Debug)]
struct Elsewhere {
  inner: Cursor<Vec<u8>>,
  goes: Goes,
}

impl Write for Elsewhere {
  fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
    if self.goes == Goes::Appends {
      self.inner.seek(SeekFrom::End(0))?;
    }
    self.inner.write(bytes)
  }

  fn flush(&mut self) -> io::Result<()> {
    Ok(())
  }
}

impl Seek for Elsewhere {
  fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
    self.inner.seek(match (to, self.goes) {
      (SeekFrom::Start(_), Goes::ToItsStart) => SeekFrom::Start(0),
      _ => to,
    })
  }
}

/// **A6 — a sink that does not write where it was sent is an error, a file
/// opened to append among them, and gets no tail.** Such a file seeks
/// wherever it is sent and writes at its end, so the patch lands after the
/// frames. `finish` asks where the sink stands after the patch, finds it
/// elsewhere than where the patch ends, and answers so
/// ([`SinkFault::is_moved`](mpegoat::io::SinkFault::is_moved)), after the
/// patch: the sink is written nothing more, and the error hands back the
/// account of the stream the writer meant to write. So for a sink in memory
/// that appends, one that goes to its start wherever it is sent, and a file
/// opened to append, empty or holding bytes already.
///
/// Opened as what it is — a sink written to and never back — the same file
/// is a whole stream with no Xing frame, and the report says what that
/// leaves out.
#[test]
fn a6_a_sink_that_writes_elsewhere_is_an_error() {
  let text = [TextFrame::new(FrameId::TIT2, "A6")];
  let options = Options::new(Layer::III)
    .with_encoder(Encoder::LAVF)
    .with_id3v2(Id3v2::new().with_text(&text))
    .with_id3v1(Id3v1::new().with_title("A6"));
  let frames = frames(Layer::III, 10);
  let (patched, model) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  let patch = model.patch().expect("a patch");
  let (at, bytes) = (patch.offset() as usize, patch.bytes());
  let end = patched.len() - model.tail().len();
  // The stream as `finish` found it: its frame as reserved, and no tail.
  let mut unfinished = patched[..end].to_vec();
  unfinished[at..at + bytes.len()].copy_from_slice(&support::reserved(bytes, &frames[0]));

  // Of every sink, opened `before` bytes in, and standing at `found` after
  // the patch.
  let judged = |fault: &SinkFault, finished: &Finished, before: usize, found: usize, what: &str| {
    assert_eq!(fault.stage(), Stage::AfterPatch, "{what}");
    assert!(fault.is_moved() && !fault.is_after_failure(), "{what}");
    assert!(fault.io_error().is_none(), "{what}");
    assert_eq!(
      fault.to_string(),
      format!(
        "AfterPatch: the sink stands at byte {found}, and the stream has it at {}",
        before + at + bytes.len()
      ),
      "{what}"
    );
    assert_eq!(stated(finished), stated(&model), "{what}");
  };

  for goes in [Goes::Appends, Goes::ToItsStart] {
    let mut sink = Elsewhere {
      inner: Cursor::new(Vec::new()),
      goes,
    };
    let mut writer = SinkWriter::open(&mut sink, &options).expect("opened");
    for frame in &frames {
      writer.write_frame(frame).expect("a frame");
    }
    let error = writer.finish().expect_err("the patch went elsewhere");
    let (found, held) = match goes {
      Goes::Appends => (end + bytes.len(), [&unfinished[..], bytes].concat()),
      Goes::ToItsStart => (bytes.len(), [bytes, &unfinished[bytes.len()..]].concat()),
    };
    judged(
      error.fault(),
      error.finished(),
      0,
      found,
      &format!("{goes:?}"),
    );
    drop(error);
    assert!(*sink.inner.get_ref() == held, "{goes:?}");
  }

  // POSIX states it of a file opened with `O_APPEND`: the offset is set
  // to the file's end before each write.
  #[cfg(all(unix, not(miri)))]
  for before in [&b""[..], b"what lay in the file before the stream"] {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("a directory");
    let path = dir.path().join("appended.mp3");
    let open = || {
      std::fs::write(&path, before).expect("the file");
      let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .expect("a file opened to append");
      file.seek(SeekFrom::End(0)).expect("to its end");
      file
    };
    let mut writer = SinkWriter::open(open(), &options).expect("opened");
    for frame in &frames {
      writer.write_frame(frame).expect("a frame");
    }
    let error = writer.finish().expect_err("the patch went elsewhere");
    let what = format!("a file of {} bytes", before.len());
    let found = before.len() + end + bytes.len();
    judged(error.fault(), error.finished(), before.len(), found, &what);
    let held = std::fs::read(&path).expect("read");
    assert!(held == [before, &unfinished[..], bytes].concat(), "{what}");

    // Written to and never back: a whole stream, and the loss by name.
    let mut writer = SinkWriter::open_unseekable(open(), &options).expect("opened");
    assert_eq!(
      writer.report().uncarried(),
      [
        Uncarried::Id3v1Unread,
        Uncarried::FrameCount,
        Uncarried::SeekTable,
        Uncarried::AudioChecksum,
        Uncarried::Encoder
      ],
      "{what}"
    );
    for frame in &frames {
      writer.write_frame(frame).expect("a frame");
    }
    let (_, finished) = writer.finish().expect("finished");
    let held = std::fs::read(&path).expect("read");
    let audio = frames.concat();
    let expected = [before, &patched[..at], &audio[..], model.tail()].concat();
    assert!(held == expected, "{what}");
    assert_eq!(finished.len() as usize, held.len() - before.len(), "{what}");
  }
}

/// A sink in memory that holds bytes from `from` on, and keeps the place
/// and the length of every write before it.
#[derive(Debug)]
struct Far {
  from: u64,
  inner: Cursor<Vec<u8>>,
  at: u64,
  before: Vec<(u64, usize)>,
}

impl Write for Far {
  fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
    match self.at.checked_sub(self.from) {
      Some(at) => {
        self.inner.set_position(at);
        self.inner.write_all(bytes)?;
      }
      None => self.before.push((self.at, bytes.len())),
    }
    self.at += bytes.len() as u64;
    Ok(bytes.len())
  }

  fn flush(&mut self) -> io::Result<()> {
    Ok(())
  }
}

impl Seek for Far {
  fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
    self.at = match to {
      SeekFrom::Start(at) => at,
      SeekFrom::Current(by) => self.at.checked_add_signed(by).expect("in the sink"),
      SeekFrom::End(_) => unreachable!("the adapter asks nothing of the sink's end"),
    };
    Ok(self.at)
  }
}

/// **A7 — the patch's place, and the end it is left for, are absolute and
/// of 64 bits.** A stream opened 100 bytes past 2³² in a larger file —
/// behind an ID3v2 tag, so that the patch's place is past where the stream
/// began — is finished as anywhere: its Xing frame is patched there, the
/// ID3v1 tag ends it, and the sink stands after it. Nothing is written
/// below: neither at the places' low 32 bits, 100 bytes into the file, nor
/// anywhere. So for a sink in memory that keeps each write before the
/// stream's, and for a sparse file, of which the first mebibyte is read.
#[test]
fn a7_a_stream_past_four_gibibytes_is_patched_where_it_lies() {
  const FROM: u64 = (1 << 32) + 100;
  let text = [TextFrame::new(FrameId::TIT2, "A7")];
  let options = Options::new(Layer::III)
    .with_id3v2(Id3v2::new().with_text(&text))
    .with_id3v1(Id3v1::new().with_title("A7"));
  let frames = frames(Layer::III, 10);
  let (expected, model) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  let patch = model.patch().expect("a patch");
  assert!(patch.offset() > 0, "past the ID3v2 tag");
  assert!(FROM + patch.offset() > u64::from(u32::MAX));

  let mut sink = Far {
    from: FROM,
    inner: Cursor::new(Vec::new()),
    at: FROM,
    before: Vec::new(),
  };
  let mut writer = SinkWriter::open(&mut sink, &options).expect("opened");
  for frame in &frames {
    writer.write_frame(frame).expect("a frame");
  }
  let (_, finished) = writer.finish().expect("finished");
  assert_eq!(stated(&finished), stated(&model));
  assert_eq!(sink.before, [], "a write before the stream's place");
  assert!(*sink.inner.get_ref() == expected, "in memory");
  assert_eq!(sink.at, FROM + expected.len() as u64, "in memory");

  // A file of a hole four gibibytes long, which Unix's file systems keep
  // as one.
  #[cfg(all(unix, not(miri)))]
  {
    let mut file = tempfile::tempfile_in(env!("CARGO_TARGET_TMPDIR")).expect("a file");
    file.seek(SeekFrom::Start(FROM)).unwrap();
    let mut writer = SinkWriter::open(file, &options).expect("opened");
    for frame in &frames {
      writer.write_frame(frame).expect("a frame");
    }
    let (mut file, _) = writer.finish().expect("finished");
    let end = FROM + expected.len() as u64;
    assert_eq!(file.stream_position().unwrap(), end, "a file");
    assert_eq!(file.metadata().unwrap().len(), end, "a file");
    let mut held = Vec::new();
    file.seek(SeekFrom::Start(FROM)).unwrap();
    file.read_to_end(&mut held).unwrap();
    assert!(held == expected, "a file: the stream");
    let mut low = vec![0xFF; 1 << 20];
    file.seek(SeekFrom::Start(0)).unwrap();
    file.read_exact(&mut low).unwrap();
    assert!(low.iter().all(|&byte| byte == 0), "a file: its first bytes");
  }
}

/// **A8 — the stream is the [`Finished::len`] bytes from where the sink
/// stood at open, and the sink is handed back standing at its end; what the
/// sink held past it stays.** A sink that held two older recordings is
/// written a shorter stream, from its start and from its middle: what lay
/// before the stream and what lay past its end are as they were, and cut
/// where the stream ends the sink holds the stream and nothing after it,
/// byte for byte as over an empty one. So with an ID3v1 tag at the end and
/// without, with a Xing frame and over a sink only written to; for a sink in
/// memory, and for a file opened to be updated, which a caller cuts
/// (`File::set_len`) at that end.
#[test]
fn a8_a_stream_ends_where_the_account_says_and_the_caller_cuts_there() {
  let text = [TextFrame::new(FrameId::TIT2, "A8")];
  let plain = Options::new(Layer::III);
  let tagged = plain
    .with_id3v2(Id3v2::new().with_text(&text))
    .with_id3v1(Id3v1::new().with_title("A8"));
  let frames = frames(Layer::III, 8);
  // Two recordings of 21 frames, one after the other.
  let older = [
    self::frames(Layer::III, 21).concat(),
    self::frames(Layer::III, 21).concat(),
  ]
  .concat();

  for (what, options) in [("plain", plain), ("tagged", tagged)] {
    for from in [0, 1000] {
      for seeks in [true, false] {
        let what = format!("{what}, from {from}, seeks {seeks}");
        let made = match seeks {
          true => options,
          false => options.with_sink(Sink::Unseekable),
        };
        let (stream, _) = write(&made, frames.iter().map(Vec::as_slice), |_| {});
        assert!(from + stream.len() < older.len(), "{what}: a longer sink");

        let mut sink = Cursor::new(older.clone());
        sink.seek(SeekFrom::Start(from as u64)).unwrap();
        let mut writer = match seeks {
          true => SinkWriter::open(sink, &options),
          false => SinkWriter::open_unseekable(sink, &options),
        }
        .expect("opened");
        for frame in &frames {
          writer.write_frame(frame).expect("a frame");
        }
        let (sink, finished) = writer.finish().expect("finished");
        assert_eq!(finished.len(), stream.len() as u64, "{what}");
        let end = from + stream.len();
        assert_eq!(sink.position(), end as u64, "{what}: where it stands");
        let mut held = sink.into_inner();
        assert_eq!(held.len(), older.len(), "{what}: nothing is cut");
        assert!(held[..from] == older[..from], "{what}: what lay before");
        assert!(held[from..end] == stream[..], "{what}: the stream");
        assert!(held[end..] == older[end..], "{what}: what lay past it");
        held.truncate(from + finished.len() as usize);
        assert!(held[from..] == stream[..], "{what}: cut");
      }
    }
  }

  // A file opened to be updated, and cut where it stands.
  #[cfg(not(miri))]
  {
    let (stream, _) = write(&tagged, frames.iter().map(Vec::as_slice), |_| {});
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("a directory");
    let path = dir.path().join("updated.mp3");
    std::fs::write(&path, &older).expect("the older recordings");
    let file = std::fs::OpenOptions::new()
      .write(true)
      .open(&path)
      .expect("a file opened to be updated");
    let mut writer = SinkWriter::open(file, &tagged).expect("opened");
    for frame in &frames {
      writer.write_frame(frame).expect("a frame");
    }
    let (file, finished) = writer.finish().expect("finished");
    assert_eq!(std::fs::metadata(&path).unwrap().len(), older.len() as u64);
    file.set_len(finished.len()).expect("cut");
    assert!(std::fs::read(&path).expect("read") == stream, "a file, cut");
  }
}

/// A sink that takes the head and then answers every write with one error,
/// or takes nothing of it.
#[derive(Debug)]
struct Full {
  error: Option<fn() -> io::Error>,
  head: usize,
  taken: usize,
}

impl Write for Full {
  fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
    if self.taken >= self.head {
      return self.error.map_or(Ok(0), |error| Err(error()));
    }
    self.taken += bytes.len();
    Ok(bytes.len())
  }

  fn flush(&mut self) -> io::Result<()> {
    unreachable!("nothing is asked of a sink that failed")
  }
}

/// **A9 — `finish` hands over the error of the write that failed, and where
/// it did.** A sink fails the first frame: with a code of the operating
/// system's (28, a full disk on Unix), with a kind of error and no more,
/// with an error of its own, or by taking none of the bytes. `write_frame`
/// answers that error. `finish` — at once, and after two more frames that
/// answer only that an earlier write failed — answers at the same stage,
/// the frame's, that an earlier write failed, and holds an error of the
/// same code, the same kind and the same text, with the sink and the
/// account of the one frame: a caller that keeps that error alone tells a
/// full disk from a device that went away.
#[test]
fn a9_finish_hands_over_the_error_of_the_write_that_failed() {
  type Case = (
    &'static str,
    Option<fn() -> io::Error>,
    io::ErrorKind,
    Option<i32>,
  );
  // An error that writes its text in two parts, the first a kind's own.
  #[derive(Debug)]
  struct Parts;
  impl std::fmt::Display for Parts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
      write!(f, "{}", io::ErrorKind::StorageFull)?;
      f.write_str(", and more")
    }
  }
  impl std::error::Error for Parts {}
  let cases: [Case; 7] = [
    (
      "a code",
      Some(|| io::Error::from_raw_os_error(28)),
      io::Error::from_raw_os_error(28).kind(),
      Some(28),
    ),
    (
      "a kind",
      Some(|| io::ErrorKind::StorageFull.into()),
      io::ErrorKind::StorageFull,
      None,
    ),
    (
      "its own",
      Some(|| io::Error::new(io::ErrorKind::ConnectionReset, "the bucket is gone")),
      io::ErrorKind::ConnectionReset,
      None,
    ),
    // A kind's own words and more, and their start alone.
    (
      "more than a kind",
      Some(|| io::Error::other(format!("{}, and more", io::ErrorKind::Other))),
      io::ErrorKind::Other,
      None,
    ),
    (
      "more than a kind, in parts",
      Some(|| io::Error::new(io::ErrorKind::StorageFull, Parts)),
      io::ErrorKind::StorageFull,
      None,
    ),
    (
      "less than a kind",
      Some(|| io::Error::new(io::ErrorKind::StorageFull, "no")),
      io::ErrorKind::StorageFull,
      None,
    ),
    ("no byte taken", None, io::ErrorKind::WriteZero, None),
  ];
  let text = [TextFrame::new(FrameId::TIT2, "A9")];
  let options = Options::new(Layer::III).with_id3v2(Id3v2::new().with_text(&text));
  let frames = frames(Layer::III, 3);
  let (whole, model) = write(
    &options.with_sink(Sink::Unseekable),
    [&frames[0][..]],
    |_| {},
  );
  let head = whole.len() - frames[0].len();

  for (what, error, kind, code) in cases {
    for more in [0, 2] {
      let sink = Full {
        error,
        head,
        taken: 0,
      };
      let mut writer = SinkWriter::open_unseekable(sink, &options).expect("opened");
      let first = match writer.write_frame(&frames[0]) {
        Err(WriteError::Fault(fault)) => fault,
        other => panic!("{what}: {other:?}"),
      };
      assert!(!first.is_after_failure(), "{what}");
      for frame in &frames[1..][..more] {
        match writer.write_frame(frame) {
          Err(WriteError::Fault(later)) => {
            assert!(later.is_after_failure(), "{what}");
            assert!(later.io_error().is_none(), "{what}");
          }
          other => panic!("{what}: {other:?}"),
        }
      }
      let error = writer.finish().expect_err("the sink is full");
      assert_eq!(stated(error.finished()), stated(&model), "{what}");
      let (last, sink, _) = error.into_parts();
      assert_eq!(sink.taken, head, "{what}");
      assert_eq!((first.stage(), last.stage()), (Stage::Frame, Stage::Frame));
      assert!(last.is_after_failure() && !last.is_moved(), "{what}");
      let first = first.io_error().expect("the sink's own");
      let last = last.io_error().expect("the sink's own, again");
      for (which, error) in [("first", first), ("last", last)] {
        assert_eq!(error.kind(), kind, "{what}, {which}");
        assert_eq!(error.raw_os_error(), code, "{what}, {which}");
      }
      assert_eq!(first.to_string(), last.to_string(), "{what}");
    }
  }
}

/// **A10 — a cut and a join stated to the adapter are the writer's, and
/// what is stated before them stays.** Layer III frames of 128 kbit/s, the
/// first's audio 100 bytes before it, stated a cut, and the fourth a join
/// of a padding of 1000 and a delay of 576 ([`SinkWriter::splice`]), the
/// delay and padding of the stream, 576 and 1000, and a replay gain stated
/// before the first frame: over a sink that seeks and one said not to,
/// the stream and the report are the writer's of the same frames and
/// seams, stated so after the last frame — the Xing frame's delay and gain
/// the ones stated, and of the sound from 1105 to 8745, the cut's first
/// frame and the 1056 after it, 1103 samples, and the 1576 at the join.
#[test]
fn a10_a_cut_and_a_join_stated_to_the_adapter_are_the_writers() {
  use mpegoat::{Gain, ReplayGain, Seam};

  let coded = header(
    Version::Mpeg1,
    Layer::III,
    9,
    0,
    false,
    ChannelMode::JointStereo,
  );
  // A frame whose audio starts `back` bytes before it.
  let frame = |back: u16| {
    let mut frame = filled(coded, u64::from(back) + 1);
    let field = back << 7 | u16::from_be_bytes([frame[4], frame[5]]) & 0x7F;
    frame[4..6].copy_from_slice(&field.to_be_bytes());
    frame
  };
  let mut frames = vec![(Some(Seam::NONE), frame(100))];
  frames.extend([(None, frame(0)), (None, frame(0))]);
  frames.push((Some(Seam::new(1000, 576)), frame(0)));
  frames.extend(vec![(None, frame(0)); 4]);
  let gapless = Gapless::new(576, 1000).unwrap();
  let gain = ReplayGain::new().with_track(Gain::from_tenths(-65).unwrap());
  let seekable = Options::new(Layer::III).with_encoder(Encoder::LAVF);
  for options in [seekable, seekable.with_sink(Sink::Unseekable)] {
    let what = format!("{:?}", options.sink());
    let (mut writer, mut head) = Writer::open(&options).unwrap();
    let mut expected = Vec::new();
    while let Some(run) = head.next() {
      expected.extend_from_slice(run);
    }
    for (seam, frame) in &frames {
      if let Some(seam) = seam {
        writer.splice(*seam);
      }
      for slice in writer.frame(frame).unwrap().slices() {
        expected.extend_from_slice(slice);
      }
    }
    writer.set_gapless(gapless);
    writer.set_replay_gain(gain);
    let model = writer.finish();
    expected.extend_from_slice(model.tail());
    if let Some(patch) = model.patch() {
      let at = patch.offset() as usize;
      expected[at..at + patch.bytes().len()].copy_from_slice(patch.bytes());
    }
    let lines = model.report().uncarried();
    assert!(
      lines.contains(&Uncarried::CutHistory { samples: 1103 })
        && lines.contains(&Uncarried::JoinTrim { samples: 1576 }),
      "{what}: {lines:?}"
    );
    if options.sink() == Sink::Seekable {
      let xing = Parsed::read(&expected).xing().expect("a Xing frame");
      assert_eq!((xing.delay, xing.padding), (576, 1000), "{what}");
    }

    let mut adapter = SinkWriter::open(Cursor::new(Vec::new()), &options).unwrap();
    adapter.set_gapless(gapless);
    adapter.set_replay_gain(gain);
    for (seam, frame) in &frames {
      if let Some(seam) = seam {
        adapter.splice(*seam);
      }
      adapter.write_frame(frame).unwrap();
    }
    let (sink, finished) = adapter.finish().unwrap();
    assert!(sink.get_ref() == &expected, "{what}: the stream");
    assert_eq!(finished.report().uncarried(), lines, "{what}");
    assert_eq!(stated(&finished), stated(&model), "{what}");
  }
}
