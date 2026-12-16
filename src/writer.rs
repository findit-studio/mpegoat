//! The writer: a stream's bytes, in the order a sink takes them, and the
//! one patch a finished stream is owed.
//!
//! [`Writer`] does no I/O. It is told what the stream is ([`Options`]),
//! handed the coded frames one at a time, and answers with bytes for the
//! caller to write:
//!
//! | step | handed | answered |
//! |---|---|---|
//! | [`Writer::open`] | the options: the layer, the sink's kind, the tags, the pictures | the writer, and the [`Head`]: the ID3v2 tag in runs, to write first |
//! | [`Writer::frame`] | one coded frame, as the encoder made it | [`Yielded`]: before the first frame the reserved Xing frame, then the frame itself |
//! | [`Writer::finish`] | — | [`Finished`]: the tail to write at the stream's end, and the [`Patch`] — the Xing frame filled in, and where it lies |
//!
//! `mpegoat::io`, with the `std` feature, is the same three steps over a
//! `std::io::Write`.
//!
//! # What a stream is
//!
//! - **Layer III** (MP3): the ID3v2 tag, where the options hold one; the
//!   Xing frame, where the sink can seek; the frames, as they were handed;
//!   the ID3v1 tag, where the options hold one.
//! - **Layer I and II** (MP1, MP2): the frames, as they were handed, and
//!   nothing else — no header and no trailer, as FFmpeg's raw muxers write
//!   them (`ff_mp2_muxer`, `rawenc.c` in FFmpeg 9.0.1). Tags offered to
//!   such a stream are reported ([`Uncarried::Id3v2`],
//!   [`Uncarried::Id3v1`]), not written; and so is the count of its frames
//!   ([`Uncarried::FrameCount`]), of every one, as it has no place for it
//!   and a reader that opens the file estimates its length.
//!
//! Of a layer III stream's first frame the writer reads one field more
//! than its header: how far before it its audio starts. An encoder's first
//! frame starts in itself; one cut from the middle of a stream, where
//! nobody said so, lacks what came before, and is reported
//! ([`Uncarried::ReservoirCut`]). Where a cut or a join is stated, it reads
//! the same field of the first frames of each piece (below).
//!
//! # Cuts and joins
//!
//! The writer takes the frames it is handed for one whole recording, from
//! its start: a frame says nothing of the frames that were before it where
//! it was coded. A caller that hands it a piece cut from the middle of a
//! recording, or joins pieces, says so before the frame that begins one
//! ([`Writer::splice`]), and `finish` reports what readers do there — the
//! samples that are not the source's, as a decoder carries something of
//! each frame into the next, and the samples played between two pieces'
//! sounds ([the seam module](crate::seam)). Of a stream not told so, it
//! reports nothing of cuts and joins but that first frame's lack.
//!
//! # The Xing frame, and the one seek back
//!
//! What the Xing frame states — the frames, the bytes, the table of
//! contents, the audio's CRC, the delay and padding — is known only once
//! the stream is whole, and the frame lies before the first audio frame.
//! So it is **reserved**: yielded before the first frame as an `Info`
//! frame of no flag and no count, of the stream's version, sample rate
//! and channel count, at the bit rate the options state or else the first
//! frame's, raised until the tag fits, its header's original bit set
//! against the first frame's ([the Xing module](crate::xing)); and at
//! `finish` the frame filled in, its header as the bit rate makes it, is
//! answered as the one [`Patch`] the caller writes at [`Patch::offset`]:
//! the bytes reserved, every one, the header among them. A stream of no
//! frame reserves nothing, and is owed no patch.
//!
//! A stream the patch never reaches — cut before `finish`, or whose sink
//! was moved before it — holds the frame as reserved.
//! libmpg123 skips it as a tag frame, and FFmpeg as junk before the first
//! two frames alike, which its original bit keeps it from being one of —
//! the original and copyright bits being the only ones FFmpeg compares
//! that change neither the decoding nor the side information's length:
//! both read back the frames written, no more and no fewer, of a file
//! read by its path, or fed — but of free format, which
//! FFmpeg decodes none of and libmpg123 only where it finds the frames'
//! spacing, finished or not ([`Uncarried::FreeFormat`]). A reader that
//! knows no `Info` frame decodes it as one frame of silence. Its time is
//! theirs to estimate: libmpg123 states the samples written after
//! `mpg123_scan` or decoding to the end, and before, guesses by the
//! file's size, or, fed, states where it stands; FFmpeg states it by the
//! bit rate, and its fast seek places a time by the file's size.
//!
//! A sink that cannot seek ([`Sink::Unseekable`]) is owed no patch
//! either, so no Xing frame is written at all — a frame no patch would
//! reach, whose time every reader would estimate — and what it would have
//! held is reported at open: [`Uncarried::FrameCount`],
//! [`Uncarried::SeekTable`], [`Uncarried::AudioChecksum`].
//!
//! # What is refused, by name
//!
//! A frame is judged whole before the writer changes ([`FrameRefusal`]),
//! so a refused frame leaves the stream as it was, and the next frame may
//! be handed in: bytes that open with no frame header; a frame of another
//! layer than the options named; an MPEG-1 layer II frame of a bit rate
//! the standard does not allow its channel mode (ISO/IEC 11172-3
//! 2.4.2.3), which no MPEG-1 layer II table decodes; a frame of another
//! length than its header states; a frame of another sample rate or
//! channel count than the stream's first; a stream's first frame that is
//! an encoder's Xing, Info or VBRI frame, which readers would take for
//! the stream's account of itself; and the frame that would take a stream
//! with a Xing frame past the 2³² − 1 bytes the frame counts in.
//!
//! One frame is one call. An encoder's packet of several frames is the
//! caller's to split: [`FrameHeader::frame_len`] is each one's length.
//! Frames split from an encoder's MP3 file are handed in without the
//! encoder's own Xing frame ([`FrameRefusal::XingFrame`]).
//!
//! **Free format** — a frame whose header states no bit rate — is taken
//! where it is a stream of one: the frame's length is the caller's
//! slice, and every frame after the first is of its length, a slot more
//! or less by its padding bit, as the standard has a free format stream
//! of one fixed bit rate ([`FrameRefusal::Length`],
//! [`FrameRefusal::FreeFormat`]). Its Xing frame is of its frames' own
//! length and channel mode at no stated bit rate, as LAME writes it,
//! where the frames hold the tag and are at most 2880 bytes. FFmpeg and
//! symphonia read no free format stream, and it is reported
//! ([`Uncarried::FreeFormat`]); mpg123 reads it.
//!
//! What is not judged is what a frame says of its own coding: the writer
//! does not stand in for the encoder. A layer I or II frame of the
//! MPEG-2.5 extension, which defines layer III alone, is taken as any
//! other frame.
//!
//! # What `finish` reports of the stream
//!
//! Nor is a stream's length judged, nor its frames' channel mode,
//! copyright, original and emphasis bits, which the standard lets change
//! from frame to frame. FFmpeg's demuxer opens a stream where it finds
//! two consecutive frames alike in those bits and the stream's own —
//! within 64 KiB of where the audio starts, after the Xing frame where
//! there is one (`mp3_read_header`, `libavformat/mp3dec.c` 414–436 in
//! FFmpeg 9.0.1) — and skips the frames before them as junk. `finish`
//! reports the frames it skips ([`Uncarried::FramesSkipped`]), and a file
//! that ends before it finds two, of which it opens no stream at all
//! ([`Uncarried::ShortStream`]): one of a single frame, with a Xing frame
//! or without, or of frames each unlike the next. mpg123 1.34 decodes
//! every frame, but of a single frame without a Xing frame — a sink
//! that cannot seek — nothing.
//!
//! Before its demuxer, FFmpeg's probe scores a file by every format's
//! probe, in rounds — of its first 2048 bytes, then twice as many each
//! round, to the 1 MiB it reads — and takes the first format to score above
//! 25 in a round (`av_probe_input_buffer2`, `libavformat/format.c` 289–333
//! in FFmpeg 9.0.1). MPEG audio's is sure of a file only where it chains
//! seven frames from where the audio starts, the Xing frame among them,
//! within a round's bytes (`mp3_read_probe`, `libavformat/mp3dec.c`
//! 68–131): the first round, of frames of about 340 bytes or fewer, and a
//! later one of longer frames. Of fewer it picks a format at the file's
//! end, by every format's score, and can take the file for another — by its
//! name or not. `finish` reports it ([`Uncarried::LowProbeScore`]), of the
//! frames as the probe reads them, each whole, by their headers alone. It
//! models MPEG audio's own score, at the round where FFmpeg settles, and no
//! other format's: in the rounds before FFmpeg reads seven frames, where
//! MPEG audio's scores 25 at most, another format's scoring above 25 would
//! take the file, and no sweep found one that does on these streams.
//!
//! A delay and padding stated ([`Writer::set_gapless`]) are held to the
//! stream at `finish`: more of them than its frames' samples are written
//! as none and reported ([`Uncarried::GaplessPastStream`]); a padding
//! below the decoder's own delay of 529 samples, zero among them, is
//! written, and reported ([`Uncarried::PaddingBelowDecoderDelay`]), as its
//! last samples stay in the decoder.
//!
//! # Memory
//!
//! A [`Writer`] is about 10 KiB, a [`Head`] about 700 bytes, and neither
//! grows: the table of contents is made from a bag of 400 counts however
//! long the stream ([`crate::xing::BAGS`]), the joins the stream's delay
//! and padding can reach are its first and last eleven
//! ([`crate::seam`]), and the pictures and strings are the caller's own,
//! borrowed until the head is written. Of the 10 KiB, 2880 bytes are the
//! Xing frame — the longest a free format stream's may be, twice a stated
//! bit rate's — about 3 KiB the report, which holds every line it can
//! have, 704 bytes those joins, and 128 bytes the frames' last, which
//! readers may take for an ID3v1 tag ([`Uncarried::AudioReadAsId3v1`]).
//! Nothing here allocates, so no allocation can fail.

