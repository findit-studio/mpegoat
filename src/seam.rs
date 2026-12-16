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
//! at its end ([`Gapless`](crate::Gapless)), and nothing between: a layer
//! III reader the delay and 529 samples more, its decoder's own
//! ([`Gapless::DECODER_DELAY`](crate::Gapless::DECODER_DELAY)). So:
//!
//! - **At a cut**, the samples the stream's first frames decode to up to
//!   the bound are not the source's, and are played where they are past
//!   the delay. The cut is exact where the delay covers them, and
//!   otherwise reported, with how many of the sound's first samples are
//!   not the source's ([`Uncarried::CutHistory`](crate::Uncarried::CutHistory)).
//! - **At a join**, the end of the piece before past its sound — its
//!   padding — and the start of the piece joined on before its sound — its
//!   delay — are played, as the stream has no place to say so:
//!   [`Seam`] states them, and the report says how many samples readers
//!   add there ([`Uncarried::JoinTrim`](crate::Uncarried::JoinTrim)). Of the
//!   samples the joined piece's frames decode to up to the bound, those past
//!   its delay are not the source's, and of layer III, so are the piece
//!   before's last where its padding is below the decoder's 529, as they
//!   come out of the decoder with the joined piece's first frame
//!   ([`Uncarried::JoinHistory`](crate::Uncarried::JoinHistory)). No join
//!   is exact: its samples are played otherwise than its pieces', or are
//!   not the source's, or both.
//!
//! # What it costs
//!
//! The writer reads the first two bytes after a layer III frame's header
//! and CRC — its side information's first field — of the frames up to where
//! no later one can start before the piece, about four of them; and holds
//! a few counts. Nothing is allocated.

use crate::header::{FrameHeader, Layer};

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
/// ([`Gapless`](crate::Gapless)) — so a recording's delay and padding as its
/// encoder states them — but of no twelve-bit field, as no field holds
/// them. A piece cut from the middle of a recording has the samples before
/// the sound wanted of it as its delay, and one cut short the samples after
/// as its padding.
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

/// The piece being learned: the frames of it that decode wrong, up to
/// where no later frame can.
#[derive(Debug, Clone, Copy)]
struct Piece {
  /// The seam it was joined on at; `None` of the cut, the stream's first.
  seam: Option<Seam>,
  /// Where its frames' audio starts, in [`Splices::held`]'s count.
  from: u64,
  /// Its frames taken, while it is learned.
  frames: u64,
  /// Its frames to the last decoded without all its audio.
  wrong: u64,
  /// Whether no later frame can be.
  settled: bool,
}

/// What the writer keeps of the cuts and joins stated (see
/// [the module](self)).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Splices {
  /// The seam stated before the next frame.
  pending: Option<Seam>,
  /// The piece being learned.
  piece: Option<Piece>,
  /// The bytes the layer III frames taken hold for audio after their side
  /// information: where the next frame's start, counted from the first's.
  held: u64,
  /// Where the last bytes libmpg123 blanks end, in the same count: of a
  /// frame with a CRC that lacks audio at the stream's start.
  blanked: u64,
  /// The samples the cut's frames decode to that are not the recording's,
  /// from the stream's first: of a stream stated a cut, once its first
  /// piece is closed.
  cut: Option<u64>,
  /// The samples the joins play that are not the sound.
  between: u64,
  /// The samples of the sound after the joins that are not the source's.
  history: u64,
}

/// What [`Splices`] reports at `finish`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Spliced {
  /// The cut's samples decoded wrong, from the stream's first: of a stream
  /// stated a cut.
  pub(crate) cut: Option<u64>,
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
      held: 0,
      blanked: 0,
      cut: None,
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
    if let Some(seam) = self.pending.take() {
      self.close(header);
      if !opens {
        self.between = self
          .between
          .saturating_add(seam.padding as u64)
          .saturating_add(seam.delay as u64);
      }
      self.piece = Some(Piece {
        seam: (!opens).then_some(seam),
        from: self.held,
        frames: 0,
        wrong: 0,
        settled: false,
      });
    }
    let Some(begins) = header.main_data_begin(frame) else {
      return;
    };
    let begins = begins as u64;
    // The farthest back a frame's audio starts.
    let reach = if header.version().is_lsf() { 255 } else { 511 };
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

  /// Closes the piece being learned, of frames of `header`: what it adds to
  /// the report.
  fn close(&mut self, header: FrameHeader) {
    let Some(piece) = self.piece.take() else {
      return;
    };
    let wrong = match header.layer() {
      Layer::III => piece.wrong * header.samples() as u64 + CARRIED as u64,
      _ => FILTERBANK as u64,
    };
    let Some(seam) = piece.seam else {
      self.cut = Some(wrong);
      return;
    };
    // The piece before's sound comes out of the decoder with this piece's
    // first frame, 529 samples late, of layer III: what of it its padding
    // does not cover is mixed with this one's; and what this one's delay
    // and the decoder's do not cover of its own.
    let late = late(header);
    let history =
      late.saturating_sub(seam.padding as u64) + wrong.saturating_sub(seam.delay as u64 + late);
    self.history = self.history.saturating_add(history);
  }

  /// Ends the stream, of frames of `header`: what the report says of it.
  pub(crate) fn finish(mut self, header: Option<FrameHeader>) -> Spliced {
    if let Some(header) = header {
      self.close(header);
    }
    Spliced {
      cut: self.cut,
      between: self.between,
      history: self.history,
    }
  }
}

/// The samples a reader of frames of `header` skips past a stated delay:
/// a layer III decoder's own, 529; none of layers I and II.
pub(crate) const fn late(header: FrameHeader) -> u64 {
  match header.layer() {
    Layer::III => crate::Gapless::DECODER_DELAY as u64,
    _ => 0,
  }
}
