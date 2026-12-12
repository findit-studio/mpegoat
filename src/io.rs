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
//! # A sink's failure
//!
//! A write the sink fails is a [`SinkFault`], which names where
//! ([`Stage`]). The stream is then cut where the failure left it — how
//! many of a write's bytes a failed sink took, nobody knows — so nothing
//! more is written over it: every later frame and `finish` answer
//! [`SinkFault`] again, and the Xing frame is not patched. A frame the
//! writer refuses ([`FrameRefusal`]) is no failure: nothing of it was
//! written, and the next may be handed in. A fault of `finish`'s is a
//! [`FinishError`], which hands back the sink and what the stream was —
//! the report whole, the lines only `finish` learns of among it — as
//! `Ok` would have, by value: nothing is allocated for it. But where the
//! Xing frame on the sink may be torn, it hands back no account of the
//! stream at all ([below](#what-a-fault-of-finish-leaves)).
//!
//! # The one seek back
//!
//! A stream is written from wherever the sink stands at open: the patch
//! goes that far in, plus [`Patch::offset`](crate::Patch::offset).
//! Before `finish` writes a byte of a stream that owes a patch, it asks
//! where the sink stands. A sink moved since open — sent elsewhere, or
//! written to through a handle that shares its place, as a file's cloned
//! or duplicated handle does (`File::try_clone`, `dup`) — does not stand
//! where the frames end, and would take the patch and the tail in the
//! wrong place: it gets neither ([`SinkFault::is_moved`]). Otherwise the
//! patch is written at its place, the sink is sent back to where the
//! frames end, and the tail is written there.
//!
//! That place is all `finish` asks of. A handle opened on the same file
//! by itself keeps a place of its own, and what it writes is not seen:
//! `finish` answers `Ok`, and the bytes stay where that handle wrote them
//! — after the stream, unless the tail is written over them. Nor does
//! `finish` ask where the file ends, for a stream may be written inside a
//! larger one; and no writer guards against a hand that writes after it
//! has finished.
//!
//! A sink may take the seek and write elsewhere all the same. **A file
//! opened to append is one**: it seeks wherever it is sent and writes at
//! its end, and nothing tells of it beforehand — an empty file opened so
//! stands where a file opened to write would, until the patch. So the
//! patch's first byte is written alone, and `finish` asks where the sink
//! stands: that byte is the reserved frame's own first, so a sink that
//! took it at its place holds what it held, and is written the rest. One
//! that stands one byte on from where the frames end put the byte there:
//! it gets the tail after it — the file then ends with the ID3v1 tag, as
//! a tag must, after one stray byte — and `finish` answers the same
//! fault; the reserved frame is as it was reserved. Should the tail's
//! write or the flush then fail, `finish` answers that fault all the
//! same, for it is the one to act on, and the tail may be missing or
//! partial. Read by its path, the file's tag is found by libmpg123 and
//! FFmpeg; libmpg123 reading it as a stream — over a pipe, or fed — does
//! not find it, for the stray byte before the tag sends it looking for a
//! frame, past the tag. Any other sink gets nothing more. Open such a sink with
//! [`SinkWriter::open_unseekable`]: it is written to, and never back.
//!
//! # What a fault of `finish` leaves
//!
//! Over a sink that seeks and owes a patch, of a Xing frame reserved,
//! `finish` asks where the sink stands, seeks to the patch's place, writes
//! the patch's first byte, asks where the sink stands again, writes the
//! rest of the patch, seeks back to where the frames end, writes the tail,
//! and flushes; over a sink that does not seek, or owes no patch, it writes
//! the tail where the sink stands and flushes. A write the sink fails took
//! none of that write's bytes, as `Write::write` promises, so the adapter
//! counts the bytes of the patch it took. What a sink took it may still
//! hold undelivered — a `BufWriter` holds what it takes until it is flushed
//! or seeks — and a fault in delivering it may leave any part of it out: of
//! every fault, the file ends where the sink stopped delivering, or
//! sooner. Beyond that, by the fault [`FinishError`] carries:
//!
//! | the fault | what the sink holds | what the stream was ([`FinishError::finished`]) |
//! |---|---|---|
//! | after an earlier write failed ([`SinkFault::is_after_failure`]) | the stream cut where that write failed, the Xing frame as reserved | handed back |
//! | moved, before a byte was written ([`SinkFault::is_moved`]) | the frames, the Xing frame as reserved, no tail | handed back |
//! | moved, the patch's first byte put where the frames end: a sink that appends | the frames, the Xing frame as reserved, the stray byte, and the tail — missing or partial where writing it or the flush failed | handed back |
//! | moved, the first byte put elsewhere | the frames, the Xing frame as reserved, no tail, and the byte where the sink put it | handed back |
//! | the sink's error asking where it stands, seeking to the patch's place, writing the patch's first byte, or asking where it stands after it (`Stage::Patch`) | the frames, the Xing frame as reserved — the first byte is the reservation's own, wherever the sink put it — no tail | handed back |
//! | the sink's error writing the rest of the patch, of none of it taken (`Stage::Patch`) | the same: the Xing frame as reserved, no tail | handed back |
//! | torn: the sink took some of the rest, not all, and failed ([`SinkFault::is_torn`]) | the Xing frame part patch, part reservation, no tail: a file to throw away | none ([`FinishError::may_be_torn`]) |
//! | the sink's error seeking back after taking the patch whole (`Stage::Patch`), writing the tail (`Stage::Tail`) or flushing (`Stage::Flush`) | the patch taken, but not known to be delivered — a sink that holds it may have delivered part, and the frame be torn — and the tail missing, partial or undelivered: a file to throw away | none ([`FinishError::may_be_torn`]) |
//! | of a sink that does not seek, or owes no patch, the sink's error writing the tail or flushing | the frames and the tail as far as the sink delivered them | handed back |
//!
//! No reader's account of a torn frame is to be trusted, and the adapter
//! works out nothing of which bytes of it landed: a file of which
//! [`FinishError::may_be_torn`] is true is not the stream.

