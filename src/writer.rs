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
//!   [`Uncarried::Id3v1`]), not written.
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
//! read by its path, over a pipe or fed — but of free format, which
//! FFmpeg decodes none of and libmpg123 only where it finds the frames'
//! spacing, finished or not ([`Uncarried::FreeFormat`]). A reader that
//! knows no `Info` frame decodes it as one frame of silence. Its time is
//! theirs to estimate: libmpg123 states the samples written after
//! `mpg123_scan` or decoding to the end, and before, guesses by the
//! file's size where it knows the file's size, and states no length where
//! it does not — over a pipe — or, fed, where it stands; FFmpeg states it
//! by the bit rate, and its fast seek places a time by the file's size.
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
//! round, to the 1 MiB it reads — and takes the first format to score
//! above 25 in a round (`av_probe_input_buffer2`, `libavformat/format.c`
//! 289–333 in FFmpeg 9.0.1). MPEG audio's is sure of a file only where it
//! chains seven frames from where the audio starts, the Xing frame among
//! them, within a round's bytes (`mp3_read_probe`, `libavformat/mp3dec.c`
//! 68–131): the first round, of frames of about 340 bytes or fewer, and a
//! later one of longer frames — or, that chain broken, where one from a
//! later frame runs past 200 frames, which the writer does not count, and
//! reports as it reports the rest. Of fewer it picks a format at the
//! file's end, by every format's score, and can take the file for another
//! — by its name or not, and over a pipe. `finish` reports it
//! ([`Uncarried::LowProbeScore`]), of the frames as the probe reads them,
//! each whole: a frame among the first seven holding more than two runs
//! of four bytes alike its header ends the chain, so the writer reads
//! those frames' bytes for them, and stops: it looks for runs in no frame
//! after the seventh, nor in one after the chain ends, and once, at
//! `finish`, in the Xing frame. It models MPEG audio's own
//! score, at the round where FFmpeg settles, and no other format's: in the
//! rounds before FFmpeg reads seven frames, where MPEG audio's scores 25
//! at most, another format's scoring above 25 would take the file, and no
//! sweep found one that does on these streams.
//!
//! A delay and padding stated ([`Writer::set_gapless`]) are held to the
//! stream at `finish`: more of them than its frames' samples are written
//! as none and reported ([`Uncarried::GaplessPastStream`]); a padding
//! below the decoder's own delay of 529 samples is written, and reported
//! ([`Uncarried::PaddingBelowDecoderDelay`]), as its last samples stay in
//! the decoder.
//!
//! # Memory
//!
//! A [`Writer`] is about 9 KiB, a [`Head`] about 700 bytes, and neither
//! grows: the table of contents is made from a bag of 400 counts however
//! long the stream ([`crate::xing::BAGS`]), and the pictures and strings
//! are the caller's own, borrowed until the head is written. Of the 9
//! KiB, 2880 bytes are the Xing frame — the longest a free format
//! stream's may be, twice a stated bit rate's — about 2.5 KiB the report,
//! which holds every line it can have, and 128 bytes the frames' last,
//! which readers may take for an ID3v1 tag
//! ([`Uncarried::AudioReadAsId3v1`]). Nothing here allocates, so no
//! allocation can fail.

use core::fmt;