use core::fmt;

use crate::{
  crc,
  header::{ChannelMode, FrameHeader, HeaderRefusal, Layer},
  id3v1::{ID3V1_LEN, Id3v1},
  id3v2::{Head, Id3v2, Id3v2Refusal, TagGain},
  report::{Reader, Report, Uncarried},
  seam::{self, Seam, Splices},
  xing::{Bag, BitRateKind, Encoder, Fields, Gain, Gapless, ReplayGain, XingFrame, average_field},
};

/// Whether the bytes a stream is written to can be written again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Sink {
  /// A sink that can seek back: a file. A layer III stream reserves its
  /// Xing frame, and `finish` answers the patch that fills it in.
  #[default]
  Seekable,
  /// A sink that cannot: a pipe, a socket. No Xing frame is written, and
  /// what it would have held is reported at open.
  Unseekable,
}

/// What a stream is, settled before its first byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options<'a> {
  layer: Layer,
  sink: Sink,
  id3v2: Option<Id3v2<'a>>,
  id3v1: Option<Id3v1<'a>>,
  encoder: Encoder,
  bit_rate: Option<u32>,
  bit_rate_kind: Option<BitRateKind>,
}

impl<'a> Options<'a> {
  /// A stream of `layer` into a sink that can seek, with no tag and no
  /// encoder named.
  pub const fn new(layer: Layer) -> Self {
    Self {
      layer,
      sink: Sink::Seekable,
      id3v2: None,
      id3v1: None,
      encoder: Encoder::NONE,
      bit_rate: None,
      bit_rate_kind: None,
    }
  }

  /// The layer every frame of the stream is of.
  pub const fn layer(&self) -> Layer {
    self.layer
  }

  /// Whether the sink can seek back.
  pub const fn sink(&self) -> Sink {
    self.sink
  }

  /// The ID3v2 tag written before the first frame.
  pub const fn id3v2(&self) -> Option<&Id3v2<'a>> {
    self.id3v2.as_ref()
  }

  /// The ID3v1 tag written after the last frame.
  pub const fn id3v1(&self) -> Option<&Id3v1<'a>> {
    self.id3v1.as_ref()
  }

  /// The encoder's short version string, for the Xing frame.
  pub const fn encoder(&self) -> Encoder {
    self.encoder
  }

  /// The bit rate the encoder states for the stream, in bits a second.
  pub const fn bit_rate(&self) -> Option<u32> {
    self.bit_rate
  }

  /// The kind of bit rate the encoder states it coded at.
  pub const fn bit_rate_kind(&self) -> Option<BitRateKind> {
    self.bit_rate_kind
  }

  /// Sets whether the sink can seek back (consuming builder).
  #[must_use]
  pub const fn with_sink(mut self, sink: Sink) -> Self {
    self.sink = sink;
    self
  }

  /// Sets the ID3v2 tag written before the first frame (consuming
  /// builder). Its pictures are part of it, so they are known at open: no
  /// frame waits for one.
  #[must_use]
  pub const fn with_id3v2(mut self, tag: Id3v2<'a>) -> Self {
    self.id3v2 = Some(tag);
    self
  }

  /// Sets the ID3v1 tag written after the last frame (consuming builder).
  ///
  /// **FFmpeg takes a very short stream before it for a concatenated
  /// file.** It reads the tag's 128 bytes as more stream than the Xing
  /// frame counts, and where they are over a sixteenth of the count — a
  /// stream of fewer than 1984 bytes — it drops the count of frames: it
  /// states the duration by the bit rate, and leaves the padding in.
  /// `finish` reports such a stream ([`Uncarried::FrameCountUnheeded`]).
  #[must_use]
  pub const fn with_id3v1(mut self, tag: Id3v1<'a>) -> Self {
    self.id3v1 = Some(tag);
    self
  }

  /// Names the encoder that made the frames, for the Xing frame
  /// (consuming builder).
  ///
  /// **Readers act on it.** FFmpeg and symphonia take the encoder delay
  /// and padding only from a frame whose string opens with `LAME`, `Lavf`
  /// or `Lavc` ([`Encoder::is_heeded`]); mpg123 and LAME's decoder only
  /// from one that names any encoder. So a stream that states a delay
  /// ([`Writer::set_gapless`]) names the encoder that made its frames, by
  /// that encoder's own string (see [`Encoder`]), or its `finish` reports
  /// the delay as written and not heeded ([`Uncarried::GaplessUnheeded`]).
  ///
  /// And beside a string it knows FFmpeg trims whether or not a delay
  /// was stated: of a stream that states none it drops the decoder's own
  /// 529 samples from the start, which it leaves in beside no string (see
  /// [`Encoder`]); mpg123 drops them beside either. `finish` reports the
  /// reader that does ([`Uncarried::DecoderDelayTrimmed`]).
  #[must_use]
  pub const fn with_encoder(mut self, encoder: Encoder) -> Self {
    self.encoder = encoder;
    self
  }

  /// States the bit rate the encoder was set to, in bits a second
  /// (consuming builder). The reserved Xing frame is of the bit rate
  /// nearest it — raised until the frame holds the tag — as FFmpeg's muxer
  /// picks it by the codec parameters' bit rate, which is zero for
  /// libmp3lame's variable bit rate (`mp3enc.c` 194–220). Not stated, the
  /// frame is of the first audio frame's own bit rate, which is the same
  /// choice for a constant bit rate stream.
  ///
  /// Beside [`BitRateKind::Average`] it is the average the encoder was set
  /// to as well, and written as LAME writes it, in whole kbit/s and at most
  /// 255: libmpg123 hands it over (`mpg123_info2`'s `abr_rate`), and zero
  /// where none was stated. A rate past 255 kbit/s, or of a part of a
  /// kbit/s, is written otherwise than stated, and reported
  /// ([`Uncarried::AverageBitRate`]).
  #[must_use]
  pub const fn with_bit_rate(mut self, bit_rate: u32) -> Self {
    self.bit_rate = Some(bit_rate);
    self
  }

  /// States the kind of bit rate the encoder coded at (consuming builder),
  /// which the Xing frame holds: LAME's recording method, and the four
  /// letters the frame is signed with.
  ///
  /// libmpg123 hands the kind over (`mpg123_info2`'s `vbr`), by the method
  /// beside an encoder string, and by the letters beside none
  /// (`check_lame_tag`, `src/libmpg123/parse.c` 182, 276, 316–331 in
  /// mpg123 1.34.1). FFmpeg hands no kind over: it states the bit rate of
  /// a `Xing` stream by its counts and of an `Info` one by its frames, and
  /// seeks an `Info` stream by its bytes where it is not told to use the
  /// table (`libavformat/mp3dec.c` 364, 570–600 in FFmpeg 9.0.1).
  ///
  /// | stated | the frames' headers | the method | the letters |
  /// |---|---|---|---|
  /// | [`Constant`](BitRateKind::Constant), or nothing | one bit rate, every one | 1: constant | `Info`; `Xing` where the Xing frame is of another rate |
  /// | [`Constant`](BitRateKind::Constant), or nothing | more than one | 0: unknown | `Xing` |
  /// | [`Average`](BitRateKind::Average) | any | 2: average | `Xing` |
  /// | [`Variable`](BitRateKind::Variable) | any | 0: unknown | `Xing` |
  ///
  /// - **Nothing stated, of frames of one rate, is constant**: a fact of
  ///   the stream. An encoder's variable bit rate stream that came out of
  ///   one rate — LAME's `-V 2` of silence — is written so too, unless its
  ///   kind is stated.
  /// - **Nothing stated, of frames of more than one, is unknown.** The
  ///   frames do not say whether their encoder held an average or varied
  ///   freely, or whether they are two constant streams joined. libmpg123
  ///   takes the method of zero for a variable one, and `finish` reports
  ///   it ([`Uncarried::BitRateKind`]). A constant kind stated of such
  ///   frames they refute: it is written as none stated, and reported so.
  /// - **A variable kind is the method of zero, with `Xing`**: the numbers
  ///   the format has for one each name an algorithm of LAME's (3 to 6),
  ///   and the kind names none. libmpg123 takes it for a variable bit rate
  ///   all the same.
  /// - **The letters keep to the frames**: `Info` states that the first
  ///   frame's bit rate is every frame's, which a Xing frame raised to a
  ///   higher rate to hold the tag is not. Beside no encoder string
  ///   libmpg123 has the letters alone: it reads an average kind, and a
  ///   constant one behind such a frame, as variable, and `finish` reports
  ///   it.
  ///
  /// A stream with no Xing frame has no place for the kind, and libmpg123
  /// states a constant one of it; of any other the report names it
  /// ([`Uncarried::BitRateKind`]).
  #[must_use]
  pub const fn with_bit_rate_kind(mut self, kind: BitRateKind) -> Self {
    self.bit_rate_kind = Some(kind);
    self
  }
}