use std::io::{self, Seek, SeekFrom, Write};

use crate::{
  report::Report,
  writer::{Finished, FrameRefusal, OpenError, Options, Sink, Writer},
  xing::{Gapless, ReplayGain},
};

/// Where a sink's fault happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Stage {
  /// Asking the sink where it stands, at open.
  Open,
  /// Writing the head: the ID3v2 tag.
  Head,
  /// Writing a frame, or the reserved Xing frame before the first.
  Frame,
  /// Writing the tail: the ID3v1 tag. Of a sink found to append, its
  /// failure is not the fault answered: the patch's is
  /// ([`SinkFault::is_moved`]).
  Tail,
  /// Asking where the sink stands, seeking back, writing the patch's first
  /// byte, asking where the sink stands again, writing the rest, and
  /// seeking to where the frames end again.
  Patch,
  /// Flushing the sink.
  Flush,
}

/// A sink's fault: where, and what.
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
  /// An earlier write failed, and nothing is written over what it left.
  #[error("an earlier write failed, and the stream ends where it did")]
  Failed,
  /// The sink does not stand where the stream has it: where the frames
  /// end, before the patch is written, or one byte on from the patch's
  /// place, after the patch's first byte is.
  #[error("the sink stands at byte {found}, and the stream has it at {expected}")]
  Moved { expected: u64, found: u64 },
  /// The sink took some of the patch after its first byte, not all, and
  /// failed.
  #[error(
    "the sink took {taken} of the {of} bytes of the patch after its first, and failed: {error}"
  )]
  Torn {
    taken: usize,
    of: usize,
    #[source]
    error: io::Error,
  },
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

  /// The sink's own error, where the fault is one — a torn patch's
  /// among them.
  pub const fn io_error(&self) -> Option<&io::Error> {
    match &self.cause {
      FaultCause::Io(error) | FaultCause::Torn { error, .. } => Some(error),
      _ => None,
    }
  }

  /// Whether the sink took some of the patch after its first byte, not
  /// all, and failed: the Xing frame on the sink is then part patch, part
  /// reservation — torn — and no reader's account of it is to be trusted.
  /// `finish` hands back nothing of what the stream was with it
  /// ([`FinishError::finished`]).
  pub const fn is_torn(&self) -> bool {
    matches!(self.cause, FaultCause::Torn { .. })
  }

  /// Whether this is the answer to a call made after an earlier write
  /// failed.
  pub const fn is_after_failure(&self) -> bool {
    matches!(self.cause, FaultCause::Failed)
  }

  /// Whether `finish` found the sink elsewhere than where the stream has
  /// it. Before a byte was written, where the sink did not stand at the
  /// frames' end: it wrote neither the patch nor the tail. Or after the
  /// patch's first byte, where the sink did not stand one on from the
  /// patch's place: it wrote none of the rest of the patch, and — where
  /// the sink put the byte at the frames' end, as a file opened to append
  /// does — the tail after the byte. Of such a sink this is the fault
  /// answered even where writing the tail or flushing failed after it: the
  /// tail may then be missing or partial.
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