use crate::{
  crc,
  header::{ChannelMode, FrameHeader, HeaderRefusal, Layer},
  id3v1::{ID3V1_LEN, Id3v1},
  id3v2::{Head, Id3v2, Id3v2Refusal, TagGain},
  report::{Reader, Report, Uncarried},
  xing::{Bag, Encoder, Fields, Gain, Gapless, ReplayGain, XingFrame},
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
  vbr: bool,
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
      vbr: false,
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

  /// Whether the encoder states it coded at a variable bit rate.
  pub const fn vbr(&self) -> bool {
    self.vbr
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
  /// `finish` reports such a stream as dropped by the file's path
  /// ([`Uncarried::FrameCountUnheeded`]); over a pipe FFmpeg drops the
  /// count of every stream, the tag or none.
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
  /// (consuming builder). It has one use: the reserved Xing frame is of
  /// the bit rate nearest it — raised until the frame holds the tag — as
  /// FFmpeg's muxer picks it by the codec parameters' bit rate, which is
  /// zero for libmp3lame's variable bit rate (`mp3enc.c` 194–220). Not
  /// stated, the frame is of the first audio frame's own bit rate, which
  /// is the same choice for a constant bit rate stream.
  #[must_use]
  pub const fn with_bit_rate(mut self, bit_rate: u32) -> Self {
    self.bit_rate = Some(bit_rate);
    self
  }

  /// States that the encoder coded at a variable bit rate (consuming
  /// builder): the Xing frame is signed `Xing`, as LAME signs a stream it
  /// coded so, however its frames' rates fall.
  ///
  /// Not stated, the frame is signed by the frames: `Info` — a constant
  /// bit rate — where every frame, the Xing frame among them, is of one
  /// bit rate, and `Xing` where any differs. So a variable bit rate
  /// encoder's stream that came out of one rate — LAME's `-V 2` of
  /// silence, all of 32 kbit/s, whose tag frame is of 128 — is signed
  /// `Xing` by the Xing frame's rate, as LAME signs it; and one whose
  /// frames are all of the Xing frame's own rate is signed `Info`, where
  /// LAME signs it `Xing`. Readers that take a constant bit rate
  /// stream's duration from its first frame's rate are right of the
  /// second either way, as every frame is of that rate. FFmpeg states
  /// the bit rate of a `Xing` stream by its counts and of an `Info` one
  /// by its frames, and seeks an `Info` stream by its bytes where it is
  /// not told to use the table (`libavformat/mp3dec.c` 364, 570–600 in
  /// FFmpeg 9.0.1): for frames of one rate, the same rate and place.
  #[must_use]
  pub const fn with_vbr(mut self) -> Self {
    self.vbr = true;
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
  /// `VBRI` is refused where FFmpeg takes the frame for one: of version
  /// 1, and of a count of bytes or of frames that is not zero (`VBRI`'s
  /// version at 40 and counts at 46 and 50, `mp3_parse_vbri_tag` and
  /// `mp3_parse_vbr_tags`, 305–315, 341–342), or where those fields lie
  /// past the frame, which FFmpeg reads from what follows. Of any other
  /// version, or of counts of zero, the four letters are audio's bytes —
  /// ancillary data, say — which both readers decode as audio, and the
  /// frame is taken. `Xing` and `Info` are refused on the four letters:
  /// mpg123 skips the frame wherever the side information before them is
  /// zeros, whatever follows (`check_lame_tag`, `src/libmpg123/parse.c`
  /// 133–192 in mpg123 1.34.1), and FFmpeg acts on the frame's fields
  /// whatever its counts — it trims the audio by a delay beside an
  /// encoder string it knows, and takes the gain and the encoder under
  /// the tag's CRC (`mp3_parse_info_tag`, 247–296).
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
/// header, of a version and counts FFmpeg takes it by (see
/// [`FrameRefusal::XingFrame`]); `None` of any other frame.
fn signature(header: FrameHeader, frame: &[u8]) -> Option<[u8; 4]> {
  if header.layer() != Layer::III {
    return None;
  }
  let at = |at: usize| frame.get(at..at + 4)?.first_chunk::<4>().copied();
  at(4 + header.side_info_len())
    .filter(|found| found == b"Xing" || found == b"Info")
    .or_else(|| {
      let found = at(4 + 32).filter(|found| found == b"VBRI")?;
      // FFmpeg's: of version 1, then past the delay and the quality, a
      // count of bytes and one of frames, either not zero. A field past
      // the frame FFmpeg reads from what follows it: taken.
      let taken = match (frame.get(40..42), frame.get(46..54)) {
        (Some(version), _) if version != [0, 1] => false,
        (Some(_), Some(counts)) => counts.iter().any(|&byte| byte != 0),
        _ => true,
      };
      taken.then_some(found)
    })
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

/// The frames FFmpeg's probe takes a file for MPEG audio by, surely:
/// seven, chained from where the audio starts, score 52. Of fewer it
/// scores 25 at most (`mp3_read_probe`, `libavformat/mp3dec.c` 68–131 in
/// FFmpeg 9.0.1) — no more than the 25 it asks a format to pass before
/// the file's end (`AVPROBE_SCORE_RETRY`, `av_probe_input_buffer2`,
/// `libavformat/format.c` 289–333) — and so it picks a format only at the
/// end, by the highest score of any, by name or not. But a chain broken
/// among the first seven that runs on from a later frame past 200 frames,
/// over more than half the bytes read, scores 50 (`mp3dec.c` 123): the
/// writer counts no chain that far, and reports such a file all the same,
/// the report the more where FFmpeg is sure, never the less. FFmpeg reads
/// the file in rounds, of 2048 bytes and then twice as many each round:
/// seven frames of about 340 bytes or fewer lie within the first, and
/// longer ones within a later one, before which MPEG audio's probe scores
/// 25 at most and another format's above 25 would take the file. The
/// writer models MPEG audio's own score, at the round where FFmpeg
/// settles, and no other format's.
const PROBED: u8 = 7;

/// The bytes FFmpeg's probe reads of a file at most (`PROBE_BUF_MAX`,
/// `libavformat/internal.h` 34 in FFmpeg 9.0.1): 1 MiB, the ID3v2 tag
/// among them.
const PROBE_MAX: u64 = 1 << 20;

/// The four-byte runs of `bytes` alike the header `masked` in
/// [`MP3_MASK`]: what FFmpeg's probe counts of a frame's bytes after its
/// header, and chains no frame of more than two of.
fn emulated(masked: u32, bytes: &[u8]) -> u32 {
  bytes
    .windows(4)
    .filter(|run| u32::from_be_bytes([run[0], run[1], run[2], run[3]]) & MP3_MASK == masked)
    .count() as u32
}

/// A frame FFmpeg's probe has read the header of, and is yet to chain:
/// the runs alike its header it counts start after the header, to the
/// frame's last byte — reading on into the next three bytes, of the next
/// frame or the ID3v1 tag — or to four bytes before the file's end.
#[derive(Debug, Clone, Copy)]
struct Unchained {
  /// Its header, under the mask.
  masked: u32,
  /// The runs alike it that start after its header and before its last
  /// four bytes.
  alike: u32,
  /// Its last four bytes.
  last: [u8; 4],
}

impl Unchained {
  /// `frame`, of `header`: of a table's bit rate, so longer than eight
  /// bytes.
  fn of(header: FrameHeader, frame: &[u8]) -> Self {
    let masked = header.bits() & MP3_MASK;
    let len = frame.len();
    let mut last = [0u8; 4];
    last.copy_from_slice(&frame[len - 4..]);
    Self {
      masked,
      alike: emulated(masked, &frame[4..len - 1]),
      last,
    }
  }

  /// Whether the probe chains it, followed by the three bytes `next`, or
  /// by the file's end.
  fn chains(self, next: Option<[u8; 3]>) -> bool {
    let across = next.map_or(0, |next| {
      let mut run = [0u8; 7];
      run[..4].copy_from_slice(&self.last);
      run[4..].copy_from_slice(&next);
      emulated(self.masked, &run)
    });
    self.alike + across <= 2
  }
}

/// FFmpeg's probe of where the audio starts (`mp3_read_probe`): the
/// frames it chains, each a frame's length after the last, to the first
/// it reads no header of — a free format frame's — or finds more than two
/// runs alike its header in — kept frame by frame, to [`PROBED`].
#[derive(Debug, Clone, Copy)]
struct Probe {
  /// The frames chained, the Xing frame not among them.
  chained: u8,
  /// The last frame, while the chain runs.
  last: Option<Unchained>,
  /// Whether a frame ended the chain.
  ended: bool,
  /// Where each of the first seven frames starts, from the first.
  at: [u64; PROBED as usize],
}

impl Probe {
  /// Takes `frame`, of `header`, the stream's `index`th from naught,
  /// starting `at` bytes after the first.
  ///
  /// It reads every byte of a frame, and of the first [`PROBED`] alone:
  /// the eighth's header closes the seventh's runs, and where a frame
  /// before them ends the chain, none after it is read. From there a frame
  /// costs the two comparisons that say so.
  fn take(&mut self, header: FrameHeader, frame: &[u8], index: u64, at: u64) {
    if self.ended || self.chained >= PROBED {
      return;
    }
    if let Some(start) = self.at.get_mut(index as usize) {
      *start = at;
    }
    let bytes = header.to_bytes();
    if let Some(last) = self.last.take() {
      if !last.chains(Some([bytes[0], bytes[1], bytes[2]])) {
        self.ended = true;
        return;
      }
      self.chained += 1;
    }
    if header.bit_rate_index() == 0 {
      self.ended = true;
    } else if self.chained < PROBED {
      self.last = Some(Unchained::of(header, frame));
    }
  }

  /// The frames the probe chains of the file, to [`PROBED`]: the Xing
  /// frame `xing` first, where there is one, before the stream's first
  /// frame, of `first`; and the frames, before the three bytes `tail` —
  /// the ID3v1 tag's — or the file's end; each starting within the bytes
  /// it reads after an ID3v2 tag of `head_len` bytes.
  fn chained(
    self,
    head_len: u64,
    xing: Option<&XingFrame>,
    first: Option<FrameHeader>,
    tail: Option<[u8; 3]>,
  ) -> u8 {
    // The probe skips the tag only where it reads more than 16 bytes past
    // it; it reads the frames from four bytes short of its end.
    if head_len.saturating_add(16) >= PROBE_MAX {
      return 0;
    }
    let reach = PROBE_MAX - head_len - 4;
    let audio = self.chained + self.last.is_some_and(|last| last.chains(tail)) as u8;
    let (chained, before) = match xing {
      None => (audio, 0),
      Some(xing) if xing.header().bit_rate_index() == 0 => (0, 0),
      Some(xing) => {
        let next = first.map(|first| {
          let bytes = first.to_bytes();
          [bytes[0], bytes[1], bytes[2]]
        });
        match Unchained::of(xing.header(), xing.as_bytes()).chains(next) {
          true => (audio.saturating_add(1).min(PROBED), xing.len() as u64),
          false => (0, 0),
        }
      }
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
  /// Whether the Xing frame is signed `Xing`: the options state a
  /// variable bit rate, or a frame differed in bit rate from the Xing
  /// frame.
  vbr: bool,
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
    if tagged && !reserves {
      report.push(Uncarried::FrameCount);
      report.push(Uncarried::SeekTable);
      report.push(Uncarried::AudioChecksum);
    }
    if !reserves && !options.encoder.is_none() {
      report.push(Uncarried::Encoder);
    }
    let writer = Self {
      layer: options.layer,
      reserves,
      encoder: options.encoder,
      bit_rate: options.bit_rate,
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
        last: None,
        ended: false,
        at: [0; PROBED as usize],
      },
      free_len: 0,
      free_tail: [0; 3],
      vbr: options.vbr,
      end: [0; ID3V1_LEN],
      audio_crc: 0,
      gapless: None,
      replay_gain: ReplayGain::new(),
      tag_gain,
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
  /// reader can fail to take.
  pub const fn set_gapless(&mut self, gapless: Gapless) {
    self.gapless = Some(gapless);
  }

  /// States the replay gain, for the Xing frame; the last stated before
  /// `finish` is the one written. A stream with no Xing frame reports it
  /// ([`Uncarried::ReplayGain`]).
  pub const fn set_replay_gain(&mut self, replay_gain: ReplayGain) {
    self.replay_gain = replay_gain;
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
    self.vbr |= self
      .xing
      .as_ref()
      .is_some_and(|xing| xing.header().bit_rate_index() != header.bit_rate_index());
    // The first two frames alike to FFmpeg, where it searches for them.
    let masked = header.bits() & MP3_MASK;
    let opening = &mut self.opening;
    if !opens && opening.pair.is_none() && opening.last_at < SEARCHED && opening.last == masked {
      opening.pair = Some(self.frames - 1);
    }
    opening.last = masked;
    opening.last_at = self.audio_len;
    self.probe.take(header, frame, self.frames, self.audio_len);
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
      vbr,
      end,
      audio_crc,
      gapless,
      replay_gain,
      tag_gain,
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
            if (1..Gapless::DECODER_DELAY).contains(&(gapless.padding() as u32)) {
              report.push(Uncarried::PaddingBelowDecoderDelay {
                padding: gapless.padding(),
              });
            }
            Some(gapless)
          }
          None => None,
        };
        frame.fill(&Fields {
          vbr,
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
        // Counted, and taken for a concatenated file's count by FFmpeg:
        // over a pipe, of every stream — it knows no size, and takes it
        // for the largest — and by the file's path where the ID3v1 tag is
        // over a sixteenth of the count. Named.
        report.push(Uncarried::FrameCountUnheeded {
          bytes: bytes as u32,
          by_path: id3v1.is_some() && concatenated_to_ffmpeg(bytes, ID3V1_LEN as u64),
        });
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
        // no frame, the encoder the options named.
        if reserves && !encoder.is_none() {
          report.push(Uncarried::Encoder);
        }
        if let Some(gapless) = gapless {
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
      // and no Xing frame is before them, the end of an ID3v2 tag, which
      // the writer does not hold: named whatever it is.
      let xing = patch.as_ref().map_or(&[][..], |patch| patch.bytes());
      let held = audio_len.min(ID3V1_LEN as u64) as usize;
      let audio = &end[ID3V1_LEN - held..];
      let read = match (xing.len() + held).checked_sub(ID3V1_LEN) {
        Some(start) => xing.iter().skip(start).chain(audio).take(3).eq(b"TAG"),
        None => frames > 0 && head_len > 0,
      };
      if read {
        report.push(Uncarried::AudioReadAsId3v1);
      }
    }
    // FFmpeg takes the file for MPEG audio surely where its probe chains
    // seven frames from where the audio starts, after the ID3v2 tag, the
    // seventh's header within the 1 MiB it reads; or where the tag is all
    // it reads, a tag of 1 MiB or more, which it takes for MPEG audio's
    // by a score of 48. Otherwise it picks at the file's end, by a score
    // of 25 at most, against every other format's — but where a chain from
    // a later frame runs past 200 frames, which scores 50, and is not
    // counted here; or where an earlier round of the probe's bytes ends
    // within the seventh frame before its third run alike its header,
    // where FFmpeg takes the seven frames it read: reported too.
    let xing = patch.as_ref().map(|patch| &patch.frame);
    let tail = id3v1.map(|tag| [tag[0], tag[1], tag[2]]);
    let chained = probe.chained(head_len, xing, first, tail);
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

  /// **V2 — the probe's model stops after the seventh frame.** What a
  /// frame costs is its bytes' reading, and the model reads a frame's only
  /// among the first seven: handed the stream's eighth frame and the
  /// twentieth thousandth with no byte behind their headers — which it
  /// would fault on, read — it chains the seven all the same. So too where
  /// the chain ends before: at a frame of three runs alike its header, the
  /// frame after it read for its header alone, and at a free format one,
  /// not read at all.
  #[test]
  fn v2_the_probes_model_stops_after_the_seventh_frame() {
    let frame = frame();
    let header = FrameHeader::from_bits(u32::from_be_bytes([0xFF, 0xFB, 0x90, 0x00])).unwrap();
    let free = FrameHeader::from_bits(u32::from_be_bytes([0xFF, 0xFB, 0x00, 0x00])).unwrap();
    let new = || Writer::open(&Options::new(Layer::III)).unwrap().0.probe;
    let chained = |probe: Probe| probe.chained(0, None, Some(header), None);
    let at = |index: u64| index * 417;

    let mut probe = new();
    for index in 0..7 {
      probe.take(header, &frame, index, at(index));
      assert_eq!(chained(probe), index as u8 + 1);
    }
    let seven = probe.at;
    for index in (7..20).chain([20_000, 1 << 32]) {
      probe.take(header, &[], index, at(index));
      assert_eq!(chained(probe), PROBED);
    }
    assert_eq!(probe.at, seven, "where the seven start");

    // Three runs alike the header in the second frame: the first is
    // chained, and no more.
    let mut emulating = frame;
    for run in 1..4 {
      emulating[100 * run..100 * run + 4].copy_from_slice(&header.to_bytes());
    }
    let mut probe = new();
    probe.take(header, &frame, 0, at(0));
    probe.take(header, &emulating, 1, at(1));
    for index in 2..20 {
      probe.take(header, &[], index, at(index));
      assert_eq!(chained(probe), 1);
    }

    // A free format frame after one: the one is chained.
    let mut probe = new();
    probe.take(header, &frame, 0, at(0));
    for index in 1..20 {
      probe.take(free, &[], index, at(index));
      assert_eq!(chained(probe), 1);
    }
  }
}
