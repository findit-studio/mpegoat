//! The I/O adapter: a [`Writer`] over a [`std::io::Write`].
//!
//! [`SinkWriter`] is the writer's three steps with the writing done: it
//! writes the head at open, each frame as it is handed in, and at
//! [`SinkWriter::finish`] the tail and — over a sink that seeks — the one
//! patch, at its place, before it hands the sink back. It holds no buffer
//! of its own, and decides nothing the [`Writer`] does not.
//!
//! | opened by | over | the Xing frame |
//! |---|---|---|
//! | [`SinkWriter::open`] | a sink that seeks: a file | reserved, and patched at `finish`, as the options say |
//! | [`SinkWriter::open_unseekable`] | any sink: a pipe, a socket | not written, whatever the options say ([`Sink::Unseekable`]) |
//!
//! # The end of a stream
//!
//! A stream is written from wherever the sink stands at open, and is the
//! [`Finished::len`] bytes from there: `finish` hands the sink back
//! standing at its end. **What a sink held past that end stays there**, and
//! a file of it is the stream and an older recording's audio, which readers
//! read on into. Nothing here cuts a sink: the caller opens an empty one
//! (`File::create`), cuts it there (`File::set_len`), or hands on those
//! bytes of it. **Cut there, a file is the stream alone only where the
//! stream began at zero.** What stood before one begun further in stays,
//! and a reader of the file starts at that: hand on the stream's bytes.
//!
//! Over a sink that seeks, a stream of a Xing frame reserved ends so:
//!
//! 1. `finish` asks where the sink stands: where the frames end, or it
//!    writes nothing ([`SinkFault::is_moved`]);
//! 2. it seeks to the patch's place — where the stream began, plus
//!    [`Patch::offset`](crate::Patch::offset) — and writes the patch whole;
//! 3. it asks again: one patch on from that place, or it writes nothing
//!    more;
//! 4. it seeks back to where the frames end, writes the tail, and flushes.
//!
//! Of a stream that owes no patch, it writes the tail where the sink stands
//! and flushes.
//!
//! **A file opened to append is an error where a patch is owed.** It seeks
//! wherever it is sent and writes at its end, so the patch lands after the
//! frames, the second question finds it there, and the stream is not
//! delivered. Open such a sink with [`SinkWriter::open_unseekable`]: it is
//! written to, and never back.
//!
//! # A fault
//!
//! A sink's failure is a [`SinkFault`], and a stream with a fault is not
//! delivered, wherever it happened. The fault names where ([`Stage`]):
//! before the patch, while writing it, after it, the tail, the flush, or —
//! before `finish` — asking where the sink stands at open, the head, a
//! frame. Nothing is written over what a failed write left: every later
//! frame and `finish` answer a fault again
//! ([`SinkFault::is_after_failure`]), and `finish`'s hands over the failed
//! write's error, at its stage: a caller that keeps that fault alone knows
//! what failed.
//!
//! A fault of `finish`'s is a [`FinishError`], which hands back the sink
//! and the account of the stream — the report whole, the lines only
//! `finish` learns of among it — always, and by value: nothing is allocated
//! for it. **The account is of the stream the writer meant to write, never
//! of what the sink holds:** a sink may hold what it took undelivered, as a
//! `BufWriter` does until it is flushed or seeks, and no fault tells how
//! much of it landed. What is left on the sink is to be thrown away.
//!
//! A frame the writer refuses ([`FrameRefusal`]) is no fault: nothing of it
//! was written, and the next may be handed in.

use std::io::{self, Seek, SeekFrom, Write};

use crate::{
  report::Report,
  seam::Seam,
  writer::{Finished, FrameRefusal, OpenError, Options, Sink, Writer},
  xing::{Gapless, ReplayGain},
};