/// Why [`SinkWriter::finish`] did not end the stream: the sink's fault,
/// and with it the sink and — unless the Xing frame on the sink may be
/// torn — what the stream was, its report among it, the lines only
/// `finish` learns of too, handed back all the same, by value, as `Ok`
/// hands them. What each fault leaves on the sink, the module says
/// ([`self`](crate::io#what-a-fault-of-finish-leaves)).
pub struct FinishError<W> {
  fault: SinkFault,
  sink: W,
  finished: Option<Finished>,
}

impl<W> FinishError<W> {
  /// The sink's fault.
  pub const fn fault(&self) -> &SinkFault {
    &self.fault
  }

  /// What the stream was: its report, its tail and its patch, as `Ok`
  /// would have handed them — whatever of them the fault left unwritten.
  /// None where the Xing frame on the sink may be torn
  /// ([`may_be_torn`](Self::may_be_torn)): no account of a whole stream
  /// is handed back with a file that may not hold one.
  pub const fn finished(&self) -> Option<&Finished> {
    self.finished.as_ref()
  }

  /// Whether the Xing frame on the sink may be torn — part patch, part
  /// reservation — so that the file is to be thrown away: where the sink
  /// took some of the patch after its first byte and failed
  /// ([`SinkFault::is_torn`]), or took it all and `finish` then failed —
  /// seeking back to where the frames end, writing the tail, or flushing —
  /// for a sink may hold what it took and not yet have delivered it, as a
  /// `BufWriter` does until it is flushed or seeks, and fail delivering
  /// part of it. Nothing is worked out of which bytes landed.
  pub const fn may_be_torn(&self) -> bool {
    self.finished.is_none()
  }

  /// The sink.
  pub const fn get_ref(&self) -> &W {
    &self.sink
  }

  /// The fault, the sink and what the stream was, where it is handed back
  /// ([`finished`](Self::finished)).
  pub fn into_parts(self) -> (SinkFault, W, Option<Finished>) {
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
  /// Whether a write failed.
  failed: bool,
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
  /// The sink must write where it was sent. A file opened to append
  /// (`OpenOptions::append`) seeks and does not: it takes the patch's
  /// first byte at its end, and `finish` can say so only then
  /// ([`SinkFault::is_moved`]). Open it with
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
      failed: false,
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

  /// Writes one coded frame — before the stream's first, the reserved
  /// Xing frame.
  pub fn write_frame(&mut self, frame: &[u8]) -> Result<(), WriteError> {
    if self.failed {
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
        self.failed = true;
        return Err(WriteError::Fault(SinkFault::io(Stage::Frame, error)));
      }
    }
    Ok(())
  }

  /// Ends the stream: patches the Xing frame where there is one, writes
  /// the tail, flushes, and hands the sink back with what the stream
  /// was. With a fault, the sink and what the stream was are handed back
  /// in the error ([`FinishError`]).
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
    match end(&mut sink, &finished, seek, start, failed) {
      Ok(()) => Ok((sink, finished)),
      Err(Ended { fault, may_be_torn }) => Err(FinishError {
        fault,
        sink,
        finished: (!may_be_torn).then_some(finished),
      }),
    }
  }
}

/// A fault of `finish`'s, and whether the Xing frame on the sink may be
/// torn by it ([`FinishError::may_be_torn`]).
struct Ended {
  fault: SinkFault,
  may_be_torn: bool,
}

impl From<SinkFault> for Ended {
  fn from(fault: SinkFault) -> Self {
    Self {
      fault,
      may_be_torn: false,
    }
  }
}

