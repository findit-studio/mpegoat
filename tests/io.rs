//! The laws of the adapter over a sink: its stream is the writer's, a
//! sink's fault is named and never written over, a refusal writes
//! nothing, the one seek back goes where the stream began, and a sink
//! that did not take the patch there is told of.

#![cfg(feature = "std")]

mod support;

use std::{
  cell::RefCell,
  io::{self, Cursor, Read, Seek, SeekFrom, Write},
  rc::Rc,
};

use mpegoat::{
  ChannelMode, Encoder, Finished, FrameId, FrameRefusal, Gapless, Id3v1, Id3v2, Id3v2Refusal,
  Layer, OpenError, Options, Picture, Sink, TextFrame, Uncarried, Version,
  io::{SinkOpenError, SinkWriter, Stage, WriteError},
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
  let pictures = [Picture::new("image/jpeg", &picture)];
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

/// **A3 — a sink's fault is named by its stage, carries the sink's own
/// error, and is never written over.** A stream with both tags is written
/// once over a sink that keeps every request made of it; then once more
/// for each of those requests, with that one failing. Each time the fault
/// names the stage the request belonged to — asking where the sink
/// stands, the head, a frame, the tail, the patch, the flush — and holds
/// the sink's error; the failing request is the last the sink ever sees,
/// through every later frame and `finish`, which answer that an earlier
/// write failed; and what the sink holds is a prefix of the stream with
/// its Xing frame still as reserved, unless the failure came after the
/// patch was written. The end is the patch, a byte first, then the tail.
#[test]
fn a3_a_sinks_fault_is_named_and_never_written_over() {
  let text = [TextFrame::new(FrameId::TIT2, "A3")];
  let options = Options::new(Layer::III)
    .with_id3v2(Id3v2::new().with_text(&text))
    .with_id3v1(Id3v1::new().with_title("A3"));
  let frames = frames(Layer::III, 6);

  // The stream, unpatched and patched, and the requests it takes.
  let (patched, model) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  let patch = model.patch().expect("a patch");
  let head = patch.offset() as usize;
  let mut reserved = patched.clone();
  reserved[head..head + patch.bytes().len()]
    .copy_from_slice(&support::reserved(patch.bytes(), &frames[0]));

  let sink = Watched::new(usize::MAX, None);
  let (asked, held) = (Rc::clone(&sink.asked), Rc::clone(&sink.held));
  let mut writer = SinkWriter::open(sink, &options).expect("opened");
  for frame in &frames {
    writer.write_frame(frame).expect("a frame");
  }
  writer.finish().expect("finished");
  assert!(*held.borrow() == patched);
  let clean = asked.borrow().clone();

  // The stage each request belongs to, by where the stream's bytes lie:
  // a write between the seek back and the seek to where the frames end is
  // the patch's.
  let end = (patched.len() - model.tail().len()) as u64;
  let mut written = 0;
  let mut back = false;
  let stages: Vec<Stage> = clean
    .iter()
    .enumerate()
    .map(|(index, asked)| match *asked {
      Asked::Seek(_) if index == 0 => Stage::Open,
      Asked::Flush => Stage::Flush,
      Asked::Seek(SeekFrom::Start(at)) => {
        back = at != end;
        Stage::Patch
      }
      Asked::Seek(_) => Stage::Patch,
      Asked::Write(_) if back => Stage::Patch,
      Asked::Write(len) => {
        let at = written;
        written += len;
        match at {
          at if at < head => Stage::Head,
          at if at < patched.len() - model.tail().len() => Stage::Frame,
          at if at < patched.len() => Stage::Tail,
          _ => Stage::Patch,
        }
      }
    })
    .collect();
  for stage in [
    Stage::Open,
    Stage::Head,
    Stage::Frame,
    Stage::Tail,
    Stage::Patch,
    Stage::Flush,
  ] {
    assert!(
      stages.contains(&stage),
      "no request of {stage:?} in {clean:?}"
    );
  }
  // The end: where the sink stands, and the one seek back — there, the
  // patch's first byte, where the sink stands after it, the rest — then
  // to where the frames end again, and the tail.
  assert_eq!(
    clean[clean.len() - 8..],
    [
      Asked::Seek(SeekFrom::Current(0)),
      Asked::Seek(SeekFrom::Start(head as u64)),
      Asked::Write(1),
      Asked::Seek(SeekFrom::Current(0)),
      Asked::Write(patch.bytes().len() - 1),
      Asked::Seek(SeekFrom::Start(end)),
      Asked::Write(model.tail().len()),
      Asked::Flush,
    ]
  );

  for (fails, &stage) in stages.iter().enumerate() {
    let sink = Watched::new(usize::MAX, Some(fails));
    let (asked, held) = (Rc::clone(&sink.asked), Rc::clone(&sink.held));
    let what = format!("request {fails}, of {stage:?}");
    let own = format!("request {fails} fails");

    let fault = match SinkWriter::open(sink, &options) {
      Err(SinkOpenError::Fault(fault)) => fault,
      Err(other) => panic!("{what}: {other}"),
      Ok(mut writer) => {
        let mut fault = None;
        for frame in &frames {
          match (writer.write_frame(frame), &fault) {
            (Ok(()), None) => {}
            (Err(WriteError::Fault(first)), None) => fault = Some(first),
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
        let error = match writer.finish() {
          Ok(_) => panic!("{what}: finished"),
          Err(error) => error,
        };
        // With a fault of `finish`'s own, what the stream was is handed
        // back as `Ok` would have handed it — but after the patch was
        // taken whole, where the sink may not have delivered it: none.
        if fault.is_none() {
          let after_patch = fails >= clean.len() - 3;
          assert_eq!(error.may_be_torn(), after_patch, "{what}");
          assert_eq!(
            error.finished().map(stated),
            (!after_patch).then(|| stated(&model)),
            "{what}"
          );
        }
        let (later, _, _) = error.into_parts();
        match fault {
          Some(fault) => {
            assert_eq!(later.stage(), Stage::Tail, "{what}");
            assert!(later.is_after_failure() && !later.is_moved(), "{what}");
            fault
          }
          None => later,
        }
      }
    };
    assert_eq!(fault.stage(), stage, "{what}");
    assert!(!fault.is_after_failure() && !fault.is_moved(), "{what}");
    assert_eq!(
      fault.io_error().expect("the sink's own").to_string(),
      own,
      "{what}"
    );
    assert!(fault.to_string().contains(&own), "{what}: {fault}");

    // The failing request was the last the sink saw.
    assert_eq!(*asked.borrow(), clean[..=fails], "{what}");
    // And what it holds is the stream as far as it got.
    let held = held.borrow();
    // The last three requests follow the patch: the seek to where the
    // frames end, the tail, and the flush.
    let after_patch = fails >= clean.len() - 3;
    let whole = if after_patch { &patched } else { &reserved };
    assert!(
      held[..] == whole[..held.len()],
      "{what}: a prefix of the stream"
    );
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

/// **A5 — a sink that does not stand where the stream's frames end gets
/// neither the tail nor the patch.** A file is a sink through a shared
/// handle too, and another hand can move it or write to it. `finish`
/// then finds the sink elsewhere than open's place plus the stream's
/// bytes, and answers so
/// ([`SinkFault::is_moved`](mpegoat::io::SinkFault::is_moved)) at the
/// patch's stage, rather than write the ID3v1 tag and the Xing frame
/// wherever they would now fall: the file is byte for byte what it was
/// when `finish` was called — its frame still as reserved.
#[test]
#[cfg_attr(miri, ignore = "a file")]
fn a5_a_moved_sink_is_not_patched() {
  let options = Options::new(Layer::III).with_id3v1(Id3v1::new().with_title("A5"));
  let frames = frames(Layer::III, 10);
  let (patched, model) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  let patch = model.patch().expect("a patch").bytes();
  // The file as `finish` finds it: the reserved frame, and the frames.
  let mut unfinished = patched[..patched.len() - model.tail().len()].to_vec();
  unfinished[..patch.len()].copy_from_slice(&support::reserved(patch, &frames[0]));

  type Meddle = fn(&mut std::fs::File) -> io::Result<()>;
  let hands: [(&str, Meddle, &[u8]); 3] = [
    (
      "moved back",
      |file| file.seek(SeekFrom::Start(100)).map(|_| ()),
      b"",
    ),
    (
      "moved on",
      |file| file.seek(SeekFrom::Current(7)).map(|_| ()),
      b"",
    ),
    (
      "written to",
      |file| file.write_all(b"another hand"),
      b"another hand",
    ),
  ];
  for (what, meddle, more) in hands {
    let file = tempfile::tempfile().expect("a file");
    let mut other = file.try_clone().expect("a second handle");
    let mut writer = SinkWriter::open(&file, &options).expect("opened");
    for frame in &frames {
      writer.write_frame(frame).expect("a frame");
    }
    meddle(&mut other).expect("meddled");
    let error = writer.finish().expect_err("the sink was moved");
    let fault = error.fault();
    assert_eq!(fault.stage(), Stage::Patch, "{what}");
    assert!(fault.is_moved() && !fault.is_after_failure(), "{what}");
    assert!(fault.io_error().is_none(), "{what}");
    assert!(
      fault.to_string().contains("stands at byte"),
      "{what}: {fault}"
    );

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

/// A sink in memory that appends: it seeks wherever it is sent, and
/// writes at its end all the same, as a file opened to append does. It
/// holds at most `room` bytes, where that is stated — a write past them
/// takes what fits, and the next fails, as a full disk does — and fails
/// to flush where `flush_fails`. It counts the flushes asked of it.
#[derive(Debug, Default)]
struct Appending {
  held: Vec<u8>,
  at: u64,
  room: Option<usize>,
  flush_fails: bool,
  flushes: usize,
}

impl Write for Appending {
  fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
    let left = self
      .room
      .map_or(bytes.len(), |room| room.saturating_sub(self.held.len()));
    if left == 0 && !bytes.is_empty() {
      return Err(io::Error::other("the disk is full"));
    }
    let taken = bytes.len().min(left);
    self.held.extend_from_slice(&bytes[..taken]);
    self.at = self.held.len() as u64;
    Ok(taken)
  }

  fn flush(&mut self) -> io::Result<()> {
    self.flushes += 1;
    if self.flush_fails {
      return Err(io::Error::other("flush failed"));
    }
    Ok(())
  }
}

impl Seek for Appending {
  fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
    self.at = match to {
      SeekFrom::Start(at) => at,
      SeekFrom::Current(by) => self.at.checked_add_signed(by).expect("in the sink"),
      SeekFrom::End(by) => (self.held.len() as u64)
        .checked_add_signed(by)
        .expect("in the sink"),
    };
    Ok(self.at)
  }
}

/// **A6 — a sink that takes the seek and writes elsewhere is told of
/// after one byte, and never finished in silence.** A file opened to
/// append seeks wherever it is sent and writes at its end. Opened empty it
/// stands, all the way to the patch, where a file opened to write would.
/// `finish` writes the patch's first byte alone — the byte already there
/// — and asks where the sink stands: one byte on from where the frames
/// end. The sink gets none of the rest of the patch, and the ID3v1 tag
/// after the byte, so the tag still ends the file; the reserved frame
/// stays as it was reserved; and `finish` answers so
/// ([`SinkFault::is_moved`](mpegoat::io::SinkFault::is_moved)) at the
/// patch's stage — rather than `Ok`, and a file whose Xing frame says
/// nothing — and hands back what the stream was, its report whole among
/// it. So for a sink in memory that appends, and for a file.
///
/// Opened as what it is — a sink written to and never back — the same
/// file is a whole stream with no Xing frame, and the report says what
/// that leaves out.
#[test]
fn a6_a_sink_that_appends_is_told_of() {
  let options = Options::new(Layer::III)
    .with_encoder(Encoder::LAVF)
    .with_id3v1(Id3v1::new().with_title("A6"));
  let gapless = Gapless::new(576, 100).expect("a delay and padding");
  let frames = frames(Layer::III, 10);
  let (patched, model) = write(&options, frames.iter().map(Vec::as_slice), |writer| {
    writer.set_gapless(gapless);
  });
  let patch = model.patch().expect("a patch");
  let len = patch.bytes().len();
  let end = patched.len() - model.tail().len();
  // What an appending sink holds once `finish` has answered: the stream
  // with its frame still as reserved, the patch's first byte, and the
  // tail after it.
  let mut appended = patched[..end].to_vec();
  appended[..len].copy_from_slice(&support::reserved(patch.bytes(), &frames[0]));
  appended.push(patch.bytes()[0]);
  appended.extend_from_slice(model.tail());
  assert_eq!(appended.len() as u64, model.len() + 1);

  // Of either sink.
  let moved = |error: (&mpegoat::io::SinkFault, &Finished), what: &str| {
    let (fault, finished) = error;
    assert_eq!(fault.stage(), Stage::Patch, "{what}");
    assert!(fault.is_moved() && !fault.is_after_failure(), "{what}");
    assert!(fault.io_error().is_none(), "{what}");
    // One byte on from the patch's place, and where the sink stood
    // instead: one byte on from where the frames end.
    assert_eq!(
      fault.to_string(),
      format!(
        "Patch: the sink stands at byte {}, and the stream has it at 1",
        end + 1
      ),
      "{what}"
    );
    // The report whole: with the line only `finish` learns of.
    assert_eq!(stated(finished), stated(&model), "{what}");
    assert!(
      finished
        .report()
        .uncarried()
        .contains(&Uncarried::PaddingBelowDecoderDelay { padding: 100 }),
      "{what}"
    );
  };

  let mut sink = Appending::default();
  let mut writer = SinkWriter::open(&mut sink, &options).expect("opened");
  writer.set_gapless(gapless);
  for frame in &frames {
    writer.write_frame(frame).expect("a frame");
  }
  let error = writer.finish().expect_err("the patch went elsewhere");
  moved(
    (error.fault(), error.finished().expect("handed back")),
    "in memory",
  );
  assert!(sink.held == appended);

  // POSIX states it of a file opened with `O_APPEND`: the offset is set
  // to the file's end before each write.
  #[cfg(all(unix, not(miri)))]
  {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("a directory");
    let path = dir.path().join("appended.mp3");
    let open = || {
      std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(&path)
        .expect("a file opened to append")
    };
    let mut writer = SinkWriter::open(open(), &options).expect("opened");
    writer.set_gapless(gapless);
    for frame in &frames {
      writer.write_frame(frame).expect("a frame");
    }
    let error = writer.finish().expect_err("the patch went elsewhere");
    moved(
      (error.fault(), error.finished().expect("handed back")),
      "a file",
    );
    assert!(std::fs::read(&path).expect("read") == appended);

    // Written to and never back: a whole stream, and the loss by name.
    std::fs::remove_file(&path).expect("removed");
    let mut writer = SinkWriter::open_unseekable(open(), &options).expect("opened");
    assert_eq!(
      writer.report().uncarried(),
      [
        Uncarried::FrameCount,
        Uncarried::SeekTable,
        Uncarried::AudioChecksum,
        Uncarried::Encoder
      ]
    );
    for frame in &frames {
      writer.write_frame(frame).expect("a frame");
    }
    let (_, finished) = writer.finish().expect("finished");
    let held = std::fs::read(&path).expect("read");
    assert_eq!(held.len() as u64, finished.len());
    let mut expected = frames.concat();
    expected.extend_from_slice(model.tail());
    assert!(held == expected);
  }
}

/// **A7 — a sink moved before `finish` is handed back, and with it the
/// whole report.** Another handle writes one byte where the stream ends,
/// and `finish` answers the moved sink — and hands back in its error the
/// sink and what the stream was, as `Ok` would have: the report among it,
/// with the line only `finish` learns of (here a padding below the
/// decoder's delay, [`Uncarried::PaddingBelowDecoderDelay`]), the same as
/// that of the stream written over a sink nobody moved. Through the sink
/// handed back, the file is the stream as `finish` found it, and the one
/// byte.
#[test]
#[cfg_attr(miri, ignore = "a file")]
fn a7_a_moved_sinks_report_is_handed_back() {
  let options = Options::new(Layer::III)
    .with_encoder(Encoder::LAVF)
    .with_id3v1(Id3v1::new().with_title("A7"));
  let gapless = Gapless::new(576, 100).expect("a delay and padding");
  let frames = frames(Layer::III, 10);
  let (patched, model) = write(&options, frames.iter().map(Vec::as_slice), |writer| {
    writer.set_gapless(gapless);
  });
  assert!(
    model
      .report()
      .uncarried()
      .contains(&Uncarried::PaddingBelowDecoderDelay { padding: 100 }),
    "{:?}",
    model.report()
  );

  let unfinished = |meddle: bool| {
    let file = tempfile::tempfile().expect("a file");
    let mut other = file.try_clone().expect("a second handle");
    let mut writer = SinkWriter::open(file, &options).expect("opened");
    writer.set_gapless(gapless);
    for frame in &frames {
      writer.write_frame(frame).expect("a frame");
    }
    if meddle {
      other.seek(SeekFrom::End(0)).unwrap();
      other.write_all(b"!").expect("one byte");
    }
    writer
  };
  let (_, finished) = unfinished(false).finish().expect("finished");
  assert_eq!(stated(&finished), stated(&model));

  let error = unfinished(true).finish().expect_err("the sink was moved");
  assert!(error.fault().is_moved(), "{error}");
  let handed = error.finished().expect("handed back");
  assert_eq!(*handed.report(), *finished.report());
  assert_eq!(stated(handed), stated(&finished));
  let (_, mut file, _) = error.into_parts();
  let mut held = Vec::new();
  file.seek(SeekFrom::Start(0)).unwrap();
  file.read_to_end(&mut held).unwrap();
  let mut expected = patched[..patched.len() - model.tail().len()].to_vec();
  let patch = model.patch().expect("a patch").bytes();
  expected[..patch.len()].copy_from_slice(&support::reserved(patch, &frames[0]));
  expected.push(b'!');
  assert!(held == expected);
}

/// **A8 — a sink found to append is the fault `finish` answers, whatever
/// befalls the tail after it.** The sink takes the patch's first byte at
/// its end, so `finish` knows it appends, and writes the tail after the
/// byte. Where that write then fails — at its first byte, or halfway, as
/// a full disk fails — or the flush after it does, `finish` still
/// answers the sink that appends
/// ([`SinkFault::is_moved`](mpegoat::io::SinkFault::is_moved)), at the
/// patch's stage, and not the tail's or the flush's fault: the patch is
/// not written whatever the tail did, and the sink must be opened
/// unseekable to be written whole. The sink holds the stream with its
/// frame as reserved, the stray byte, and what it took of the tail — none,
/// half or all; it is flushed once where it took the tail whole, and not
/// where it failed it; the error hands back what the stream was.
#[test]
fn a8_a_sink_that_appends_is_told_of_whatever_befalls_the_tail() {
  let options = Options::new(Layer::III).with_id3v1(Id3v1::new().with_title("A8"));
  let frames = frames(Layer::III, 10);
  let (patched, model) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  let patch = model.patch().expect("a patch");
  let len = patch.bytes().len();
  let end = patched.len() - model.tail().len();
  let tail = model.tail().len();
  let mut appended = patched[..end].to_vec();
  appended[..len].copy_from_slice(&support::reserved(patch.bytes(), &frames[0]));
  appended.push(patch.bytes()[0]);
  appended.extend_from_slice(model.tail());

  for (what, room, flush_fails, kept) in [
    ("the tail fails", Some(end + 1), false, end + 1),
    (
      "half the tail is taken",
      Some(end + 1 + tail / 2),
      false,
      end + 1 + tail / 2,
    ),
    ("the flush fails", None, true, end + 1 + tail),
  ] {
    let mut sink = Appending {
      room,
      flush_fails,
      ..Appending::default()
    };
    let mut writer = SinkWriter::open(&mut sink, &options).expect("opened");
    for frame in &frames {
      writer.write_frame(frame).expect("a frame");
    }
    let error = writer.finish().expect_err("the patch went elsewhere");
    let fault = error.fault();
    assert_eq!(fault.stage(), Stage::Patch, "{what}");
    assert!(fault.is_moved() && !fault.is_after_failure(), "{what}");
    assert!(fault.io_error().is_none(), "{what}");
    assert_eq!(
      fault.to_string(),
      format!(
        "Patch: the sink stands at byte {}, and the stream has it at 1",
        end + 1
      ),
      "{what}"
    );
    assert_eq!(error.finished().map(stated), Some(stated(&model)), "{what}");
    assert!(sink.held == appended[..kept], "{what}");
    assert_eq!(sink.flushes, usize::from(kept == appended.len()), "{what}");
  }
}

/// A sink in memory that seeks to its start wherever it is sent back to,
/// and writes where it then stands.
#[derive(Debug, Default)]
struct Astray {
  inner: Cursor<Vec<u8>>,
}

impl Write for Astray {
  fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
    self.inner.write(bytes)
  }

  fn flush(&mut self) -> io::Result<()> {
    Ok(())
  }
}

impl Seek for Astray {
  fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
    match to {
      SeekFrom::Start(_) => self.inner.seek(SeekFrom::Start(0)),
      _ => self.inner.seek(to),
    }
  }
}

/// **A9 — a sink that puts the patch's first byte neither at its place
/// nor where the frames end gets nothing more.** Sent back to the patch's
/// place, past an ID3v2 tag, the sink goes to its start instead, and
/// takes the byte there. `finish` asks where it stands — one byte on from
/// its start, neither one on from the patch's place nor from the frames'
/// end — and writes nothing more: none of the rest of the patch, and no
/// tail, for wherever the sink now writes, it does not write where the
/// stream ends. It answers the moved sink
/// ([`SinkFault::is_moved`](mpegoat::io::SinkFault::is_moved)), at the
/// patch's stage, one byte on from the patch's place expected and where
/// the sink stands found; and hands back what the stream was.
#[test]
fn a9_a_sink_that_puts_the_byte_elsewhere_gets_nothing_more() {
  let text = [TextFrame::new(FrameId::TIT2, "A9")];
  let options = Options::new(Layer::III)
    .with_id3v2(Id3v2::new().with_text(&text))
    .with_id3v1(Id3v1::new().with_title("A9"));
  let frames = frames(Layer::III, 10);
  let (patched, model) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  let patch = model.patch().expect("a patch");
  let at = patch.offset() as usize;
  assert!(at > 0, "past the ID3v2 tag");
  let end = patched.len() - model.tail().len();
  // The stream as `finish` found it, and the byte at the sink's start.
  let mut astray = patched[..end].to_vec();
  astray[at..at + patch.bytes().len()]
    .copy_from_slice(&support::reserved(patch.bytes(), &frames[0]));
  astray[0] = patch.bytes()[0];

  let mut sink = Astray::default();
  let mut writer = SinkWriter::open(&mut sink, &options).expect("opened");
  for frame in &frames {
    writer.write_frame(frame).expect("a frame");
  }
  let error = writer.finish().expect_err("the byte went elsewhere");
  let fault = error.fault();
  assert_eq!(fault.stage(), Stage::Patch);
  assert!(fault.is_moved() && !fault.is_after_failure());
  assert!(fault.io_error().is_none());
  assert_eq!(
    fault.to_string(),
    format!(
      "Patch: the sink stands at byte 1, and the stream has it at {}",
      at + 1
    )
  );
  assert_eq!(error.finished().map(stated), Some(stated(&model)));
  assert!(sink.inner.get_ref() == &astray);
}

/// What a [`Tearing`] sink fails after it took the patch whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Then {
  /// The seek back to where the frames end.
  SeekBack,
  /// The tail's write.
  Tail,
  /// The flush.
  Flush,
}

/// A sink in memory that, once sent back to the patch's place, takes the
/// patch's first byte, then of the rest `keep` bytes, at most `most` a
/// write, each write that takes some after one interrupted where
/// `interrupts` — and then fails every write: by an error, or by taking
/// nothing where `zero`. Of `keep` none, it takes the rest whole, and
/// fails what `then` names, where it names one.
#[derive(Debug, Default)]
struct Tearing {
  inner: Cursor<Vec<u8>>,
  back: bool,
  first: bool,
  keep: Option<usize>,
  most: usize,
  interrupts: bool,
  interrupted: bool,
  zero: bool,
  then: Option<Then>,
  patched: bool,
}

impl Write for Tearing {
  fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
    if !self.back {
      return self.inner.write(bytes);
    }
    if !self.first {
      self.first = true;
      return self.inner.write(&bytes[..1]);
    }
    if self.patched {
      if self.then == Some(Then::Tail) {
        return Err(io::Error::other("the tail fails"));
      }
      return self.inner.write(bytes);
    }
    let room = self.keep.unwrap_or(usize::MAX);
    if room == 0 {
      return match self.zero {
        true => Ok(0),
        false => Err(io::Error::other("the patch fails")),
      };
    }
    if self.interrupts && !self.interrupted {
      self.interrupted = true;
      return Err(io::ErrorKind::Interrupted.into());
    }
    self.interrupted = false;
    let took = self
      .inner
      .write(&bytes[..bytes.len().min(self.most).min(room)])?;
    if let Some(keep) = &mut self.keep {
      *keep -= took;
    }
    Ok(took)
  }

  fn flush(&mut self) -> io::Result<()> {
    match self.then {
      Some(Then::Flush) => Err(io::Error::other("the flush fails")),
      _ => Ok(()),
    }
  }
}

impl Seek for Tearing {
  fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
    if let SeekFrom::Start(_) = to {
      if self.back {
        // The seek back to where the frames end: the patch was taken.
        self.patched = true;
        if self.then == Some(Then::SeekBack) {
          return Err(io::Error::other("the seek back fails"));
        }
      }
      self.back = true;
    }
    self.inner.seek(to)
  }
}