/// Where a sink's fault happened, in the order a stream is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Stage {
  /// Asking the sink where it stands, at open.
  Open,
  /// Writing the head: the ID3v2 tag.
  Head,
  /// Writing a frame, or the reserved Xing frame before the first.
  Frame,
  /// Before the patch: asking whether the sink stands where the frames end,
  /// and seeking to the patch's place. No byte of `finish`'s is written.
  BeforePatch,
  /// Writing the patch.
  Patch,
  /// After the patch: asking whether the sink stands at its end, and seeking
  /// back to where the frames end. No byte of the tail is written.
  AfterPatch,
  /// Writing the tail: the ID3v1 tag.
  Tail,
  /// Flushing the sink.
  Flush,
}

/// A sink's fault: where, and what. The stream is not delivered.
#[derive(Debug, thiserror::Error)]
#[error("{stage:?}: {cause}")]
pub struct SinkFault {
  stage: Stage,
  #[source]
  cause: FaultCause,
}

/// What a [`SinkFault`] was.
#[derive(Debug, thiserror::Error)]
enum FaultCause {
  /// The sink's own account.
  #[error(transparent)]
  Io(io::Error),
  /// An earlier write failed, and nothing is written over what it left:
  /// to a later frame.
  #[error("an earlier write failed, and the stream ends where it did")]
  Failed,
  /// The same, to `finish`: with that write's error.
  #[error("an earlier write failed, and the stream ends where it did: {0}")]
  Earlier(#[source] io::Error),
  /// The sink does not stand where the writer left it: where the frames
  /// end, before the patch, or where the patch ends, after it.
  #[error("the sink stands at byte {found}, and the stream has it at {expected}")]
  Moved { expected: u64, found: u64 },
}

impl SinkFault {
  const fn io(stage: Stage, error: io::Error) -> Self {
    Self {
      stage,
      cause: FaultCause::Io(error),
    }
  }

  /// Where it happened.
  pub const fn stage(&self) -> Stage {
    self.stage
  }

  /// The sink's own error, where the fault is one — and, of a fault
  /// [`SinkWriter::finish`] answers after an earlier write failed
  /// ([`is_after_failure`](Self::is_after_failure)), that write's.
  ///
  /// An [`io::Error`] cannot be had twice, and
  /// [`write_frame`](SinkWriter::write_frame) handed the sink's to its
  /// caller: `finish`'s is of the same kind, the same code of the operating
  /// system's and the same text. One a sink made of an error of its own
  /// (`io::Error::new`) is that in the first alone, and the text of one
  /// that has its own is the only memory the adapter asks for.
  pub const fn io_error(&self) -> Option<&io::Error> {
    match &self.cause {
      FaultCause::Io(error) | FaultCause::Earlier(error) => Some(error),
      _ => None,
    }
  }

  /// Whether this is the answer to a call made after an earlier write
  /// failed: the frame's stage, where the stream stopped. `finish`'s holds
  /// that write's error ([`io_error`](Self::io_error)).
  pub const fn is_after_failure(&self) -> bool {
    matches!(self.cause, FaultCause::Failed | FaultCause::Earlier(_))
  }

