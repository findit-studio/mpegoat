//! Cuts and joins: where a piece of a recording begins, which only the
//! caller knows.
//!
//! A frame cut from the middle of a recording, or joined on after another
//! recording's, is a frame like any other: its header and its length say
//! nothing of the frames that were before it where it was coded. So the
//! writer takes the frames it is handed for one whole recording, from its
//! start, unless the caller says otherwise — once, before the frame that
//! begins a piece ([`Writer::splice`](crate::Writer::splice)): before the
//! stream's first frame, that it is a **cut**, from the middle of a
//! recording; before a later one, that it is a **join**, of a piece of
//! another recording, or of another place of the same one. Told so, the
//! writer reports what readers do there; not told, it reports nothing of
//! cuts and joins, as it cannot see them — but for a stream's first frame
//! whose audio starts before it, which no recording's first frame's does
//! ([`Uncarried::ReservoirCut`](crate::Uncarried::ReservoirCut)).
//!
//! # What a decoder carries
//!
//! A decoder carries something of each frame into the next, which a stream
//! begun at a cut lacks, and which a piece joined on takes from the piece
//! before it in place of its own recording's:
//!
//! - **the polyphase filterbank**, of every layer: each block of 32
//!   samples it hands over is made of the last 16 blocks the subbands
//!   handed it (ISO/IEC 11172-3 A.2), so a piece's first 15 blocks, 480
//!   samples, are made of blocks from before it;
//! - **the transform's overlap**, of layer III: each granule of 576
//!   samples is added to the second half of the granule before's
//!   transform, so the granule after one decoded wrong is wrong whole;
//! - **the bit reservoir**, of layer III: a frame's audio may start up to
//!   511 bytes before it, in the frames before it — 255 at the lower
//!   sampling frequencies — as its side information says
//!   (`main_data_begin`, ISO/IEC 11172-3 2.4.1.7). A frame whose audio
//!   starts before its piece is decoded without those bytes: at a cut,
//!   which has none, as silence; at a join, of the piece before's bytes,
//!   as noise. libmpg123, of such a frame at the stream's start, blanks
//!   its side information and, of a frame with a CRC, the two bytes after
//!   it (`layer3.c` 174–192 in mpg123 1.34.1), which a later frame's audio
//!   may hold: that one is decoded wrong too.
//!
//! So of a piece, the samples its frames decode to are not its recording's
//! from the piece's first to: of layers I and II, the 480 the filterbank
//! carries ([`FILTERBANK`]); of layer III, the frames to the last whose
//! audio starts before the piece or holds a blanked byte, and
//! [`CARRIED`] more — the granule after them, and the filterbank's 480.
//! It is a bound, held to both readers: FFmpeg decodes a frame's granule
//! whose own audio is there though the frame's first is not, and the last
//! samples of the bound may differ by less than a sample's last bit.
//!
//! # What readers play there
//!
//! A reader skips the stream's delay at its start, and drops its padding
//! at its end ([`Gapless`]), and nothing between: a layer
//! III reader the delay and 529 samples more, its decoder's own
//! ([`Gapless::DECODER_DELAY`](crate::Gapless::DECODER_DELAY)). So of the
//! samples the frames decode to, a reader that takes them plays one span,
//! the stream's **sound as stated**: from its delay to its padding, or
//! every one where none is stated. The lines of cuts and joins count the
//! samples of that span alone, each once, as what it is, and of the
//! samples the delay or the padding drops, none. A reader that does not
//! take them — of a stream whose encoder it does not know, or of one
//! written into a sink that cannot seek, which has no Xing frame — plays
//! otherwise than they count, from its first sample, and the report says
//! so ([`Uncarried::GaplessUnheeded`](crate::Uncarried::GaplessUnheeded),
//! [`Uncarried::Gapless`](crate::Uncarried::Gapless),
//! [`Uncarried::DecoderDelayTrimmed`](crate::Uncarried::DecoderDelayTrimmed)).
//! So:
//!
//! - **At a cut**, the samples the stream's first frames decode to up to
//!   the bound are not the source's, and those of them in the sound are
//!   played: reported, with how many
//!   ([`Uncarried::CutHistory`](crate::Uncarried::CutHistory)). Where the
//!   delay covers them all, no line: a reader that takes the delay plays
//!   the source's from its first sample, the one the delay was set to.
//! - **At a join**, the end of the piece before past its sound — its
//!   padding — and the start of the piece joined on before its sound — its
//!   delay — are played as far as they are in the sound, as the stream has
//!   no place to say so: [`Seam`] states them, and the report says how
//!   many samples readers play there between the pieces' sounds
//!   ([`Uncarried::JoinTrim`](crate::Uncarried::JoinTrim)). Of the samples
//!   the joined piece's frames decode to up to the bound, those of its
//!   sound, past its delay, are not the source's, and of layer III, so are
//!   the piece before's last where its padding is below the decoder's 529,
//!   as they come out of the decoder with the joined piece's first frame
//!   ([`Uncarried::JoinHistory`](crate::Uncarried::JoinHistory)), as far
//!   as they are in the sound. A join in the sound is not exact: its
//!   samples are played otherwise than its pieces', or are not the
//!   source's, or both. One the stream's delay or padding drops whole is
//!   played by no reader that takes them, and the report says nothing of
//!   it: so a stream begun at a join's piece before, of no more than a
//!   frame or two of it kept to start the decoder, plays the piece joined
//!   on alone.
//!
//! A piece has no less than no sound: a padding stated past the samples of
//! the piece before that are past its delay, or a delay past the samples
//! of the piece it begins, is taken as those samples. And the samples a
//! padding or a delay takes are not the sound, though the bound of a piece
//! shorter than it reaches them: of a piece the next join's padding takes
//! the end of, its sound ends where the padding starts, and the bound
//! with it; and of the piece before's samples out of the decoder with a
//! joined piece's first frame, those within its delay are its delay's.
//!
//! # What it costs
//!
//! The writer reads the first two bytes after a layer III frame's header
//! and CRC — its side information's first field — of the frames of each
//! piece stated up to where no later one can start before it, and of the
//! stream's first frames up to where no later one can start before the
//! stream or before a byte libmpg123 blanks: a few frames of each — two of
//! 128 kbit/s at 44.1 kHz — and of the frames after them none, as no frame
//! may change the stream's version or channels, which the reach and the
//! side information's length are of
//! ([`FrameRefusal::Stream`](crate::FrameRefusal::Stream)). It holds a few
//! counts, and the place of the first and the last eleven joins, the only
//! ones the stream's delay and padding can reach: 704 bytes. Nothing is
//! allocated.