/// Writes the end of `finished` to `sink`, which stood at `start` at open
/// ([`SinkWriter::finish`]): the patch, where one is owed, then the tail.
fn end<W: Write>(
  sink: &mut W,
  finished: &Finished,
  seek: Option<fn(&mut W, SeekFrom) -> io::Result<u64>>,
  start: u64,
  failed: bool,
) -> Result<(), Ended> {
  if failed {
    return Err(
      SinkFault {
        stage: Stage::Tail,
        cause: FaultCause::Failed,
      }
      .into(),
    );
  }
  // Whether the sink took the patch whole: a fault after it may leave the
  // frame torn all the same, for the sink may not have delivered it.
  let mut patched = false;
  let tail = finished.tail();
  // The fault of a sink that writes at its end wherever it was sent: told
  // once the tail is written after the patch's first byte.
  let mut appends = None;
  // A patch is owed only by a stream opened over a sink that seeks.
  if let (Some(patch), Some(seek)) = (finished.patch(), seek) {
    let fault = |error| SinkFault::io(Stage::Patch, error);
    let moved = |expected, found| SinkFault {
      stage: Stage::Patch,
      cause: FaultCause::Moved { expected, found },
    };
    // Before a byte more is written, the sink must stand where the frames
    // end.
    let end = seek(sink, SeekFrom::Current(0)).map_err(fault)?;
    let expected = start.saturating_add(finished.len() - tail.len() as u64);
    if end != expected {
      return Err(moved(expected, end).into());
    }
    let at = start.saturating_add(patch.offset());
    seek(sink, SeekFrom::Start(at)).map_err(fault)?;
    // The patch's first byte is the reserved frame's, its header's first:
    // a sink that takes it at its place changes nothing yet. A sink that
    // takes the seek and writes elsewhere all the same — a file opened to
    // append, at its end — does not then stand one byte on from the
    // patch's place, and is written no more of the patch.
    let (first, rest) = patch.bytes().split_at(1);
    sink.write_all(first).map_err(fault)?;
    let found = seek(sink, SeekFrom::Current(0)).map_err(fault)?;
    if found == at.saturating_add(1) {
      // The rest, by `Write::write`, counting the bytes the sink takes —
      // not `write_all`, which loses the count where it fails. Of a write
      // that fails, `Write::write` says: "If an error is returned then no
      // bytes in the buffer were written to this writer." So the bytes
      // taken are those of the calls before, and none more. As
      // `write_all`, it tries an interrupted write again, and takes a
      // write of nothing for a sink that takes no more.
      let mut taken = 0;
      while taken < rest.len() {
        let error = match sink.write(&rest[taken..]) {
          Ok(0) => io::Error::from(io::ErrorKind::WriteZero),
          Ok(took) => {
            taken += took.min(rest.len() - taken);
            continue;
          }
          Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
          Err(error) => error,
        };
        // Of none taken, the frame is as reserved: its first byte is the
        // reservation's. Of some, it is torn.
        return Err(match taken {
          0 => fault(error).into(),
          _ => Ended {
            fault: SinkFault {
              stage: Stage::Patch,
              cause: FaultCause::Torn {
                taken,
                of: rest.len(),
                error,
              },
            },
            may_be_torn: true,
          },
        });
      }
      patched = true;
      seek(sink, SeekFrom::Start(end)).map_err(|error| Ended {
        fault: fault(error),
        may_be_torn: true,
      })?;
    } else if found == end.saturating_add(1) {
      // It put the byte where the frames end: it writes at its end, and the
      // tail written after the byte still ends the file, as an ID3v1 tag
      // must.
      appends = Some(moved(at.saturating_add(1), found));
    } else {
      return Err(moved(at.saturating_add(1), found).into());
    }
  }
  let written = if tail.is_empty() {
    Ok(())
  } else {
    sink
      .write_all(tail)
      .map_err(|error| SinkFault::io(Stage::Tail, error))
  };
  let flushed = written.and_then(|()| {
    sink
      .flush()
      .map_err(|error| SinkFault::io(Stage::Flush, error))
  });
  // A sink that appends is the fault the caller must act on — the patch
  // is not written, and only a sink opened unseekable is written whole —
  // whatever then befell the tail or the flush.
  match appends {
    Some(moved) => Err(moved.into()),
    None => flushed.map_err(|fault| Ended {
      fault,
      may_be_torn: patched,
    }),
  }
}