  /// Whether `finish` found the sink elsewhere than where it left it:
  /// before the patch, not where the frames end
  /// ([`Stage::BeforePatch`]); after it, not where the patch ends
  /// ([`Stage::AfterPatch`]) — a file opened to append, or a sink that did
  /// not go where it was sent. [`SinkWriter::open`] states what a sink must
  /// keep to.
  pub const fn is_moved(&self) -> bool {
    matches!(self.cause, FaultCause::Moved { .. })
  }
}

/// Why a stream was not opened over a sink. The sink is dropped.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SinkOpenError {
  /// The options were refused: nothing was written.
  #[error(transparent)]
  Refused(#[from] OpenError),
  /// The sink failed: some of the head may be written.
  #[error(transparent)]
  Fault(#[from] SinkFault),
}

/// Why a frame was not written.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum WriteError {
  /// The frame was refused: nothing of it was written, the stream is as
  /// it was, and the next frame may be handed in.
  #[error(transparent)]
  Refused(#[from] FrameRefusal),
  /// The sink failed: the stream is cut where the failure left it.
  #[error(transparent)]
  Fault(#[from] SinkFault),
}

/// Why [`SinkWriter::finish`] did not deliver the stream: the sink's fault,
/// and with it the sink and the account of the stream, handed back by value
/// as `Ok` hands them.
///
/// The account is of the stream the writer meant to write — its report, the
/// lines only `finish` learns of among it — and never of what the sink
/// holds ([`self`](crate::io#a-fault)).
pub struct FinishError<W> {
  fault: SinkFault,
  sink: W,
  finished: Finished,
}

impl<W> FinishError<W> {
  /// The sink's fault: what failed, and at which stage.
  pub const fn fault(&self) -> &SinkFault {
    &self.fault
  }

  /// The stream the writer meant to write: its report, its tail and its
  /// patch, as `Ok` would have handed them. It says nothing of what the
  /// sink holds.
  pub const fn finished(&self) -> &Finished {
    &self.finished
  }

  /// The sink.
  pub const fn get_ref(&self) -> &W {
    &self.sink
  }

  /// The fault, the sink, and the stream the writer meant to write
  /// ([`finished`](Self::finished)).
  pub fn into_parts(self) -> (SinkFault, W, Finished) {
    (self.fault, self.sink, self.finished)
  }
}

impl<W> core::fmt::Debug for FinishError<W> {
  fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
    f.debug_struct("FinishError")
      .field("fault", &self.fault)
      .field("finished", &self.finished)
      .finish_non_exhaustive()
  }
}

impl<W> core::fmt::Display for FinishError<W> {
  fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
    core::fmt::Display::fmt(&self.fault, f)
  }
}

impl<W> std::error::Error for FinishError<W> {
  fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
    std::error::Error::source(&self.fault)
  }
}

/// A [`Writer`] over a sink (see [the module](self)).
pub struct SinkWriter<W> {
  sink: W,
  writer: Writer,
  /// How the sink seeks: of a sink opened as one that does.
  seek: Option<fn(&mut W, SeekFrom) -> io::Result<u64>>,
  /// Where the sink stood at open.
  start: u64,
  /// The write that failed, where one did: its error again
  /// ([`SinkFault::io_error`]).
  failed: Option<io::Error>,
}

impl<W> core::fmt::Debug for SinkWriter<W> {
  fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
    f.debug_struct("SinkWriter")
      .field("writer", &self.writer)
      .field("seeks", &self.seek.is_some())
      .field("start", &self.start)
      .field("failed", &self.failed)
      .finish_non_exhaustive()
  }
}

impl<W: Write + Seek> SinkWriter<W> {
  /// Opens a stream over a sink that seeks, from where the sink stands,
  /// and writes its head.
  ///
  /// **The stream is the [`Finished::len`] bytes from here, and what the
  /// sink held past them stays.** A sink that held something longer — a
  /// file opened to be updated, not emptied — is the caller's to cut where
  /// the stream ends (`File::set_len`), which is where
  /// [`finish`](Self::finish) leaves it standing, or to hand on no further
  /// than that: a reader of the whole reads on into what is left. What the
  /// sink held before here stays as well, and a reader of the whole starts
  /// at that: of a stream not begun at zero, hand on its bytes alone.
  ///
  /// **From here to [`finish`](Self::finish), nothing but the writer may
  /// move the sink's position.** A handle that shares it — a file's cloned
  /// or duplicated handle (`File::try_clone`, `dup`), another `&File` —
  /// breaks that by a seek, a read or a write. `finish` asks the sink twice
  /// where it stands, and answers a fault where the answer is not the
  /// stream's ([`SinkFault::is_moved`]): that may catch such a handle, and
  /// is no promise to. One that moves the sink between the answer and the
  /// write after it, or moves it and puts it back, is not seen, and the
  /// stream's bytes then land where it sent them.
  ///
  /// The sink must write where it was sent. A file opened to append
  /// (`OpenOptions::append`) does not, and a stream that owes a patch
  /// cannot be finished over it: open it with
  /// [`open_unseekable`](Self::open_unseekable).
  ///
  /// The options are judged whole first, and a refusal writes nothing
  /// ([`SinkOpenError::Refused`]). `sink` is dropped with a refusal or a
  /// fault.
  pub fn open(mut sink: W, options: &Options<'_>) -> Result<Self, SinkOpenError> {
    // Judged before the sink is so much as asked where it stands.
    let (writer, head) = Writer::open(options)?;
    let start = sink
      .stream_position()
      .map_err(|error| SinkFault::io(Stage::Open, error))?;
    Self::begin(sink, writer, head, Some(W::seek), start)
  }
}