use core::ops::Range;

use crate::{
  header::{FrameHeader, Layer},
  xing::Gapless,
};

/// The samples of a piece the polyphase filterbank makes of blocks from
/// before it: 15 blocks of 32, of every layer (see [the module](self)).
pub const FILTERBANK: u32 = 15 * 32;

/// The samples of a layer III piece decoded wrong after its last frame
/// that lacks audio, or from its first where none does: a granule, 576,
/// whose transform's overlap is the frame before's, and the filterbank's
/// 480 (see [the module](self)).
pub const CARRIED: u32 = 576 + FILTERBANK;

/// The samples at a join that are not the sound: the padding at the end of
/// the piece before it, and the delay at the start of the piece it begins,
/// each in samples of what their frames decode to, as a recording's are
/// ([`Gapless`]) — so a recording's delay and padding as its encoder
/// states them — but of no twelve-bit field, as no field holds them. A
/// piece cut from the middle of a recording has the samples before the
/// sound wanted of it as its delay, and one cut short the samples after as
/// its padding.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Seam {
  padding: u32,
  delay: u32,
}

impl Seam {
  /// A seam with nothing between: the sound of the piece before runs to the
  /// end of its frames, and the next one's starts at its first. It is what
  /// a cut is stated with ([`Writer::splice`](crate::Writer::splice)).
  pub const NONE: Self = Self {
    padding: 0,
    delay: 0,
  };