/// Why a stream was not opened. Nothing of it was yielded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum OpenError {
  /// The ID3v2 tag the options hold cannot be written.
  #[error("the ID3v2 tag: {0}")]
  Id3v2(#[from] Id3v2Refusal),
}

/// Why a frame was not taken. The writer is as it was before the frame
/// was handed in, and nothing of the frame is to be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum FrameRefusal {
  /// Fewer bytes than a frame's header — or, of a stream's first free
  /// format frame, whose length is all that states the stream's, no more
  /// than its header, its CRC and its side information, its padding slot
  /// aside: a frame of no byte of the audio, taken for one cut short.
  #[error("{len} bytes are too few for a frame's header and what must follow it")]
  Truncated {
    /// The bytes handed in.
    len: usize,
  },
  /// The first four bytes are no frame header.
  #[error("the frame's header: {0}")]
  Header(#[from] HeaderRefusal),
  /// A frame of another layer than the options named.
  #[error("a layer {offered:?} frame in a stream opened as layer {declared:?}")]
  Layer {
    /// The layer the options named.
    declared: Layer,
    /// The frame's.
    offered: Layer,
  },
  /// An MPEG-1 layer II frame of a bit rate the standard does not allow
  /// its channel mode: 32, 48, 56 or 80 kbit/s in two channels, or 224,
  /// 256, 320 or 384 kbit/s in one (ISO/IEC 11172-3 2.4.2.3;
  /// [`FrameHeader::mode_allowed`]). No layer II table of MPEG-1 decodes
  /// it, and symphonia refuses to open the stream.
  #[error(
    "a layer II frame of {bit_rate} bits a second in {mode:?}, which the standard does not allow"
  )]
  Mode {
    /// The frame's bit rate, in bits a second.
    bit_rate: u32,
    /// The frame's channel mode.
    mode: ChannelMode,
  },
  /// A free format frame in a stream of the table's bit rates, or a frame
  /// of the table's in a free format stream. A free format stream is of
  /// one fixed bit rate (ISO/IEC 11172-3 2.4.2.3), and its readers find
  /// a frame's end by the length they found its first of.
  #[error("a frame of free format and one of a stated bit rate in one stream")]
  FreeFormat,
  /// A stream's first free format frame of layer I whose length is no
  /// whole count of four bytes: a layer I frame is of four-byte slots, its
  /// padding one slot more (ISO/IEC 11172-3 2.1, 2.4.2.3), so no frame is
  /// of such a length, and the stream's every frame would take it.
  #[error("a free format layer I frame of {len} bytes, no whole count of its four-byte slots")]
  Slots {
    /// The bytes handed in.
    len: usize,
  },
  /// A frame of another length than its header states, cut short or more
  /// than one frame — or, in a free format stream, than the stream's
  /// first frame states: its length, a slot more or less by each frame's
  /// padding bit.
  #[error("{offered} bytes handed in as a frame of {expected}")]
  Length {
    /// The length the header states, or the stream's first free format
    /// frame and this frame's padding bit.
    expected: u64,
    /// The bytes handed in.
    offered: usize,
  },
  /// A frame of another version, sample rate or channel count than the
  /// stream's first: the duration a reader takes from the frame count
  /// would be wrong.
  #[error("a frame of another stream than the first frame's: {offered:?} after {first:?}")]
  Stream {
    /// The stream's first frame's header.
    first: FrameHeader,
    /// The frame's.
    offered: FrameHeader,
  },
  /// A stream's first frame that is an encoder's Xing, Info or VBRI
  /// frame: a frame of what the encoder counted of its own file, which
  /// readers take for the stream's account of itself and not for audio,
  /// where they find it first: FFmpeg looks for `Xing` and `Info` after a
  /// layer III frame's side information, and for `VBRI` 32 bytes after
  /// its header (`mp3_parse_info_tag` and `mp3_parse_vbri_tag`,
  /// `libavformat/mp3dec.c` 181, 305–315, 338 in FFmpeg 9.0.1), and
  /// mpg123 for the first two. Split from an
  /// encoder's file, its frames are handed in without it: this writer
  /// writes its own of the stream it is handed, where it writes one.
  ///
  /// The frame is refused on the four letters: of `Xing` and `Info`
  /// mpg123 skips it wherever the side information before them is zeros,
  /// whatever follows (`check_lame_tag`, `src/libmpg123/parse.c` 133–192
  /// in mpg123 1.34.1), and FFmpeg acts on the frame's fields whatever its
  /// counts — it trims the audio by a delay beside an encoder string it
  /// knows, and takes the gain and the encoder under the tag's CRC
  /// (`mp3_parse_info_tag`, 247–296). A frame of audio that holds the
  /// letters there in its ancillary data, which no encoder is known to
  /// make, is refused too.
  #[error("the stream's first frame is an encoder's {} frame, not audio", signature.escape_ascii())]
  XingFrame {
    /// The four letters found where readers look for them: `Xing`,
    /// `Info` or `VBRI`.
    signature: [u8; 4],
  },
  /// The frame would take a stream with a Xing frame past the bytes the
  /// frame counts in 32 bits. The stream as it stands can be finished.
  #[error(
    "the frame would take the stream to {bytes} bytes, past the 4294967295 a Xing frame counts"
  )]
  StreamTooLong {
    /// The stream's bytes with the frame, from the Xing frame's first.
    bytes: u64,
  },
}

/// What a frame's turn yields, for the caller to write in this order.
#[derive(Debug, Clone, Copy)]
pub struct Yielded<'a> {
  reserved: &'a [u8],
  frame: &'a [u8],
}

impl<'a> Yielded<'a> {
  /// The reserved Xing frame, before the stream's first frame; of no byte
  /// at every other frame, and in every stream that has no Xing frame.
  pub const fn reserved(&self) -> &'a [u8] {
    self.reserved
  }

  /// The frame, as it was handed in.
  pub const fn frame(&self) -> &'a [u8] {
    self.frame
  }

  /// Both, in the order they are written.
  pub const fn slices(&self) -> [&'a [u8]; 2] {
    [self.reserved, self.frame]
  }
}

/// The one patch a finished stream is owed: the Xing frame, filled in.
#[derive(Clone)]
pub struct Patch {
  offset: u64,
  frame: XingFrame,
}