impl<W: Write> SinkWriter<W> {
  /// Opens a stream over a sink that is only written to, and writes its
  /// head. No Xing frame is written, whatever the options say of the
  /// sink, and the report says what that leaves out.
  ///
  /// The options are judged whole first, and a refusal writes nothing
  /// ([`SinkOpenError::Refused`]). `sink` is dropped with a refusal or a
  /// fault.
  pub fn open_unseekable(sink: W, options: &Options<'_>) -> Result<Self, SinkOpenError> {
    let (writer, head) = Writer::open(&options.with_sink(Sink::Unseekable))?;
    Self::begin(sink, writer, head, None, 0)
  }

  /// Writes the head, and answers the writer over the sink.
  fn begin(
    mut sink: W,
    writer: Writer,
    mut head: crate::Head<'_>,
    seek: Option<fn(&mut W, SeekFrom) -> io::Result<u64>>,
    start: u64,
  ) -> Result<Self, SinkOpenError> {
    while let Some(run) = head.next() {
      sink
        .write_all(run)
        .map_err(|error| SinkFault::io(Stage::Head, error))?;
    }
    Ok(Self {
      sink,
      writer,
      seek,
      start,
      failed: None,
    })
  }

  /// What the stream will not carry, as far as is known
  /// ([`Writer::report`]).
  pub const fn report(&self) -> &Report {
    self.writer.report()
  }

  /// The writer: the stream's first header, its frames and its bytes so
  /// far.
  pub const fn writer(&self) -> &Writer {
    &self.writer
  }

  /// The sink.
  pub const fn get_ref(&self) -> &W {
    &self.sink
  }

  /// States the encoder's delay and padding ([`Writer::set_gapless`]):
  /// taken by readers only beside an encoder they know, which the options
  /// name ([`Options::with_encoder`]).
  pub const fn set_gapless(&mut self, gapless: Gapless) {
    self.writer.set_gapless(gapless);
  }

  /// States the replay gain ([`Writer::set_replay_gain`]).
  pub const fn set_replay_gain(&mut self, replay_gain: ReplayGain) {
    self.writer.set_replay_gain(replay_gain);
  }

  /// States that the next frame written begins a piece: a cut, of the
  /// stream's first, and a join, of a later one ([`Writer::splice`]).
  pub const fn splice(&mut self, seam: Seam) {
    self.writer.splice(seam);
  }

  /// Writes one coded frame — before the stream's first, the reserved
  /// Xing frame.
  ///
  /// The sink's error is handed over here, and told again by
  /// [`finish`](Self::finish) ([`SinkFault::io_error`]).
  pub fn write_frame(&mut self, frame: &[u8]) -> Result<(), WriteError> {
    if self.failed.is_some() {
      return Err(WriteError::Fault(SinkFault {
        stage: Stage::Frame,
        cause: FaultCause::Failed,
      }));
    }
    let yielded = self.writer.frame(frame)?;
    for slice in yielded.slices() {
      if slice.is_empty() {
        continue;
      }
      if let Err(error) = self.sink.write_all(slice) {
        self.failed = Some(again(&error));
        return Err(WriteError::Fault(SinkFault::io(Stage::Frame, error)));
      }
    }
    Ok(())
  }