  /// The padding of the piece before the join, and the delay of the piece
  /// it begins, in samples.
  pub const fn new(padding: u32, delay: u32) -> Self {
    Self { padding, delay }
  }

  /// The samples at the end of the piece before that are not its sound.
  pub const fn padding(&self) -> u32 {
    self.padding
  }

  /// The samples at the start of the piece joined on that are not its
  /// sound.
  pub const fn delay(&self) -> u32 {
    self.delay
  }
}

/// The joins kept at each end of a stream: of pieces of at least a frame
/// of 384 samples, layer I's, the fewest, those the most the stream's
/// delay or padding drops, 4,095 samples, can reach. A join's samples
/// start no earlier than the piece before it, and the decoder's 529 of
/// layer III, and end no later than the piece it begins, and the 529: so
/// the delay reaches none of the joins after the eleventh, nor the padding
/// any before the eleventh from the end.
const EDGE: usize = (Gapless::MAX / 384) as usize + 1;

/// The piece being taken.
#[derive(Debug, Clone, Copy)]
struct Piece {
  /// Where its frames' samples start, in the samples the stream's frames
  /// decode to.
  start: u64,
  /// The seam it was joined on at, its padding taken to the piece
  /// before's sound; `None` of the stream's first.
  seam: Option<Seam>,
  /// Where the sound of the piece before starts, past its delay.
  before: u64,
  /// Whether it was stated: of the stream's first, a cut, and of a later
  /// one, always.
  stated: bool,
  /// Where its frames' audio starts, in [`Splices::held`]'s count.
  from: u64,
  /// Its frames taken, while it is learned.
  frames: u64,
  /// Its frames to the last decoded without all its audio.
  wrong: u64,
  /// Whether no later frame can be: from the first, of a piece not
  /// stated, which nothing is said of.
  settled: bool,
}

/// A join, once the piece it begins is over: where the samples the report
/// speaks of are, in the samples the stream's frames decode to.
#[derive(Debug, Clone, Copy, Default)]
struct Join {
  /// Where the piece it begins starts.
  start: u64,
  /// Where the sound of the piece before starts.
  before: u64,
  /// Where the samples the piece's frames decode to that are not its
  /// recording's end: a bound, within its sound.
  wrong: u64,
  /// The padding before it, and the piece's delay, each taken to the
  /// samples there are.
  padding: u32,
  delay: u32,
}

impl Join {
  /// The samples played between the pieces' sounds, and those of the
  /// sound that are not the source's — the piece before's last, out of
  /// the decoder with this piece's first frame, and this piece's after its
  /// delay — of a layer whose decoder hands its samples over `late`.
  fn spans(&self, late: u64) -> [Range<u64>; 3] {
    let (padding, delay) = (u64::from(self.padding), u64::from(self.delay));
    let sound = self.start + late + delay;
    [
      self.start + late - padding..sound,
      self.start.max(self.before)..self.start + late.saturating_sub(padding),
      sound..self.wrong,
    ]
  }
}

/// The samples of `span` in `sound`.
fn within(span: &Range<u64>, sound: &Range<u64>) -> u64 {
  span
    .end
    .min(sound.end)
    .saturating_sub(span.start.max(sound.start))
}