impl Patch {
  /// Where the bytes go, counted from the stream's first byte — the
  /// head's first, where there is one. It is the head's length: the Xing
  /// frame follows the ID3v2 tag.
  pub const fn offset(&self) -> u64 {
    self.offset
  }

  /// The bytes: as many as were reserved.
  pub fn bytes(&self) -> &[u8] {
    self.frame.as_bytes()
  }
}

impl fmt::Debug for Patch {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.debug_struct("Patch")
      .field("offset", &self.offset)
      .field("len", &self.frame.len())
      .finish()
  }
}

/// A finished stream: what is still to be written, and what it was.
#[derive(Clone)]
pub struct Finished {
  tail: Option<[u8; ID3V1_LEN]>,
  patch: Option<Patch>,
  report: Report,
  header: Option<FrameHeader>,
  frames: u64,
  samples: u64,
  len: u64,
}

impl Finished {
  /// The bytes to write at the stream's end, after the last frame: the
  /// ID3v1 tag, or nothing.
  pub fn tail(&self) -> &[u8] {
    match &self.tail {
      Some(tag) => tag,
      None => &[],
    }
  }

  /// The patch to write at its offset, before the tail or after it: the
  /// one seek back. `None` for a stream with no Xing frame.
  pub const fn patch(&self) -> Option<&Patch> {
    self.patch.as_ref()
  }

  /// What the stream could not carry: what was known at open, and what
  /// `finish` learned.
  pub const fn report(&self) -> &Report {
    &self.report
  }

  /// The stream's first frame's header: every frame is of its version,
  /// layer, sample rate and channel count. `None` for a stream of no
  /// frame.
  pub const fn header(&self) -> Option<FrameHeader> {
    self.header
  }

  /// The frames handed in and taken. The Xing frame is not one.
  pub const fn frames(&self) -> u64 {
    self.frames
  }

  /// The samples the frames code, per channel: the encoder's delay and
  /// padding among them.
  pub const fn samples(&self) -> u64 {
    self.samples
  }

  /// The stream's bytes in all: the head, the Xing frame, the frames and
  /// the tail.
  pub const fn len(&self) -> u64 {
    self.len
  }

  /// Whether the stream is of no byte: no tag and no frame.
  pub const fn is_empty(&self) -> bool {
    self.len == 0
  }
}

impl fmt::Debug for Finished {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.debug_struct("Finished")
      .field("tail", &self.tail().len())
      .field("patch", &self.patch)
      .field("report", &self.report)
      .field("header", &self.header)
      .field("frames", &self.frames)
      .field("samples", &self.samples)
      .field("len", &self.len)
      .finish()
  }
}

/// Whether FFmpeg takes a stream of `bytes` from its Xing frame's first,
/// and `after` bytes after it, for a concatenated file, and drops the
/// frame's count (`mp3_parse_info_tag`, `libavformat/mp3dec.c` 176–199 in
/// FFmpeg 9.0.1): it measures from after the frame's four-byte header to
/// the file's end, and where that is more than the count by over a
/// sixteenth of the count, it is a concatenated file.
const fn concatenated_to_ffmpeg(bytes: u64, after: u64) -> bool {
  let measured = (bytes + after).saturating_sub(4);
  measured > bytes && measured - bytes > bytes >> 4
}

/// The four letters of an encoder's Xing, Info or VBRI frame, where
/// readers look for them in a stream's first frame: `Xing` or `Info`
/// after a layer III frame's side information, `VBRI` 32 bytes after its
/// header (see [`FrameRefusal::XingFrame`]); `None` of any other frame.
fn signature(header: FrameHeader, frame: &[u8]) -> Option<[u8; 4]> {
  if header.layer() != Layer::III {
    return None;
  }
  let at = |at: usize| frame.get(at..at + 4)?.first_chunk::<4>().copied();
  at(4 + header.side_info_len())
    .filter(|found| found == b"Xing" || found == b"Info")
    .or_else(|| at(4 + 32).filter(|found| found == b"VBRI"))
}

/// The header bits libmpg123 holds a free format stream's next frame to
/// its first, to find the frames' length: the sync bits, the version,
/// the layer, the bit rate index, the sample rate and the channel mode
/// (`HDR_SAMEMASK`, `src/libmpg123/mpeghead.h` 81 in mpg123 1.34.1).
const MPG123_SAMEMASK: u32 = 0xFFFE_FCC0;

/// The most bytes of a frame libmpg123 takes, its header's four among
/// them: it holds 3456 after the header (`MAXFRAMESIZE`,
/// `src/libmpg123/frame.h` 31 in mpg123 1.34.1), and searches a free
/// format frame's next to the same reach (`guess_freeformat_framesize`,
/// `parse.c` 752).
const MPG123_FRAME_MAX: usize = 3456 + 4;

/// Whether libmpg123 finds `header` alike, under [`MPG123_SAMEMASK`], in
/// four of `bytes` starting at an offset of `from` or more: the offsets
/// it searches from a frame's header, `bytes` the frame's own, or its
/// last three and the next frame's first three. It searches from the
/// fifth byte after the header's first (`guess_freeformat_framesize`,
/// `src/libmpg123/parse.c` 751–760 in mpg123 1.34.1).
fn mpg123_alike(header: FrameHeader, bytes: &[u8], from: usize) -> bool {
  let want = header.bits() & MPG123_SAMEMASK;
  bytes
    .windows(4)
    .skip(from)
    .filter_map(|window| window.first_chunk::<4>())
    .any(|&window| u32::from_be_bytes(window) & MPG123_SAMEMASK == want)
}

/// The header bits FFmpeg's demuxer holds two consecutive frames to before
/// it opens a stream: all but the CRC bit, the bit rate, the padding, the
/// private bit and the mode extension (`MP3_MASK`, `libavformat/mp3dec.c`
/// in FFmpeg 9.0.1).
const MP3_MASK: u32 = 0xFFFE_0CCF;

/// The positions FFmpeg's demuxer searches for the stream's first two
/// frames alike, from where its audio starts (`mp3_read_header`,
/// `libavformat/mp3dec.c` 414–436 in FFmpeg 9.0.1): 64 KiB. Each look
/// reads a header's four bytes, so a stream that ends within the search
/// — of fewer bytes than this and three more — ends it, and FFmpeg opens
/// no stream; past it, FFmpeg opens the stream where it starts.
const SEARCHED: u64 = 64 * 1024;

/// Where FFmpeg opens the stream: the stream's first two frames alike in
/// [`MP3_MASK`] within [`SEARCHED`] — kept frame by frame, in a few words.
#[derive(Debug, Clone, Copy)]
struct Opening {
  /// The last frame's header, under the mask.
  last: u32,
  /// Where the last frame starts, from the first.
  last_at: u64,
  /// The first frame of the first two alike, where it starts within the
  /// search.
  pair: Option<u64>,
}

/// The frames FFmpeg's probe takes a file for MPEG audio by, surely: seven,
/// chained from where the audio starts, score 52. Of fewer it scores 25 at
/// most (`mp3_read_probe`, `libavformat/mp3dec.c` 68–131 in FFmpeg 9.0.1) —
/// no more than the 25 it asks a format to pass before the file's end
/// (`AVPROBE_SCORE_RETRY`, `av_probe_input_buffer2`, `libavformat/format.c`
/// 289–333) — and so it picks a format only at the end, by the highest
/// score of any, by name or not. FFmpeg reads the file in rounds, of 2048
/// bytes and then twice as many each round: seven frames of about 340 bytes
/// or fewer lie within the first, and longer ones within a later one,
/// before which MPEG audio's probe scores 25 at most and another format's
/// above 25 would take the file. The writer models MPEG audio's own score,
/// at the round where FFmpeg settles, by the frames' headers, and no other
/// format's.
const PROBED: u8 = 7;

/// The bytes FFmpeg's probe reads of a file at most (`PROBE_BUF_MAX`,
/// `libavformat/internal.h` 34 in FFmpeg 9.0.1): 1 MiB, the ID3v2 tag
/// among them.
const PROBE_MAX: u64 = 1 << 20;

/// FFmpeg's probe of where the audio starts (`mp3_read_probe`): the
/// frames it chains, each a frame's length after the last, to the first
/// it reads no header of — a free format frame's, and so a free format
/// stream's first — kept frame by frame, to [`PROBED`].
#[derive(Debug, Clone, Copy)]
struct Probe {
  /// The frames chained, the Xing frame not among them.
  chained: u8,
  /// Where each of the first seven frames starts, from the first.
  at: [u64; PROBED as usize],
}