  /// Ends the stream: patches the Xing frame where there is one, writes
  /// the tail, flushes, and hands the sink back with the account of the
  /// stream ([`self`](crate::io#the-end-of-a-stream)): standing at the
  /// stream's end, [`Finished::len`] bytes on from where it stood at open.
  ///
  /// Any error means the stream is not delivered ([`FinishError`]).
  // The error is as large as what `Ok` hands back, and for the same
  // reason: it hands that back by value, and nothing is allocated after
  // open.
  #[allow(clippy::result_large_err)]
  pub fn finish(self) -> Result<(W, Finished), FinishError<W>> {
    let Self {
      mut sink,
      writer,
      seek,
      start,
      failed,
    } = self;
    let finished = writer.finish();
    let ended = match failed {
      Some(error) => Err(SinkFault {
        stage: Stage::Frame,
        cause: FaultCause::Earlier(error),
      }),
      None => end(&mut sink, &finished, seek, start),
    };
    match ended {
      Ok(()) => Ok((sink, finished)),
      Err(fault) => Err(FinishError {
        fault,
        sink,
        finished,
      }),
    }
  }
}

/// `error` a second time, an [`io::Error`] being none to clone: of the same
/// code of the operating system's, or of the same kind and text. It is made
/// where a write fails, once a stream at most, and allocates for an error
/// of a text of its own alone, to hold it: one of a code, or of a kind and
/// no more, asks for no memory.
fn again(error: &io::Error) -> io::Error {
  use core::fmt::Write as _;

  if let Some(code) = error.raw_os_error() {
    return io::Error::from_raw_os_error(code);
  }
  // A kind alone reads as its kind does.
  let mut reads = ReadsAs {
    error,
    the_same: false,
  };
  let _ = write!(reads, "{}", error.kind());
  match reads.the_same {
    true => error.kind().into(),
    false => io::Error::new(error.kind(), error.to_string()),
  }
}

/// Takes a text, whole, and learns whether `error` reads the same.
struct ReadsAs<'a> {
  error: &'a io::Error,
  the_same: bool,
}

impl core::fmt::Write for ReadsAs<'_> {
  fn write_str(&mut self, text: &str) -> core::fmt::Result {
    let mut rest = Rest(text);
    self.the_same = write!(rest, "{}", self.error).is_ok() && rest.0.is_empty();
    Ok(())
  }
}

/// What is left of a text as another is found at its start, part by part.
struct Rest<'a>(&'a str);

impl core::fmt::Write for Rest<'_> {
  fn write_str(&mut self, part: &str) -> core::fmt::Result {
    self.0 = self.0.strip_prefix(part).ok_or(core::fmt::Error)?;
    Ok(())
  }
}

/// Writes the end of `finished` to `sink`, which stood at `start` at open
/// ([`SinkWriter::finish`]): the patch, where one is owed, then the tail.
fn end<W: Write>(
  sink: &mut W,
  finished: &Finished,
  seek: Option<fn(&mut W, SeekFrom) -> io::Result<u64>>,
  start: u64,
) -> Result<(), SinkFault> {
  let tail = finished.tail();
  // A patch is owed only by a stream opened over a sink that seeks.
  if let (Some(patch), Some(seek)) = (finished.patch(), seek) {
    let stands = |sink: &mut W, stage, expected| match seek(sink, SeekFrom::Current(0)) {
      Ok(found) if found == expected => Ok(()),
      Ok(found) => Err(SinkFault {
        stage,
        cause: FaultCause::Moved { expected, found },
      }),
      Err(error) => Err(SinkFault::io(stage, error)),
    };
    let sent = |sink: &mut W, stage, to| {
      seek(sink, SeekFrom::Start(to))
        .map(drop)
        .map_err(|error| SinkFault::io(stage, error))
    };
    let end = start.saturating_add(finished.len() - tail.len() as u64);
    let at = start.saturating_add(patch.offset());
    let patched = at.saturating_add(patch.bytes().len() as u64);
    stands(sink, Stage::BeforePatch, end)?;
    sent(sink, Stage::BeforePatch, at)?;
    sink
      .write_all(patch.bytes())
      .map_err(|error| SinkFault::io(Stage::Patch, error))?;
    stands(sink, Stage::AfterPatch, patched)?;
    sent(sink, Stage::AfterPatch, end)?;
  }
  if !tail.is_empty() {
    sink
      .write_all(tail)
      .map_err(|error| SinkFault::io(Stage::Tail, error))?;
  }
  sink
    .flush()
    .map_err(|error| SinkFault::io(Stage::Flush, error))
}