/// What the writer keeps of the cuts and joins stated (see
/// [the module](self)).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Splices {
  /// The seam stated before the next frame.
  pending: Option<Seam>,
  /// The piece being taken.
  piece: Option<Piece>,
  /// The samples the frames taken decode to.
  samples: u64,
  /// The bytes the layer III frames read hold for audio after their side
  /// information: where the next frame's start, counted from the first's.
  held: u64,
  /// Where the last bytes libmpg123 blanks end, in the same count: of a
  /// frame with a CRC that lacks audio at the stream's start.
  blanked: u64,
  /// Of a stream stated a cut, where the samples its first piece's frames
  /// decode to that are not the recording's end: a bound, within its
  /// sound.
  cut: Option<u64>,
  /// The first joins, and the last in turn.
  joins: [Join; 2 * EDGE],
  /// The joins over.
  count: usize,
  /// Of the joins neither among the first nor the last, which no delay or
  /// padding reaches: the samples played between, and those not the
  /// source's.
  between: u64,
  history: u64,
}

/// What [`Splices`] reports at `finish`: each in the sound as stated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Spliced {
  /// The cut's samples that are not the source's: of a stream stated a
  /// cut.
  pub(crate) cut: u64,
  /// The samples the joins play that are not the sound.
  pub(crate) between: u64,
  /// The samples of the sound after the joins that are not the source's.
  pub(crate) history: u64,
}

impl Splices {
  pub(crate) const fn new() -> Self {
    Self {
      pending: None,
      piece: None,
      samples: 0,
      held: 0,
      blanked: 0,
      cut: None,
      joins: [Join {
        start: 0,
        before: 0,
        wrong: 0,
        padding: 0,
        delay: 0,
      }; 2 * EDGE],
      count: 0,
      between: 0,
      history: 0,
    }
  }

  /// States that the next frame taken begins a piece.
  pub(crate) const fn state(&mut self, seam: Seam) {
    self.pending = Some(seam);
  }

  /// Whether the next frame taken was stated to begin a piece.
  pub(crate) const fn is_stated(&self) -> bool {
    self.pending.is_some()
  }

  /// Takes the next frame, of `header`, judged: the stream's first where
  /// `opens`.
  pub(crate) fn take(&mut self, header: FrameHeader, frame: &[u8], opens: bool) {
    let pending = self.pending.take();
    if opens || pending.is_some() {
      let (seam, before) = self.close(header, pending.filter(|_| !opens));
      self.piece = Some(Piece {
        start: self.samples,
        seam,
        before,
        stated: pending.is_some(),
        from: self.held,
        frames: 0,
        wrong: 0,
        settled: pending.is_none(),
      });
    }
    self.samples = self.samples.saturating_add(u64::from(header.samples()));
    // The farthest back a frame's audio starts.
    let reach = if header.version().is_lsf() { 255 } else { 511 };
    let learned = self.piece.is_none_or(|piece| piece.settled);
    // No frame from here starts before the stream or before a blanked
    // byte's end, nor before a piece being learned: nothing to read. Of
    // the stream's one version and channel count, a frame's audio starts
    // no more than `reach` back, so within what is held, and blanks
    // nothing; and a piece begun later counts its frames' bytes from
    // where `held` then stands, which it alone is held to.
    if learned && self.held >= self.blanked + reach {
      return;
    }
    let Some(begins) = header.main_data_begin(frame) else {
      return;
    };
    let begins = begins as u64;
    let crc = 2 * header.is_protected() as usize;
    let room = frame.len().saturating_sub(4 + crc + header.side_info_len()) as u64;
    // libmpg123 blanks two bytes of a frame with a CRC whose audio starts
    // before the stream: the first it has for audio.
    if begins > self.held && crc > 0 {
      self.blanked = self.held + 2;
    }
    if let Some(piece) = self.piece.as_mut().filter(|piece| !piece.settled) {
      piece.frames += 1;
      // Where its audio starts: before the piece, or before blanked bytes
      // it may hold, it is decoded wrong.
      if begins + piece.from > self.held || self.held < self.blanked + begins {
        piece.wrong = piece.frames;
      }
      let after = self.held + room;
      piece.settled = after >= piece.from + reach && after >= self.blanked + reach;
    }
    self.held = self.held.saturating_add(room);
  }