impl Probe {
  /// Takes the stream's next frame, of `header`, starting `at` bytes after
  /// the first.
  fn take(&mut self, header: FrameHeader, at: u64) {
    if header.bit_rate_index() != 0
      && let Some(start) = self.at.get_mut(self.chained as usize)
    {
      *start = at;
      self.chained += 1;
    }
  }

  /// The frames the probe chains of the file, to [`PROBED`]: the Xing
  /// frame first, of `xing_len` bytes, where there is one it reads the
  /// header of; and the frames; each starting within the bytes it reads
  /// after an ID3v2 tag of `head_len` bytes.
  fn chained(self, head_len: u64, xing_len: Option<u64>) -> u8 {
    // The probe skips the tag only where it reads more than 16 bytes past
    // it; it reads the frames from four bytes short of its end.
    if head_len.saturating_add(16) >= PROBE_MAX {
      return 0;
    }
    let reach = PROBE_MAX - head_len - 4;
    let (chained, before) = match xing_len {
      None => (self.chained, 0),
      Some(len) => ((self.chained + 1).min(PROBED), len),
    };
    // The Xing frame starts at naught; each frame after it.
    let within = |index: u8| match (before, index) {
      (0, index) => self.at[index as usize] < reach,
      (_, 0) => true,
      (_, index) => before + self.at[index as usize - 1] < reach,
    };
    (0..chained).take_while(|&index| within(index)).count() as u8
  }
}

/// An MPEG audio elementary stream, being written (see
/// [the module](self)).
pub struct Writer {
  layer: Layer,
  /// Whether a Xing frame is reserved before the first frame: a layer III
  /// stream into a sink that can seek.
  reserves: bool,
  encoder: Encoder,
  /// The bit rate the options state, which picks the Xing frame's.
  bit_rate: Option<u32>,
  /// The kind of bit rate the options state.
  bit_rate_kind: Option<BitRateKind>,
  /// The head's bytes: where the Xing frame lies.
  head_len: u64,
  id3v1: Option<[u8; ID3V1_LEN]>,
  report: Report,
  /// The first frame's header.
  first: Option<FrameHeader>,
  xing: Option<XingFrame>,
  bag: Bag,
  frames: u64,
  /// The frames' bytes.
  audio_len: u64,
  samples: u64,
  opening: Opening,
  probe: Probe,
  /// The bytes of each frame of a free format stream but for its padding:
  /// its first frame's; zero in a stream of the table's bit rates.
  free_len: u64,
  /// The last three bytes of a free format stream's first frame, where
  /// no Xing frame comes before it: libmpg123 searches from its header
  /// into the next frame's ([`Uncarried::Unsynced`]).
  free_tail: [u8; 3],
  /// Whether a frame was of another bit rate than the first.
  varied: bool,
  /// The frames' last 128 bytes, or all of them, at the end of the array:
  /// readers take the file's last 128 for an ID3v1 tag where they open
  /// with `TAG` ([`Uncarried::AudioReadAsId3v1`]).
  end: [u8; ID3V1_LEN],
  /// The CRC-16 of the frames, kept only where a Xing frame states it.
  audio_crc: u16,
  /// The delay and padding the caller stated, or `None` where it stated
  /// none: a delay and padding of zero stated on purpose is reported
  /// where readers will not take it, as any other is.
  gapless: Option<Gapless>,
  replay_gain: ReplayGain,
  /// The replay gain readers take from the ID3v2 tag in place of the
  /// Xing frame's.
  tag_gain: TagGain,
  /// The cuts and joins the caller stated, and what the frames show of
  /// them.
  splices: Splices,
}

impl fmt::Debug for Writer {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.debug_struct("Writer")
      .field("layer", &self.layer)
      .field("header", &self.first)
      .field("frames", &self.frames)
      .field("samples", &self.samples)
      .field("len", &self.len())
      .field("report", &self.report)
      .finish_non_exhaustive()
  }
}