/// **A10 — a patch the sink took only part of is told of as torn, and
/// hands back no account of the stream.** The rest of the patch, after
/// its first byte, is written by `Write::write` with the bytes the sink
/// takes counted — of a write that fails it took none — an interrupted
/// write tried again and a write of nothing taken for a sink that takes no
/// more. A sink that takes `K` bytes of the rest and then fails, by an
/// error or by taking nothing, whether it takes them at once or a few at
/// a write, interrupted before each or not: of `K` none, the Xing frame is
/// as reserved, and `finish` answers the sink's error at the patch, with
/// what the stream was, as before; of `K` some — one, the header's last
/// bytes, the tag's, the counts', the table's, the LAME extension's, all
/// but one — the frame is part patch, part reservation, and `finish`
/// answers it torn, naming the bytes taken, with the sink's own error and
/// no account of the stream. The sink holds the stream to the frames'
/// end, no tail, its frame the patch's first `K + 1` bytes and the
/// reservation's after. A sink that takes the rest whole, interrupted,
/// a few bytes a write, is finished. One that takes it whole and then
/// fails the seek back, the tail or the flush answers that fault, with no
/// account of the stream either: it may hold the patch undelivered. Under
/// Miri it takes four counts of bytes — none, one, within the frame count
/// and all but one — in two ways: five bytes a write, interrupted, ending
/// in an error, and seven a write, ending in a write of nothing.
#[test]
fn a10_a_patch_taken_in_part_is_told_of_as_torn() {
  let text = [TextFrame::new(FrameId::TIT2, "A10")];
  let options = Options::new(Layer::III)
    .with_id3v2(Id3v2::new().with_text(&text))
    .with_id3v1(Id3v1::new().with_title("A10"));
  let frames = frames(Layer::III, 10);
  let (patched, model) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  let patch = model.patch().expect("a patch");
  let (at, bytes) = (patch.offset() as usize, patch.bytes());
  let end = patched.len() - model.tail().len();
  let reserved = support::reserved(bytes, &frames[0]);
  let rest = bytes.len() - 1;
  let mut cut = patched[..end].to_vec();
  cut[at..at + bytes.len()].copy_from_slice(&reserved);

  // `finish`'s own answer, as large as it is for the reason `finish`
  // allows it: it hands back what the stream was by value.
  #[allow(clippy::result_large_err)]
  let finish = |sink: Tearing| {
    let mut writer = SinkWriter::open(sink, &options).expect("opened");
    for frame in &frames {
      writer.write_frame(frame).expect("a frame");
    }
    writer.finish()
  };

  // The tag's place in the frame: after the header and side information.
  let tag = 4 + 32;
  // Under Miri, of the bytes taken: none, one, within the frame count and
  // all but one; and two ways of writing them, which between them take
  // the loop through an error, an interrupted write and a write of
  // nothing.
  let keeps: &[usize] = if cfg!(miri) {
    &[0, 1, tag + 10, rest - 1]
  } else {
    &[
      0,
      1,
      2,
      3,
      tag - 1,
      tag + 2,
      tag + 6,
      tag + 10,
      tag + 60,
      tag + 130,
      tag + 150,
      rest - 1,
    ]
  };
  let ways: &[(usize, bool, bool)] = if cfg!(miri) {
    &[(5, true, false), (7, false, true)]
  } else {
    &[
      (usize::MAX, false, false),
      (5, true, false),
      (7, false, true),
      (usize::MAX, true, true),
    ]
  };
  for &keep in keeps {
    for &(most, interrupts, zero) in ways {
      let what = format!("{keep} of {rest}, {most} a write, interrupted {interrupts}, zero {zero}");
      let error = finish(Tearing {
        keep: Some(keep),
        most,
        interrupts,
        zero,
        ..Tearing::default()
      })
      .expect_err("the sink fails the patch");
      let fault = error.fault();
      assert_eq!(fault.stage(), Stage::Patch, "{what}");
      assert!(!fault.is_moved() && !fault.is_after_failure(), "{what}");
      let kind = if zero {
        io::ErrorKind::WriteZero
      } else {
        io::ErrorKind::Other
      };
      assert_eq!(fault.io_error().map(io::Error::kind), Some(kind), "{what}");
      assert_eq!(fault.is_torn(), keep > 0, "{what}");
      assert_eq!(error.may_be_torn(), keep > 0, "{what}");
      assert_eq!(
        error.finished().map(stated),
        (keep == 0).then(|| stated(&model)),
        "{what}"
      );
      if keep > 0 {
        assert!(
          fault.to_string().starts_with(&format!(
            "Patch: the sink took {keep} of the {rest} bytes of the patch after its first, and \
               failed: "
          )),
          "{what}: {fault}"
        );
      }
      let (_, sink, _) = error.into_parts();
      let mut torn = cut.clone();
      torn[at..at + 1 + keep].copy_from_slice(&bytes[..1 + keep]);
      assert!(*sink.inner.get_ref() == torn, "{what}");
    }
  }

  // The rest taken whole, interrupted, a few bytes a write.
  let (sink, finished) = finish(Tearing {
    most: 3,
    interrupts: true,
    ..Tearing::default()
  })
  .expect("finished");
  assert!(*sink.inner.get_ref() == patched);
  assert_eq!(stated(&finished), stated(&model));

  // And then the seek back, the tail or the flush failing.
  for (then, stage) in [
    (Then::SeekBack, Stage::Patch),
    (Then::Tail, Stage::Tail),
    (Then::Flush, Stage::Flush),
  ] {
    let error = finish(Tearing {
      most: usize::MAX,
      then: Some(then),
      ..Tearing::default()
    })
    .expect_err("the sink fails after the patch");
    let fault = error.fault();
    assert_eq!(fault.stage(), stage, "{then:?}");
    assert!(!fault.is_torn() && fault.io_error().is_some(), "{then:?}");
    assert!(
      error.may_be_torn() && error.finished().is_none(),
      "{then:?}"
    );
  }
}