  /// Ends the piece being taken, of frames of `header`, where the frames
  /// taken end, before one joined on at `next`, if any: that seam, its
  /// padding taken to the piece's sound, and where that sound starts.
  fn close(&mut self, header: FrameHeader, next: Option<Seam>) -> (Option<Seam>, u64) {
    let Some(piece) = self.piece.take() else {
      return (None, 0);
    };
    let (start, end, late) = (piece.start, self.samples, late(header));
    let delay = piece
      .seam
      .map_or(0, |seam| u64::from(seam.delay).min(end - start));
    // The samples past the delay, the most padding the next join can have.
    let room = end - start - delay;
    let next = next.map(|seam| Seam::new(u64::from(seam.padding).min(room) as u32, seam.delay));
    // Where the piece's sound ends: past the padding, the decoder's 529
    // later; but no later than its frames, past which the samples are
    // the next piece's frames'.
    let padding = next.map_or(0, |seam| u64::from(seam.padding));
    let ends = end - padding.saturating_sub(late);
    let wrong = match header.layer() {
      Layer::III => piece.wrong * u64::from(header.samples()) + u64::from(CARRIED),
      _ => u64::from(FILTERBANK),
    };
    let wrong = start.saturating_add(wrong).min(ends);
    match piece.seam {
      Some(seam) => self.keep(
        Join {
          start,
          before: piece.before,
          wrong,
          padding: seam.padding,
          delay: delay as u32,
        },
        late,
      ),
      None if piece.stated => self.cut = Some(wrong),
      None => {}
    }
    (next, start + late + delay)
  }

  /// Keeps `join`: among the first, or the last in turn, where the one it
  /// takes the place of is of the middle, wholly in the sound.
  fn keep(&mut self, join: Join, late: u64) {
    let at = match self.count {
      first @ ..EDGE => first,
      count => EDGE + (count - EDGE) % EDGE,
    };
    if self.count >= 2 * EDGE {
      let [between, tail, after] = self.joins[at].spans(late);
      let len = |span: Range<u64>| span.end.saturating_sub(span.start);
      self.between = self.between.saturating_add(len(between));
      self.history = self.history.saturating_add(len(tail) + len(after));
    }
    self.joins[at] = join;
    self.count += 1;
  }

  /// Ends the stream, of frames of `header`, whose sound as stated is
  /// `sound`: what the report says of it.
  pub(crate) fn finish(mut self, header: Option<FrameHeader>, sound: Range<u64>) -> Spliced {
    let Some(header) = header else {
      return Spliced {
        cut: 0,
        between: 0,
        history: 0,
      };
    };
    self.close(header, None);
    let late = late(header);
    let (mut between, mut history) = (self.between, self.history);
    for join in &self.joins[..self.count.min(2 * EDGE)] {
      let [trim, tail, after] = join.spans(late);
      between = between.saturating_add(within(&trim, &sound));
      history = history.saturating_add(within(&tail, &sound) + within(&after, &sound));
    }
    Spliced {
      cut: self.cut.map_or(0, |wrong| within(&(0..wrong), &sound)),
      between,
      history,
    }
  }
}

/// The samples a reader of frames of `header` skips past a stated delay:
/// a layer III decoder's own, 529; none of layers I and II.
pub(crate) const fn late(header: FrameHeader) -> u64 {
  match header.layer() {
    Layer::III => Gapless::DECODER_DELAY as u64,
    _ => 0,
  }
}

/// The sound as stated of a stream of `samples` samples, of frames of
/// `header`: from its delay to its padding, as a reader that takes them
/// plays it, or every sample where none is stated.
pub(crate) fn sound(samples: u64, header: FrameHeader, gapless: Option<Gapless>) -> Range<u64> {
  let Some(gapless) = gapless else {
    return 0..samples;
  };
  let late = late(header);
  let end = (samples + late).saturating_sub(u64::from(gapless.padding()));
  u64::from(gapless.delay()) + late..end.min(samples)
}