impl Writer {
  /// Opens a stream: judges the options whole, and answers the writer and
  /// the head — the bytes to write before the first frame — or the
  /// refusal, with nothing yielded. What the stream will not carry of the
  /// options is already in [`Self::report`].
  pub fn open<'a>(options: &Options<'a>) -> Result<(Self, Head<'a>), OpenError> {
    let mut report = Report::new();
    // Layer I and II streams are frames alone.
    let tagged = matches!(options.layer, Layer::III);
    // Whether FFmpeg reads the ID3v1 tag: not where it takes text from
    // the ID3v2 tag.
    let mut ffmpeg_reads = true;
    // The replay gain readers take from the ID3v2 tag before the Xing
    // frame's.
    let mut tag_gain = TagGain::default();
    let head = match options.id3v2 {
      Some(tag) if tagged => {
        let head = tag.encode()?;
        // Written as the format has it, and misread by FFmpeg: named.
        let misread = tag.unsync_misread();
        if misread {
          report.push(Uncarried::Id3v2Unsynchronised);
        }
        // And skipped whole by mpg123: named.
        if tag.unsync_skipped() {
          report.push(Uncarried::Id3v2Skipped);
        }
        tag.misread(&mut report);
        ffmpeg_reads = !tag.gives_text();
        tag_gain = tag.replay_gain();
        head
      }
      Some(_) => {
        report.push(Uncarried::Id3v2);
        Head::none()
      }
      None => Head::none(),
    };
    let id3v1 = match options.id3v1 {
      Some(tag) if tagged => Some(tag.encode(&mut report, ffmpeg_reads)),
      Some(_) => {
        report.push(Uncarried::Id3v1);
        None
      }
      None => None,
    };
    let reserves = tagged && matches!(options.sink, Sink::Seekable);
    if !reserves {
      // With no Xing frame to count them — a layer I or II stream has no
      // place for one — every reader estimates the stream's length.
      report.push(Uncarried::FrameCount);
      if tagged {
        report.push(Uncarried::SeekTable);
        report.push(Uncarried::AudioChecksum);
      }
    }
    if !reserves && !options.encoder.is_none() {
      report.push(Uncarried::Encoder);
    }
    // With no Xing frame, libmpg123 states a constant kind.
    if !reserves && let Some(BitRateKind::Average | BitRateKind::Variable) = options.bit_rate_kind {
      report.push(Uncarried::BitRateKind {
        read: BitRateKind::Constant,
      });
    }
    let writer = Self {
      layer: options.layer,
      reserves,
      encoder: options.encoder,
      bit_rate: options.bit_rate,
      bit_rate_kind: options.bit_rate_kind,
      head_len: head.len(),
      id3v1,
      report,
      first: None,
      xing: None,
      bag: Bag::new(),
      frames: 0,
      audio_len: 0,
      samples: 0,
      opening: Opening {
        last: 0,
        last_at: 0,
        pair: None,
      },
      probe: Probe {
        chained: 0,
        at: [0; PROBED as usize],
      },
      free_len: 0,
      free_tail: [0; 3],
      varied: false,
      end: [0; ID3V1_LEN],
      audio_crc: 0,
      gapless: None,
      replay_gain: ReplayGain::new(),
      tag_gain,
      splices: Splices::new(),
    };
    Ok((writer, head))
  }

  /// What the stream will not carry, as far as is known: of the options
  /// at open, and of what the caller stated once `finish` has the stream
  /// whole ([`Finished::report`]).
  pub const fn report(&self) -> &Report {
    &self.report
  }

  /// The stream's first frame's header, once a frame is taken.
  pub const fn header(&self) -> Option<FrameHeader> {
    self.first
  }

  /// The frames taken so far.
  pub const fn frames(&self) -> u64 {
    self.frames
  }

  /// The samples the frames taken so far code, per channel.
  pub const fn samples(&self) -> u64 {
    self.samples
  }

  /// The bytes yielded so far, the head's among them: where the next
  /// frame lies in the stream.
  pub const fn len(&self) -> u64 {
    let xing = match &self.xing {
      Some(frame) => frame.len() as u64,
      None => 0,
    };
    self
      .head_len
      .saturating_add(xing)
      .saturating_add(self.audio_len)
  }

  /// Whether nothing was yielded: no head and no frame.
  pub const fn is_empty(&self) -> bool {
    self.len() == 0
  }

  /// States the encoder's delay and padding, for the Xing frame; the last
  /// stated before `finish` is the one written.
  ///
  /// **Readers take them only beside an encoder they know.** FFmpeg and
  /// symphonia trim by them only where the frame's encoder string opens
  /// with `LAME`, `Lavf` or `Lavc` ([`Encoder::is_heeded`]), and mpg123
  /// and LAME's decoder only where it names any encoder; the options name
  /// none unless told to ([`Options::with_encoder`]). Stated beside a
  /// string the first two do not take them under, they are written, and
  /// `finish` reports them as not heeded
  /// ([`Uncarried::GaplessUnheeded`]). A stream with no Xing frame at
  /// all reports them as not carried ([`Uncarried::Gapless`]).
  ///
  /// What is stated is reported as stated, [`Gapless::NONE`] too: the
  /// tag holds zeros for a delay and padding nobody stated, so the file
  /// is the same, but a caller that stated "no delay" stated something a
  /// reader can fail to take: the decoder's own delay is dropped beside it.
  /// Of layers I and II none is, and a stream is played as [`Gapless::NONE`]
  /// says with nothing written, so there it is not reported.
  pub const fn set_gapless(&mut self, gapless: Gapless) {
    self.gapless = Some(gapless);
  }

  /// States the replay gain, for the Xing frame; the last stated before
  /// `finish` is the one written. A stream with no Xing frame reports it
  /// ([`Uncarried::ReplayGain`]).
  pub const fn set_replay_gain(&mut self, replay_gain: ReplayGain) {
    self.replay_gain = replay_gain;
  }

  /// States that the next frame taken begins a piece of a recording taken
  /// from its middle, or from another place than the frame before it: of
  /// the stream's first frame, a **cut**; of a later one, a **join**, of
  /// which `seam` says what is not the sound on either side. Only the
  /// caller knows it: a frame says nothing of the frames that were before
  /// it where it was coded ([the seam module](crate::seam)).
  ///
  /// Told so, the writer reports at `finish` what readers do there, as the
  /// frames show it: at a cut, how many of the sound's first samples are
  /// not the source's, where the delay stated does not skip them
  /// ([`Uncarried::CutHistory`]); at a join, the samples readers play
  /// between the pieces' sounds ([`Uncarried::JoinTrim`]), and those of the
  /// sound after it that are not the source's ([`Uncarried::JoinHistory`]).
  /// Each counts the sound as stated alone — what a reader plays that
  /// takes the stream's delay and padding — and nothing they drop; a reader
  /// that does not take them plays otherwise, from its first sample, and
  /// the report says that of it.
  /// Not told, the writer takes the frames for one whole recording, from
  /// its start, and reports nothing of cuts and joins: of a stream's first
  /// frame whose audio starts before it, only that
  /// ([`Uncarried::ReservoirCut`]).
  ///
  /// A cut's delay is the stream's ([`Self::set_gapless`]), which readers
  /// skip: `seam` is of a join, and a cut is stated with [`Seam::NONE`] —
  /// of any other, its padding and delay are not read. The last statement
  /// before a frame is the one taken; one after the last frame states
  /// nothing.
  pub const fn splice(&mut self, seam: Seam) {
    self.splices.state(seam);
  }

  /// Judges `frame` against the stream: its header, or the refusal. The
  /// writer is not changed.
  fn judge(&self, frame: &[u8]) -> Result<FrameHeader, FrameRefusal> {
    let Some(&opening) = frame.first_chunk::<4>() else {
      return Err(FrameRefusal::Truncated { len: frame.len() });
    };
    let header = FrameHeader::parse(opening)?;
    if header.layer() != self.layer {
      return Err(FrameRefusal::Layer {
        declared: self.layer,
        offered: header.layer(),
      });
    }
    if !header.mode_allowed() {
      return Err(FrameRefusal::Mode {
        bit_rate: header.bit_rate().unwrap_or(0),
        mode: header.channel_mode(),
      });
    }
    let expected = match (header.frame_len(), self.first) {
      (Some(len), first) if first.is_none_or(|first| first.bit_rate_index() != 0) => len as u64,
      // The stream's first free format frame states the length of every
      // other: its own, but for its padding.
      (None, Some(first)) if first.bit_rate_index() == 0 => {
        self.free_len + header.padding_len() as u64
      }
      (None, None) => {
        let least = 4
          + 2 * header.is_protected() as usize
          + if header.layer() == Layer::III {
            header.side_info_len()
          } else {
            0
          }
          + header.padding_len() as usize;
        if frame.len() <= least {
          return Err(FrameRefusal::Truncated { len: frame.len() });
        }
        if header.layer() == Layer::I && !frame.len().is_multiple_of(4) {
          return Err(FrameRefusal::Slots { len: frame.len() });
        }
        frame.len() as u64
      }
      _ => return Err(FrameRefusal::FreeFormat),
    };
    if frame.len() as u64 != expected {
      return Err(FrameRefusal::Length {
        expected,
        offered: frame.len(),
      });
    }
    match self.first {
      Some(first) if !first.same_stream(header) => Err(FrameRefusal::Stream {
        first,
        offered: header,
      }),
      Some(_) => Ok(header),
      None => match signature(header, frame) {
        Some(signature) => Err(FrameRefusal::XingFrame { signature }),
        None => Ok(header),
      },
    }
  }

  /// Takes one coded frame, and answers what to write for it: before the
  /// stream's first frame the reserved Xing frame, then the frame — or
  /// the refusal, by name, with the writer as it was.
  pub fn frame<'a>(&'a mut self, frame: &'a [u8]) -> Result<Yielded<'a>, FrameRefusal> {
    let header = self.judge(frame)?;
    let opens = self.first.is_none();
    // A free format stream's frames are of its first's length, but for
    // their padding.
    let free_len = match (opens, header.bit_rate_index()) {
      (true, 0) => frame.len() as u64 - header.padding_len() as u64,
      _ => self.free_len,
    };
    // The Xing frame this frame opens the stream with. Every layer III
    // header of a stated bit rate has one (the Xing module's law X1); a
    // free format stream has one where its frames hold the tag and the
    // writer holds its frames.
    let reserved = match (opens && self.reserves, header.bit_rate_index()) {
      (false, _) => None,
      (true, 0) => XingFrame::free(header, free_len),
      (true, _) => XingFrame::header_for(header, self.bit_rate)
        .and_then(|xing| XingFrame::reserve(xing, header)),
    };
    if let Some(xing) = reserved.as_ref().or(self.xing.as_ref()) {
      let bytes = (xing.len() as u64)
        .saturating_add(self.audio_len)
        .saturating_add(frame.len() as u64);
      if bytes > u32::MAX as u64 {
        return Err(FrameRefusal::StreamTooLong { bytes });
      }
    }

    // Judged: from here the frame is the stream's.
    let cut = opens && self.splices.is_stated();
    self.splices.take(header, frame, opens);
    if opens {
      self.first = Some(header);
      self.xing = reserved;
      self.free_len = free_len;
      if self.reserves && self.xing.is_none() {
        self.report.push(Uncarried::FrameCount);
        self.report.push(Uncarried::SeekTable);
        self.report.push(Uncarried::AudioChecksum);
      }
      if header.bit_rate_index() == 0 {
        self.report.push(Uncarried::FreeFormat);
      }
      // Audio the stream does not hold: the first frame of a cut nobody
      // stated, which the writer has no more of to say.
      if !cut && let Some(bytes @ 1..) = header.main_data_begin(frame) {
        self.report.push(Uncarried::ReservoirCut { bytes });
      }
    }
    // libmpg123's search for a free format stream's frame length, from
    // the first frame it reads: this one, where no Xing frame comes
    // before it, which `finish` searches once it is filled.
    if header.bit_rate_index() == 0 {
      let unsynced = if frame.len() > MPG123_FRAME_MAX {
        true
      } else if self.xing.is_some() {
        false
      } else if opens {
        // A first frame of its header alike within it.
        let tail = &frame[frame.len() - 3..];
        self.free_tail.copy_from_slice(tail);
        mpg123_alike(header, frame, 5)
      } else if self.frames == 1 {
        // The second, of another channel mode; or four bytes alike across
        // the two.
        let first = self.first.unwrap_or(header);
        let mut across = [0u8; 6];
        across[..3].copy_from_slice(&self.free_tail);
        across[3..].copy_from_slice(&frame[..3]);
        let before = (self.free_len as usize + first.padding_len() as usize).saturating_sub(3);
        (header.bits() ^ first.bits()) & MPG123_SAMEMASK != 0
          || mpg123_alike(first, &across, 5usize.saturating_sub(before))
      } else {
        false
      };
      // libmpg123 adds a later frame's padding bit to the first's length
      // as a byte, where a layer I slot is four (`parse.c` 847, 864): a
      // frame padded otherwise than the first — set above, so never the
      // first itself — it reads three bytes long or short, and finds the
      // next frame only anew; the last, padded, three bytes short, which
      // it decodes of the bytes it took (`Uncarried::Unsynced`).
      let misread = header.layer() == Layer::I
        && self
          .first
          .is_some_and(|first| first.has_padding() != header.has_padding());
      if unsynced || misread {
        self.report.push(Uncarried::Unsynced);
      }
    }
    self.varied |= self
      .first
      .is_some_and(|first| first.bit_rate_index() != header.bit_rate_index());
    // The first two frames alike to FFmpeg, where it searches for them.
    let masked = header.bits() & MP3_MASK;
    let opening = &mut self.opening;
    if !opens && opening.pair.is_none() && opening.last_at < SEARCHED && opening.last == masked {
      opening.pair = Some(self.frames - 1);
    }
    opening.last = masked;
    opening.last_at = self.audio_len;
    self.probe.take(header, self.audio_len);
    self.frames = self.frames.saturating_add(1);
    self.samples = self.samples.saturating_add(header.samples() as u64);
    self.audio_len = self.audio_len.saturating_add(frame.len() as u64);
    let kept = ID3V1_LEN.saturating_sub(frame.len());
    self.end.copy_within(ID3V1_LEN - kept.., 0);
    self.end[kept..].copy_from_slice(&frame[frame.len() + kept - ID3V1_LEN..]);
    if let Some(xing) = &self.xing {
      self.audio_crc = crc::crc16(self.audio_crc, frame);
      self.bag.push(xing.len() as u64 + self.audio_len);
    }

    let this: &'a Self = self;
    let reserved: &'a [u8] = match &this.xing {
      Some(xing) if opens => xing.as_bytes(),
      _ => &[],
    };
    Ok(Yielded { reserved, frame })
  }

  /// Ends the stream, and answers what is still to be written: the tail,
  /// at the stream's end, and the patch, at its offset.
  pub fn finish(self) -> Finished {
    let Self {
      reserves,
      encoder,
      bit_rate,
      bit_rate_kind,
      head_len,
      id3v1,
      mut report,
      first,
      xing,
      bag,
      frames,
      audio_len,
      samples,
      opening,
      probe,
      varied,
      end,
      audio_crc,
      gapless,
      replay_gain,
      tag_gain,
      splices,
      ..
    } = self;
    let mut len = head_len.saturating_add(audio_len);
    // FFmpeg reads the header of no free format frame, its Xing frame's
    // among them, and so searches from that frame.
    let free = first.is_some_and(|header| header.bit_rate_index() == 0);
    let xing_len = match &xing {
      Some(frame) if free => frame.len() as u64,
      _ => 0,
    };
    // The delay and padding the Xing frame states.
    let mut written = None;
    let patch = match xing {
      Some(mut frame) => {
        // Within 32 bits, both: `frame` refused the frame that would have
        // taken the bytes past them, and no frame is shorter than a byte.
        let bytes = frame.len() as u64 + audio_len;
        // A delay and padding past the stream are written as none, and
        // named; a padding no decoder can realise is written, and named.
        written = match gapless {
          Some(gapless) if gapless.delay() as u64 + gapless.padding() as u64 > samples => {
            report.push(Uncarried::GaplessPastStream {
              delay: gapless.delay(),
              padding: gapless.padding(),
              samples,
            });
            None
          }
          Some(gapless) => {
            if (gapless.padding() as u32) < Gapless::DECODER_DELAY {
              report.push(Uncarried::PaddingBelowDecoderDelay {
                padding: gapless.padding(),
              });
            }
            Some(gapless)
          }
          None => None,
        };
        // The kind: as stated, or a constant one of frames of one rate. Of
        // more than one they do not say it, and refute a constant one.
        let kind = match bit_rate_kind {
          None if !varied => Some(BitRateKind::Constant),
          Some(BitRateKind::Constant) if varied => None,
          stated => stated,
        };
        // `Info` states that the Xing frame's bit rate is every frame's.
        let alike = first
          .is_some_and(|first| first.bit_rate_index() == frame.header().bit_rate_index())
          && !varied;
        let signed_xing = !alike || kind != Some(BitRateKind::Constant);
        // libmpg123 reads the method beside an encoder string, and the
        // letters beside none. Named where it reads another kind.
        let read = match kind {
          Some(BitRateKind::Average) if !encoder.is_none() => BitRateKind::Average,
          Some(BitRateKind::Constant) if !encoder.is_none() || !signed_xing => {
            BitRateKind::Constant
          }
          _ => BitRateKind::Variable,
        };
        if kind != Some(read) {
          report.push(Uncarried::BitRateKind { read });
        }
        // The average stated, in the byte that holds whole kbit/s to 255.
        let average = bit_rate.filter(|_| matches!(kind, Some(BitRateKind::Average)));
        if let Some(stated) = average
          && average_field(stated) as u32 * 1000 != stated
        {
          report.push(Uncarried::AverageBitRate { stated });
        }
        frame.fill(&Fields {
          xing: signed_xing,
          kind,
          average,
          frames: frames as u32,
          bytes: bytes as u32,
          toc: bag.toc(bytes),
          encoder,
          replay_gain,
          gapless: written.unwrap_or(Gapless::NONE),
          audio_crc,
        });
        len = len.saturating_add(frame.len() as u64);
        // libmpg123 searches a free format stream's frame length from the
        // Xing frame, filled: four bytes within it, or across it and the
        // first frame, alike its header, it would take for the next.
        if let Some(first) = first.filter(|_| free) {
          let bytes = frame.as_bytes();
          let tail = bytes.len().saturating_sub(3);
          let mut across = [0u8; 6];
          across[..3].copy_from_slice(&bytes[tail..]);
          across[3..].copy_from_slice(&first.to_bytes()[..3]);
          if mpg123_alike(frame.header(), bytes, 5)
            || mpg123_alike(frame.header(), &across, 5usize.saturating_sub(tail))
          {
            report.push(Uncarried::Unsynced);
          }
        }
        // Counted, and taken for a concatenated file's count by FFmpeg
        // where the ID3v1 tag is over a sixteenth of the count. Named.
        if id3v1.is_some() && concatenated_to_ffmpeg(bytes, ID3V1_LEN as u64) {
          report.push(Uncarried::FrameCountUnheeded {
            bytes: bytes as u32,
          });
        }
        // Written, and to FFmpeg and symphonia as good as not: named all
        // the same.
        if let Some(gapless) = gapless
          && !encoder.is_heeded()
        {
          report.push(Uncarried::GaplessUnheeded {
            delay: gapless.delay(),
            padding: gapless.padding(),
          });
        }
        // Written, and to mpg123 as good as not.
        if replay_gain.unheeded_beside(encoder) {
          report.push(Uncarried::ReplayGainUnheeded);
        }
        // Written, and applied otherwise.
        if replay_gain.raised_beside(encoder, tag_gain.mpg123) {
          report.push(Uncarried::ReplayGainRaised);
        }
        // Written, and taken from the ID3v2 tag in its place: by FFmpeg
        // all of it, by mpg123 the gains it would apply of each kind.
        if tag_gain.ffmpeg && replay_gain.has_gain() {
          report.push(Uncarried::ReplayGainOverridden {
            reader: Reader::Ffmpeg,
          });
        }
        let applied = replay_gain.applied_by_mpg123(encoder);
        if (0..2).any(|kind| applied[kind] && tag_gain.mpg123[kind]) {
          report.push(Uncarried::ReplayGainOverridden {
            reader: Reader::Mpg123,
          });
        }
        // Stated finer than the tag holds: written cut, and named.
        let cut = |gain: Option<Gain>| gain.map_or(0, |gain| gain.cut());
        let (track, album) = (cut(replay_gain.track()), cut(replay_gain.album()));
        if track != 0 || album != 0 {
          report.push(Uncarried::ReplayGainCut { track, album });
        }
        // Written, and not read: by FFmpeg beside no gain, or rounded to
        // its unknown, zero; by mpg123 in any case.
        if replay_gain.peak() != 0 {
          if !replay_gain.has_gain() || replay_gain.peak_to_ffmpeg() == 0 {
            report.push(Uncarried::ReplayGainPeakUnread {
              reader: Reader::Ffmpeg,
            });
          }
          report.push(Uncarried::ReplayGainPeakUnread {
            reader: Reader::Mpg123,
          });
        }
        Some(Patch {
          offset: head_len,
          frame,
        })
      }
      None => {
        // No frame to hold what the caller stated — nor, in a stream of
        // no frame, what the options did.
        if reserves && !encoder.is_none() {
          report.push(Uncarried::Encoder);
        }
        if varied
          || matches!(
            bit_rate_kind,
            Some(BitRateKind::Average | BitRateKind::Variable)
          )
        {
          report.push(Uncarried::BitRateKind {
            read: BitRateKind::Constant,
          });
        }
        // Of none on either side, a layer I or II stream is as stated with
        // nothing written: its decoder adds none of its own to be counted.
        if let Some(gapless) = gapless
          && (self.layer == Layer::III || gapless != Gapless::NONE)
        {
          report.push(Uncarried::Gapless {
            delay: gapless.delay(),
            padding: gapless.padding(),
          });
        }
        if !replay_gain.is_empty() {
          report.push(Uncarried::ReplayGain);
        }
        None
      }
    };
    // A lone frame with no Xing frame before it, which libmpg123 finds no
    // frame after: it decodes none of it, or, of a free format frame
    // holding four bytes alike its header, the bytes before them.
    if frames == 1 && patch.is_none() {
      report.push(Uncarried::Unsynced);
    }
    if id3v1.is_some() {
      len = len.saturating_add(ID3V1_LEN as u64);
    } else {
      // No ID3v1 tag, and the file's last 128 bytes one to readers where
      // they open with `TAG`: of the frames and, where those are fewer,
      // the end of the Xing frame, as it is filled. Where they are fewer
      // and no Xing frame is before them, a stream of fewer bytes, or
      // bytes of the ID3v2 tag: not judged.
      let xing = patch.as_ref().map_or(&[][..], |patch| patch.bytes());
      let held = audio_len.min(ID3V1_LEN as u64) as usize;
      let audio = &end[ID3V1_LEN - held..];
      if let Some(start) = (xing.len() + held).checked_sub(ID3V1_LEN)
        && xing.iter().skip(start).chain(audio).take(3).eq(b"TAG")
      {
        report.push(Uncarried::AudioReadAsId3v1);
      }
    }
    // FFmpeg takes the file for MPEG audio surely where its probe chains
    // seven frames from where the audio starts, after the ID3v2 tag, the
    // seventh's header within the 1 MiB it reads; or where the tag is all
    // it reads, a tag of 1 MiB or more, which it takes for MPEG audio's
    // by a score of 48. Otherwise it picks at the file's end, by a score
    // of 25 at most, against every other format's.
    let xing = patch.as_ref().filter(|_| !free);
    let chained = probe.chained(head_len, xing.map(|patch| patch.frame.len() as u64));
    if len > 0 && chained < PROBED && head_len < PROBE_MAX {
      report.push(Uncarried::LowProbeScore {
        chained: chained as u64,
      });
    }
    // Where FFmpeg opens the stream: at the first two frames alike, the
    // frames before them skipped; at none, where the file ends within its
    // search, and so of none of it.
    let searched = xing_len
      .saturating_add(audio_len)
      .saturating_add(if id3v1.is_some() { ID3V1_LEN as u64 } else { 0 });
    let decodes = match opening.pair {
      Some(0) if !free => true,
      Some(skipped) if !free => {
        report.push(Uncarried::FramesSkipped { frames: skipped });
        true
      }
      _ if len > 0 && searched < SEARCHED + 3 => {
        report.push(Uncarried::ShortStream { frames });
        false
      }
      _ => !free,
    };
    // Given no delay to drop, each reader of a Xing frame still drops the
    // decoder's own: FFmpeg beside an encoder it knows, mpg123 beside any
    // or none. Named.
    if patch.is_some() {
      if decodes && encoder.is_heeded() && written.is_none() {
        report.push(Uncarried::DecoderDelayTrimmed {
          reader: Reader::Ffmpeg,
        });
      }
      if encoder.is_none() || written.is_none() {
        report.push(Uncarried::DecoderDelayTrimmed {
          reader: Reader::Mpg123,
        });
      }
    }
    // The cut and the joins stated: what readers play there that is not
    // the source's, and between the pieces' sounds, of the sound as
    // stated — from the delay to the padding, or every sample where none
    // was stated.
    let sound = first.map_or(0..0, |header| seam::sound(samples, header, gapless));
    let spliced = splices.finish(first, sound);
    if spliced.cut > 0 {
      report.push(Uncarried::CutHistory {
        samples: spliced.cut,
      });
    }
    if spliced.between > 0 {
      report.push(Uncarried::JoinTrim {
        samples: spliced.between,
      });
    }
    if spliced.history > 0 {
      report.push(Uncarried::JoinHistory {
        samples: spliced.history,
      });
    }
    Finished {
      tail: id3v1,
      patch,
      report,
      header: first,
      frames,
      samples,
      len,
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  /// A frame of silence: MPEG-1 layer III at 128 kbit/s and 44.1 kHz,
  /// 417 bytes.
  fn frame() -> [u8; 417] {
    let mut frame = [0u8; 417];
    frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
    frame
  }

  /// **V1 — the frame that would take a stream past what its Xing frame
  /// counts is refused, and the stream is finished at the count it
  /// holds.** A stream's bytes are counted in 64 bits; the Xing frame
  /// states them in 32. The frame that takes them to 2³² − 1 exactly is
  /// taken; the next is refused by name, with the bytes it would have
  /// made, and the writer is as it was; and the stream then finishes with
  /// the count it reached, whole. A stream with no Xing frame has no such
  /// end: its counts are the writer's own, and saturate.
  #[test]
  fn v1_a_stream_ends_where_its_xing_frame_stops_counting() {
    let frame = frame();
    let (mut writer, _) = Writer::open(&Options::new(Layer::III)).unwrap();
    assert_eq!(writer.frame(&frame).unwrap().reserved().len(), 417);
    // As after frames up to one short of the count: a writer keeps no
    // byte of a frame, so the count is all there is of them.
    writer.audio_len = u32::MAX as u64 - 417 - 417;
    writer.frames = 10_000_000;
    assert!(writer.frame(&frame).is_ok());
    assert_eq!(writer.len(), u32::MAX as u64);

    let before = (
      writer.len(),
      writer.frames(),
      writer.samples(),
      writer.audio_crc,
    );
    assert_eq!(
      writer.frame(&frame).map(|_| ()).unwrap_err(),
      FrameRefusal::StreamTooLong {
        bytes: u32::MAX as u64 + 417
      }
    );
    assert_eq!(
      (
        writer.len(),
        writer.frames(),
        writer.samples(),
        writer.audio_crc
      ),
      before
    );
    // A frame that is no frame is still refused for what it is.
    assert_eq!(
      writer.frame(&frame[..3]).map(|_| ()).unwrap_err(),
      FrameRefusal::Truncated { len: 3 }
    );

    let finished = writer.finish();
    assert_eq!(finished.len(), u32::MAX as u64);
    assert_eq!(finished.frames(), 10_000_001);
    let patch = finished.patch().expect("a patch");
    // The tag lies 36 bytes in: its frames, its bytes, its music length.
    let field =
      |at: usize| u32::from_be_bytes(patch.bytes()[36 + at..36 + at + 4].try_into().unwrap());
    assert_eq!(field(8), 10_000_001);
    assert_eq!(field(12), u32::MAX);
    assert_eq!(field(148), u32::MAX);

    // No Xing frame, no such end.
    let unseekable = Options::new(Layer::III).with_sink(Sink::Unseekable);
    let (mut writer, _) = Writer::open(&unseekable).unwrap();
    writer.frame(&frame).unwrap();
    writer.audio_len = u32::MAX as u64 * 4;
    assert!(writer.frame(&frame).is_ok());
    writer.audio_len = u64::MAX - 100;
    writer.frames = u64::MAX;
    writer.samples = u64::MAX - 1;
    assert!(writer.frame(&frame).is_ok());
    let finished = writer.finish();
    assert_eq!(
      (finished.len(), finished.frames(), finished.samples()),
      (u64::MAX, u64::MAX, u64::MAX)
    );
  }
}
