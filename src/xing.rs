//! The Xing/Info frame and its LAME extension: the first frame of an MP3
//! stream, which states what a reader cannot learn without reading the
//! whole of it.
//!
//! It is a layer III frame of the stream's own version, sample rate and
//! channel count, whose side information is all zeros — so a decoder that
//! does not know it decodes silence — and whose main data holds, after the
//! side information:
//!
//! | offset | bytes | field | here |
//! |---|---|---|---|
//! | 0 | 4 | `Xing`, or `Info` for a constant bit rate | by the frames written |
//! | 4 | 4 | flags: frames, bytes, table of contents, quality | all four |
//! | 8 | 4 | the count of audio frames, this one not among them | counted |
//! | 12 | 4 | the stream's bytes, this frame's among them | counted |
//! | 16 | 100 | the table of contents ([`TOC_ENTRIES`]) | from the bag |
//! | 116 | 4 | the quality indicator | zero |
//! | 120 | 9 | the encoder's short version string | [`Encoder`] |
//! | 129 | 1 | the tag's revision and the recording method | zero, and by [`BitRateKind`]: 1 constant, 2 average, 0 unknown |
//! | 130 | 1 | the lowpass filter | zero: unknown |
//! | 131 | 4 | the peak signal amplitude | [`ReplayGain::peak`] |
//! | 135 | 2 | the radio (track) replay gain | [`ReplayGain::track`] |
//! | 137 | 2 | the audiophile (album) replay gain | [`ReplayGain::album`] |
//! | 139 | 1 | the encoding flags and the ATH type | zero |
//! | 140 | 1 | the ABR or minimal bit rate, in kbit/s | of an average kind the bit rate the options state, in whole kbit/s and at most 255 — of any other, reported ([`Uncarried::AverageBitRate`](crate::Uncarried::AverageBitRate)); else zero: unknown |
//! | 141 | 3 | the encoder delay and padding, twelve bits each | [`Gapless`] |
//! | 144 | 1 | misc | zero |
//! | 145 | 1 | the MP3 gain | zero |
//! | 146 | 2 | the preset and surround information | zero |
//! | 148 | 4 | the music length: the stream's bytes again | counted |
//! | 152 | 2 | the music CRC: [`crc16`](crate::crc::crc16) of the audio frames | summed |
//! | 154 | 2 | the tag CRC: of every byte of this frame before it | summed |
//!
//! The layout is LAME's (`libmp3lame/VbrTag.c`) and the one FFmpeg's MP3
//! muxer writes (`mp3_write_xing` and `mp3_update_xing`,
//! `libavformat/mp3enc.c` 145–286, 400–471 in FFmpeg 9.0.1), which this
//! module follows field by field — the frame's header too: the stream's
//! version and sample rate, stereo or mono by its channel count, no CRC,
//! and every other bit zero (188–192). Where it does otherwise, it says
//! so:
//!
//! | what | FFmpeg 9.0.1 | here | why |
//! |---|---|---|---|
//! | the tag CRC's reach | the frame's first 190 bytes, whatever the stream (465): on past the field's own place, still zero, and past the end of a frame shorter than that | every byte before the field: 190 for MPEG-1's two channels, 175 for its one and for the lower sampling frequencies' two, 167 for their one | LAME's rule (`PutLameVBR`), which LAME's own files keep (the law E1), and the one FFmpeg's own reader checks (`mp3_parse_info_tag`, `mp3dec.c` 289–296): on any other stream than MPEG-1 stereo FFmpeg's writer fails its own reader's check, which then drops the replay gain and the encoder's name |
//! | the frame's bit rate | the nearest to the codec parameters' bit rate, raised until the tag fits (194–220) | the same where the caller states that rate ([`Options::with_bit_rate`](crate::Options::with_bit_rate)); else the first audio frame's, raised until the tag fits | the writer is handed frames, not codec parameters; the two agree on every constant bit rate stream |
//! | the reserved frame, before the patch | the tag with zero counts and a straight-line table (226–277) | an `Info` tag of no flag, and zeros: no count of frames or bytes, no table; its header's original bit set against the first frame's | a stream never patched — over a sink that appends or was moved, or cut before `finish` — reads back, in libmpg123 and in FFmpeg, the frames written, on every path they read by: FFmpeg's reader skips a tag frame only of a count (`mp3dec.c` 350), and decodes a tag of zero counts as a frame of silence where the next frame's header agrees with its own in channel mode, copyright, original and emphasis (`MP3_MASK`, 425) — which the original bit never lets it; and a count of bytes would be false, and taken for the file's length or size (`XingFrame::reserve_len`) |
//! | the encoder's name | the stream's `encoder` tag cut to nine bytes, or `Lavf` (249–259) | what the caller names, or nine zero bytes; a name with a zero before a byte that is not refused by name ([`LameRefusal::EncoderNul`]) | the writer is no part of libavformat, and names nothing the caller did not; FFmpeg's reader hands the string over to its first zero (`mp3dec.c` 296), and would drop the rest |
//! | the recording method and the average bit rate | zeros (262, 266) | the kind stated, or a constant one of frames of one rate ([`Options::with_bit_rate_kind`](crate::Options::with_bit_rate_kind)) | libmpg123 takes zero, unknown, for a variable bit rate beside an encoder string, of a constant stream too |
//! | a delay or padding past 4095 samples | clamped, with a log line (452–459) | refused by name where it is stated ([`LameRefusal`]) | a value written otherwise than stated is a loss |
//! | a first packet's skip below 529 samples | a delay of zero (372) | refused by name ([`LameRefusal::Skip`]) | the tag counts the delay from the decoder's 529, and readers drop `delay + 529`: written as zero, it drops audio the packet kept |
//! | a replay gain past ±51.1 dB | its low nine bits written (437, 444) | refused by name ([`LameRefusal::Gain`]); a gain in hundred-thousandths of a decibel judged as stated, before it is cut ([`LameRefusal::GainMicrobels`]) | the same: 51.19999 dB is past the tag's 51.1, though its tenths are not |
//! | a replay gain finer than a tenth of a decibel | cut to the tenth toward zero (437, 444) | the same, and the part cut kept ([`Gain::cut`]) and reported where the gain is written ([`Uncarried::ReplayGainCut`](crate::Uncarried::ReplayGainCut)) | the tag holds tenths; a value written otherwise than stated is a loss |
//! | a replay gain's originator | none: the three bits are left zero (436–448) | determined automatically, `011`, as LAME writes it (`VbrTag.c` 688 in LAME 4.0), unless the caller says otherwise ([`Originator`]) | zero is the format's word for a gain not set, and mpg123 so takes it: a gain written FFmpeg's way is one it does not apply |
//! | a last packet that states no discard | a padding of zero (374) | [`Gapless::from_skip_samples`] is told a discard, and makes a padding of 529 of a discard of zero | a function of two numbers is not told that one of them was missing. FFmpeg, mpg123 and LAME's decoder trim the same either way (`mp3dec.c` 264); Apple's decoder takes the padding as it is written, and decodes 529 samples more of a file that states zero |
//! | the byte counts past 2³¹ − 1 | signed overflow, undefined (`int32_t size`, 121, 298) | counted in 64 bits, and a frame that would pass the field's 2³² − 1 refused by name | [`FrameRefusal::StreamTooLong`](crate::FrameRefusal::StreamTooLong) |
//!
//! **Where the stream's own frame is too short for the tag**, the Xing
//! frame is of another bit rate than the stream, a constant one too: the
//! tag ends 156 bytes after the side information, and a frame of
//! 16 kbit/s at 8 kHz, or of 32 kbit/s for one channel at 44.1 kHz, is
//! shorter than that. The frame is then of the first higher bit rate
//! that holds the tag — FFmpeg's muxer writes the same, and LAME writes
//! no tag there (the law E1). FFmpeg, MediaInfo and afinfo state such a
//! stream's duration and bit rate by the tag's counts all the same. A
//! reader that takes a constant bit rate stream's rate from its first
//! frame alone does not: ExifTool states the `Info` frame's bit rate for
//! the stream's, and a duration as much too short.
//!
//! # The table of contents
//!
//! A hundred bytes: entry `i` is where, in 256ths of the stream's bytes,
//! the audio `i` percent into its duration lies. A writer cannot know the
//! stream's length while it writes it, and keeps no list that grows with
//! it: it keeps a **bag** of [`BAGS`] byte counts, one every `want` frames,
//! and when the bag is full it drops every second count and doubles
//! `want` — LAME's scheme (`addVbr`), and FFmpeg's (`mp3_xing_add_frame`,
//! `mp3enc.c` 292–316). So the bag always holds between 200 and 399
//! counts evenly spread over the frames so far, and entry `i` is the count
//! at `i` percent of the bag (law X2).

use core::fmt;

use crate::{crc, header::FrameHeader};

/// The entries of the table of contents: one a percent of the duration.
pub const TOC_ENTRIES: usize = 100;

/// The byte counts the bag holds at most: LAME's and FFmpeg's 400.
pub const BAGS: usize = 400;

/// The bytes from the tag's four letters to the end of the LAME extension
/// (`XING_SIZE`, `mp3enc.c` 98).
pub(crate) const TAG_LEN: usize = 156;

/// The longest Xing frame this crate writes: 2880 bytes, the frame of a
/// free format stream of 640 kbit/s at 32 kHz — LAME's highest free
/// format rate at its lowest MPEG-1 sample rate, and the longest tag
/// frame LAME writes. A frame of the table's bit rates is at most half
/// of it: 1440 bytes, of 320 kbit/s at 32 kHz, and of 160 kbit/s at
/// 8 kHz.
pub(crate) const FRAME_LEN_MAX: usize = 2880;

/// Why a value of the LAME extension was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum LameRefusal {
  /// An encoder's short version string past the nine bytes the tag holds.
  #[error("the encoder's short version string is {len} bytes, and the LAME tag holds 9")]
  EncoderLen {
    /// The bytes offered.
    len: usize,
  },
  /// An encoder delay past the twelve bits the tag holds.
  #[error("an encoder delay of {samples} samples is past the 4095 the LAME tag holds")]
  Delay {
    /// The samples offered.
    samples: u32,
  },
  /// A first packet's skip below the decoder's own 529 samples, which
  /// the tag cannot state: its delay counts the samples past those 529,
  /// and every reader drops `delay + 529` (see [`Gapless`]). FFmpeg's
  /// muxer writes a delay of zero for it, and its readers drop
  /// `529 − samples` samples of audio more than the packet skipped.
  #[error(
    "a skip of {samples} samples is below the 529 of the decoder's delay, which the LAME tag \
     counts from"
  )]
  Skip {
    /// The samples the first packet skips.
    samples: u32,
  },
  /// An encoder padding past the twelve bits the tag holds.
  #[error("an encoder padding of {samples} samples is past the 4095 the LAME tag holds")]
  Padding {
    /// The samples offered.
    samples: u32,
  },
  /// A replay gain past the nine bits of tenths of a decibel the tag
  /// holds, either way.
  #[error("a replay gain of {tenths} tenths of a decibel is past the ±511 the LAME tag holds")]
  Gain {
    /// The tenths of a decibel offered.
    tenths: i32,
  },
  /// An encoder's short version string holding a zero before a byte that
  /// is not: FFmpeg's reader hands the string over as a C string, ended
  /// at its first zero (`mp3_parse_info_tag`'s `av_dict_set`,
  /// `libavformat/mp3dec.c` 296 in FFmpeg 9.0.1), and so would drop what
  /// follows it. Zeros that only fill the string out to its nine bytes
  /// are taken.
  #[error(
    "the encoder's short version string holds a zero at byte {at} before a byte that is not, \
     where FFmpeg's reader ends it"
  )]
  EncoderNul {
    /// The first zero's place in the string.
    at: usize,
  },
  /// A replay gain stated in hundred-thousandths of a decibel past the
  /// ±51.1 dB the tag holds (±5,110,000), judged before it is cut to the
  /// tenth: 51.19999 dB is past it, though its tenths are not.
  #[error(
    "a replay gain of {microbels} hundred-thousandths of a decibel is past the ±5110000 the \
     LAME tag holds"
  )]
  GainMicrobels {
    /// The hundred-thousandths of a decibel offered.
    microbels: i32,
  },
}

/// The kind of bit rate an encoder coded at: the LAME extension's recording
/// method, as far as a muxer is told it
/// ([`Options::with_bit_rate_kind`](crate::Options::with_bit_rate_kind)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BitRateKind {
  /// Every frame of one bit rate: LAME's `-b`.
  Constant,
  /// Frames of many, held to an average: LAME's `--abr`.
  Average,
  /// Frames of as many bits as their audio needs: LAME's `-V`.
  Variable,
}

impl fmt::Display for BitRateKind {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(match self {
      Self::Constant => "constant",
      Self::Average => "average",
      Self::Variable => "variable",
    })
  }
}

/// The encoder's short version string: the nine bytes the LAME extension
/// opens with, `LAME3.100` as LAME writes them.
///
/// **Readers gate the gapless fields on it.** FFmpeg's reader takes the
/// encoder delay and padding only from a tag whose string opens with
/// `LAME`, `Lavf` or `Lavc` (`mp3_parse_info_tag`, `libavformat/mp3dec.c`
/// 255–258 in FFmpeg 9.0.1) — [`Encoder::is_heeded`]. Beside any other
/// string, and beside none, it trims nothing: the delay and padding are
/// in the file, and the decoded audio is as long as if they were not.
/// symphonia's reader goes by the same three (`demuxer.rs` 851 of
/// `symphonia-bundle-mp3` 0.6.1), and takes no trim beside another.
/// mpg123, and LAME's own decoder, take them beside any string and trim
/// only the decoder's own 529 samples beside none; Apple's decoder takes
/// them either way.
///
/// This writer names nothing the caller did not ([`Encoder::NONE`] is
/// its default), so a caller that states a delay names the encoder that
/// made it, by its own string: LAME's, or for a muxer fed by libavcodec's
/// encoders the string FFmpeg's own muxer writes of them — the first nine
/// bytes of the stream's `encoder` tag ([`Encoder::truncated`]), which is
/// `Lavc63.1.` for libmp3lame from FFmpeg 9.0, and [`Encoder::LAVF_LAME`]
/// under `-bitexact`. [`Encoder::LAVF`] is FFmpeg's string for a stream
/// it was told no encoder of. A delay or padding stated beside a string
/// FFmpeg and symphonia do not take them under is written, and reported
/// by name
/// ([`Uncarried::GaplessUnheeded`](crate::Uncarried::GaplessUnheeded)).
///
/// **And FFmpeg acts on it alone.** Beside a string it knows, FFmpeg
/// trims whether or not a delay was stated: a frame nobody stated one for
/// holds zeros ([`Gapless::NONE`]), and FFmpeg then drops the decoder's
/// own 529 samples from the start of the audio, as it does for every
/// file its own muxer writes. Beside any other string, and beside none,
/// it drops nothing. mpg123 and LAME's decoder drop those 529 samples of
/// any stream with a Xing frame, whatever the frame names. A finished
/// stream's report names FFmpeg and mpg123 where they do so unasked
/// ([`Uncarried::DecoderDelayTrimmed`](crate::Uncarried::DecoderDelayTrimmed)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Encoder([u8; 9]);

impl Encoder {
  /// No encoder named: nine zero bytes.
  pub const NONE: Self = Self([0; 9]);

  /// What FFmpeg's MP3 muxer writes for a stream that names no encoder:
  /// `Lavf`, and five zero bytes (`mp3enc.c` 259).
  pub const LAVF: Self = Self(*b"Lavf\0\0\0\0\0");

  /// What FFmpeg's MP3 muxer writes for libavcodec's libmp3lame under
  /// `-bitexact`: `Lavf lame` (`mp3enc.c` 251–253).
  pub const LAVF_LAME: Self = Self(*b"Lavf lame");

  /// The string `name`, zero-filled to nine bytes; refused past nine
  /// ([`LameRefusal::EncoderLen`]), and where a zero comes before a byte
  /// that is not, which FFmpeg's reader would end the string at
  /// ([`LameRefusal::EncoderNul`]). Zeros at its end are taken: they are
  /// the filling.
  pub const fn new(name: &[u8]) -> Result<Self, LameRefusal> {
    if name.len() > 9 {
      return Err(LameRefusal::EncoderLen { len: name.len() });
    }
    let mut bytes = [0u8; 9];
    let mut zero = None;
    let mut i = 0;
    while i < name.len() {
      match (name[i], zero) {
        (0, None) => zero = Some(i),
        (0, Some(_)) => {}
        (_, Some(at)) => return Err(LameRefusal::EncoderNul { at }),
        (_, None) => {}
      }
      bytes[i] = name[i];
      i += 1;
    }
    Ok(Self(bytes))
  }

  /// What FFmpeg's muxer makes of a stream's `encoder` tag `name`, a C
  /// string — its bytes to the first zero, or all of it: the first nine
  /// of them, zero-filled; and of `Lavc libmp3lame`, the string
  /// libavcodec's libmp3lame names under `-bitexact`, [`Self::LAVF_LAME`]
  /// (`mp3enc.c` 250–255 in FFmpeg 9.0.1).
  pub const fn truncated(name: &[u8]) -> Self {
    let mut len = 0;
    while len < name.len() && name[len] != 0 {
      len += 1;
    }
    let (name, _) = name.split_at(len);
    if len > 9 && Self::equal(name, b"Lavc libmp3lame") {
      return Self::LAVF_LAME;
    }
    let mut bytes = [0u8; 9];
    let mut i = 0;
    while i < len && i < 9 {
      bytes[i] = name[i];
      i += 1;
    }
    Self(bytes)
  }

  /// Whether `a` and `b` are the same bytes, in a `const fn`.
  const fn equal(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
      return false;
    }
    let mut i = 0;
    while i < a.len() {
      if a[i] != b[i] {
        return false;
      }
      i += 1;
    }
    true
  }

  /// The nine bytes.
  pub const fn as_bytes(&self) -> &[u8; 9] {
    &self.0
  }

  /// Whether no encoder is named.
  pub const fn is_none(&self) -> bool {
    let mut i = 0;
    while i < 9 {
      if self.0[i] != 0 {
        return false;
      }
      i += 1;
    }
    true
  }

  /// Whether mpg123 takes this string for a LAME before 3.95, whose
  /// replay gain was of an 83 dB reference: `LAME`, then a version
  /// `sscanf("%u.%u%s")` reads two numbers of, below 3.95 (`check_lame_tag`,
  /// `src/libmpg123/parse.c` 288–305 in mpg123 1.34.1) — `LAME3.90.`,
  /// `LAME3.9`, but not `LAME3.100` nor `LAME3.95`. The string ends at
  /// its first zero, as C's does.
  pub const fn is_old_lame(&self) -> bool {
    if !matches!(&[self.0[0], self.0[1], self.0[2], self.0[3]], b"LAME") {
      return false;
    }
    // The rest, to the first zero.
    let mut end = 4;
    while end < 9 && self.0[end] != 0 {
      end += 1;
    }
    let Some((major, at)) = scan_unsigned(&self.0, 4, end) else {
      return false;
    };
    if at >= end || self.0[at] != b'.' {
      return false;
    }
    let Some((minor, _)) = scan_unsigned(&self.0, at + 1, end) else {
      return false;
    };
    major < 3 || (major == 3 && minor < 95)
  }

  /// Whether readers heed the delay and padding stated beside this
  /// string: whether it opens with `LAME`, `Lavf` or `Lavc`, which is
  /// FFmpeg's rule (`mp3dec.c` 255–258) and symphonia's, the narrowest of
  /// the readers'.
  pub const fn is_heeded(&self) -> bool {
    matches!(
      &[self.0[0], self.0[1], self.0[2], self.0[3]],
      b"LAME" | b"Lavf" | b"Lavc"
    )
  }
}

impl Default for Encoder {
  fn default() -> Self {
    Self::NONE
  }
}

/// C's `%u` over `bytes[at..end]`: white space, a sign, and one digit or
/// more, as `strtoul` reads them — a value and where the reading stopped,
/// or `None` where there is no digit. Below zero it wraps, as C's
/// unsigned does: anything but zero is then past every version.
const fn scan_unsigned(bytes: &[u8; 9], mut at: usize, end: usize) -> Option<(u64, usize)> {
  while at < end && matches!(bytes[at], b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r') {
    at += 1;
  }
  let negative = at < end && bytes[at] == b'-';
  if at < end && (bytes[at] == b'+' || bytes[at] == b'-') {
    at += 1;
  }
  let start = at;
  let mut value = 0u64;
  while at < end && bytes[at].is_ascii_digit() {
    value = value * 10 + (bytes[at] - b'0') as u64;
    at += 1;
  }
  if at == start {
    return None;
  }
  Some((
    if negative && value > 0 {
      u64::MAX
    } else {
      value
    },
    at,
  ))
}

/// The encoder delay and padding: the samples an encoder put before the
/// audio and after it, which a decoder drops for gapless playback.
///
/// They are the tag's own numbers. A layer III decoder adds a delay of its
/// own, [`Gapless::DECODER_DELAY`] samples, so the samples to drop at the
/// start are `delay + 529`, and at the end `padding − 529`. FFmpeg states
/// the two as a packet's skip samples, the decoder's delay counted in, and
/// its muxer takes it out again: `delay = skip − 529` of the first packet,
/// `padding = discard + 529` of the last, neither below zero
/// (`mp3enc.c` 369–375) — [`Gapless::from_skip_samples`].
///
/// **Stated beside an encoder, or not heeded.** The two numbers are
/// written into every Xing frame, and most readers take them only where
/// the frame names an encoder: FFmpeg and symphonia beside a string that
/// opens with `LAME`, `Lavf` or `Lavc` ([`Encoder::is_heeded`]), mpg123
/// and LAME's decoder beside any string at all
/// ([`Options::with_encoder`](crate::Options::with_encoder)); Apple's
/// decoder takes them beside none too. The options name none unless told
/// to, and a stream whose string FFmpeg and symphonia do not take them
/// beside reports what was stated as written and not heeded
/// ([`Uncarried::GaplessUnheeded`](crate::Uncarried::GaplessUnheeded)).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Gapless {
  delay: u16,
  padding: u16,
}

impl Gapless {
  /// The samples a layer III decoder delays its output by: 528, and one.
  pub const DECODER_DELAY: u32 = 529;

  /// The most either field holds: twelve bits.
  pub const MAX: u32 = 4095;

  /// A delay and a padding of zero, which is what the fields hold in a
  /// frame nobody stated them for.
  ///
  /// The tag has no bit for "not stated": twelve bits each, and no more.
  /// So a delay and padding of zero stated on purpose and none stated at
  /// all are the same file, and FFmpeg, beside an encoder it takes the
  /// fields under ([`Encoder::is_heeded`]), trims by zeros either way:
  /// the decoder's own 529 samples from the start, and nothing from the
  /// end. The writer knows which it was all the same: stated
  /// ([`Writer::set_gapless`](crate::Writer::set_gapless)), these zeros
  /// are reported as any other delay and padding are: where readers will
  /// not take them
  /// ([`Uncarried::GaplessUnheeded`](crate::Uncarried::GaplessUnheeded)),
  /// and as a padding below the decoder's delay
  /// ([`Uncarried::PaddingBelowDecoderDelay`](crate::Uncarried::PaddingBelowDecoderDelay)).
  pub const NONE: Self = Self {
    delay: 0,
    padding: 0,
  };

  /// A delay and a padding, in samples; each refused past 4095
  /// ([`LameRefusal::Delay`], [`LameRefusal::Padding`]).
  pub const fn new(delay: u32, padding: u32) -> Result<Self, LameRefusal> {
    if delay > Self::MAX {
      return Err(LameRefusal::Delay { samples: delay });
    }
    if padding > Self::MAX {
      return Err(LameRefusal::Padding { samples: padding });
    }
    Ok(Self {
      delay: delay as u16,
      padding: padding as u16,
    })
  }

  /// The delay and padding FFmpeg's muxer makes of the samples a stream's
  /// first packet skips and its last discards, the decoder's delay taken
  /// out of the one and put into the other (`mp3enc.c` 369–375); each
  /// refused past 4095, where FFmpeg clamps, and a skip refused below
  /// 529 ([`LameRefusal::Skip`]), where FFmpeg writes a delay of zero and
  /// its readers drop more than was skipped.
  ///
  /// A `discard` of zero is a last packet that says it discards nothing,
  /// and makes a padding of 529. FFmpeg's muxer writes a padding of zero
  /// for a last packet that says nothing at all — no side data — which
  /// this function is not told of: a caller that follows FFmpeg to the
  /// byte there states `Gapless::new(delay, 0)` instead, of which FFmpeg
  /// states a duration 529 samples longer than it decodes, and which is
  /// reported
  /// ([`Uncarried::PaddingBelowDecoderDelay`](crate::Uncarried::PaddingBelowDecoderDelay)).
  /// FFmpeg, mpg123 and LAME's decoder trim the same either way,
  /// `padding − 529` and never below zero (`mp3dec.c` 264); Apple's
  /// decoder takes the padding as it is written, and decodes 529 samples
  /// more of the file that states zero.
  ///
  /// The last packet's discard is known only at the last packet, after
  /// the first was written: the writer takes the last delay and padding
  /// stated before `finish` ([`Writer::set_gapless`](crate::Writer::set_gapless)).
  pub const fn from_skip_samples(skip: u32, discard: u32) -> Result<Self, LameRefusal> {
    let Some(delay) = skip.checked_sub(Self::DECODER_DELAY) else {
      return Err(LameRefusal::Skip { samples: skip });
    };
    // Past `u32` it is past the field as well: the sum saturates and is
    // refused.
    let padding = discard.saturating_add(Self::DECODER_DELAY);
    Self::new(delay, padding)
  }

  /// The encoder delay, in samples.
  pub const fn delay(&self) -> u16 {
    self.delay
  }

  /// The encoder padding, in samples.
  pub const fn padding(&self) -> u16 {
    self.padding
  }

  /// Whether both are zero: what a frame holds where nothing is stated.
  pub const fn is_none(&self) -> bool {
    self.delay == 0 && self.padding == 0
  }
}

/// Who set a replay gain: the three bits a gain's field calls its
/// originator (the Mp3 Info Tag's bytes `$AB`–`$AE`, after the Replay
/// Gain data format).
///
/// **A gain with none is a gain not set.** `000` is the format's word for
/// it, and mpg123 takes it at its word: a gain written so is one it does
/// not apply, whatever its decibels. FFmpeg's muxer writes no originator
/// (`mp3enc.c` 436–448), and its own reader does not look at one
/// (`mp3dec.c` 228–243); LAME writes `011` for the gain it computes
/// (`VbrTag.c` 688 in LAME 4.0). A [`Gain`] is [`Originator::Automatic`]
/// unless told otherwise, so that every reader takes it.
///
/// The encoder string's default, [`Encoder::NONE`], follows the other
/// rule because the two cost different things when wrong: no reader shows
/// an originator, so a gain marked as determined automatically misleads
/// nobody, but FFprobe shows the encoder string as the file's `encoder`,
/// so a default that named one would credit an encoder the writer does
/// not know.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Originator {
  /// Not set: `000`. The field as FFmpeg's muxer writes it — and a gain
  /// that mpg123, reading the field as the format states it, leaves
  /// unapplied.
  Unset,
  /// Set by the artist: `001`.
  Artist,
  /// Set by the user: `010`.
  User,
  /// Determined automatically, by the Replay Gain model: `011`. What LAME
  /// writes, and a [`Gain`]'s default.
  #[default]
  Automatic,
  /// Set by a simple RMS average: `100`.
  RmsAverage,
}

impl Originator {
  /// The three bits.
  pub const fn code(self) -> u8 {
    match self {
      Self::Unset => 0,
      Self::Artist => 1,
      Self::User => 2,
      Self::Automatic => 3,
      Self::RmsAverage => 4,
    }
  }
}

/// One replay gain: tenths of a decibel, to ±51.1 dB, and who set it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Gain {
  tenths: i16,
  /// The hundred-thousandths of a decibel the gain was stated in past
  /// its tenth, which the tag has no place for: zero of a gain stated in
  /// tenths.
  cut: i16,
  originator: Originator,
}

impl Gain {
  /// The most hundred-thousandths of a decibel a gain is, either way:
  /// the tag's ±51.1 dB.
  const MICROBELS_MAX: i32 = 511 * 10_000;

  /// A gain of `tenths` tenths of a decibel, determined automatically
  /// ([`Originator::Automatic`]); refused past ±511
  /// ([`LameRefusal::Gain`]).
  pub const fn from_tenths(tenths: i32) -> Result<Self, LameRefusal> {
    if tenths < -511 || tenths > 511 {
      return Err(LameRefusal::Gain { tenths });
    }
    Ok(Self {
      tenths: tenths as i16,
      cut: 0,
      originator: Originator::Automatic,
    })
  }

  /// The gain libavutil states as `microbels` hundred-thousandths of a
  /// decibel (`AVReplayGain`), refused past ±51.1 dB — ±5,110,000, judged
  /// as stated, before it is cut ([`LameRefusal::GainMicrobels`]). The
  /// tag holds tenths of a decibel: a gain finer than them is cut to the
  /// tenth toward zero, as FFmpeg's muxer cuts it (`mp3enc.c` 437, 444 in
  /// FFmpeg 9.0.1), and the part cut kept ([`Self::cut`]), which the
  /// writer reports where it writes the gain
  /// ([`Uncarried::ReplayGainCut`](crate::Uncarried::ReplayGainCut)).
  /// Determined automatically, as [`Gain::from_tenths`]: FFmpeg's muxer
  /// writes the field with no originator, which [`Originator::Unset`] is
  /// for.
  pub const fn from_microbels(microbels: i32) -> Result<Self, LameRefusal> {
    if microbels < -Self::MICROBELS_MAX || microbels > Self::MICROBELS_MAX {
      return Err(LameRefusal::GainMicrobels { microbels });
    }
    Ok(Self {
      tenths: (microbels / 10_000) as i16,
      cut: (microbels % 10_000) as i16,
      originator: Originator::Automatic,
    })
  }

  /// The gain, in tenths of a decibel.
  pub const fn tenths(&self) -> i16 {
    self.tenths
  }

  /// The hundred-thousandths of a decibel the gain was stated in past
  /// its tenth, of its sign, which the tag does not hold: what
  /// [`Gain::from_microbels`] cut, and zero of a gain stated in tenths.
  pub const fn cut(&self) -> i16 {
    self.cut
  }

  /// Who set the gain.
  pub const fn originator(&self) -> Originator {
    self.originator
  }

  /// Sets who set the gain (consuming builder). [`Originator::Unset`]
  /// makes the field FFmpeg's muxer writes, and a gain mpg123 does not
  /// apply.
  #[must_use]
  pub const fn with_originator(mut self, originator: Originator) -> Self {
    self.originator = originator;
    self
  }

  /// The field: the gain's size in nine bits, its sign, its originator,
  /// and the `name` code — 1 the radio gain, 2 the audiophile.
  const fn field(self, name: u16) -> u16 {
    (self.tenths.unsigned_abs() & 0x1FF)
      | (((self.tenths < 0) as u16) << 9)
      | ((self.originator.code() as u16) << 10)
      | (name << 13)
  }
}

/// The replay gain the LAME extension states: the peak, the track's gain
/// and the album's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct ReplayGain {
  peak: u32,
  track: Option<Gain>,
  album: Option<Gain>,
}

impl ReplayGain {
  /// No peak and no gain.
  pub const fn new() -> Self {
    Self {
      peak: 0,
      track: None,
      album: None,
    }
  }

  /// The peak signal amplitude, in 2⁻²³ of full scale — `1 << 23` is full
  /// scale — as LAME writes it; zero where unknown. FFmpeg hands it over
  /// in hundred-thousandths of full scale, rounded to the nearest, and so
  /// a peak below 42 as unknown, which is reported
  /// ([`Uncarried::ReplayGainPeakUnread`](crate::Uncarried::ReplayGainPeakUnread)).
  pub const fn peak(&self) -> u32 {
    self.peak
  }

  /// The track's gain: the tag's radio replay gain.
  pub const fn track(&self) -> Option<Gain> {
    self.track
  }

  /// The album's gain: the tag's audiophile replay gain.
  pub const fn album(&self) -> Option<Gain> {
    self.album
  }

  /// Sets the peak, in 2⁻²³ of full scale (consuming builder).
  #[must_use]
  pub const fn with_peak(mut self, peak: u32) -> Self {
    self.peak = peak;
    self
  }

  /// Sets the track's gain (consuming builder).
  #[must_use]
  pub const fn with_track(mut self, gain: Gain) -> Self {
    self.track = Some(gain);
    self
  }

  /// Sets the album's gain (consuming builder).
  #[must_use]
  pub const fn with_album(mut self, gain: Gain) -> Self {
    self.album = Some(gain);
    self
  }

  /// Whether it states nothing.
  pub const fn is_empty(&self) -> bool {
    self.peak == 0 && self.track.is_none() && self.album.is_none()
  }

  /// Whether mpg123 leaves a gain of it unapplied, written beside
  /// `encoder`: every gain beside no string, as mpg123 reads the LAME
  /// extension only beside one, and a gain of no originator beside any
  /// (`check_lame_tag`, `src/libmpg123/parse.c` 276, 368 in mpg123
  /// 1.34.1). The peak mpg123 reads in no case, and is counted apart.
  pub(crate) fn unheeded_beside(&self, encoder: Encoder) -> bool {
    let mut gains = self.track.into_iter().chain(self.album);
    if encoder.as_bytes()[0] == 0 {
      gains.next().is_some()
    } else {
      gains.any(|gain| gain.originator == Originator::Unset)
    }
  }

  /// Of the track's gain and the album's, whether mpg123 applies it,
  /// written beside `encoder`: stated, of an originator, beside a string
  /// ([`Self::unheeded_beside`]) — where no ID3v2 `TXXX` of its kind
  /// comes first (`check_lame_tag`, `src/libmpg123/parse.c` 382–389 in
  /// mpg123 1.34.1).
  pub(crate) fn applied_by_mpg123(&self, encoder: Encoder) -> [bool; 2] {
    let named = encoder.as_bytes()[0] != 0;
    [self.track, self.album]
      .map(|gain| named && gain.is_some_and(|gain| gain.originator != Originator::Unset))
  }

  /// Whether mpg123 raises a gain of it by 6 dB, written beside
  /// `encoder`: a gain of the automatic originator beside a string it
  /// takes for a LAME before 3.95 ([`Encoder::is_old_lame`];
  /// `check_lame_tag`, `src/libmpg123/parse.c` 368–373 in mpg123 1.34.1),
  /// of a kind — the track's, the album's — it does not take from an
  /// ID3v2 `TXXX` in its place (`taken`).
  pub(crate) fn raised_beside(&self, encoder: Encoder, taken: [bool; 2]) -> bool {
    encoder.is_old_lame()
      && [self.track, self.album]
        .into_iter()
        .zip(taken)
        .any(|(gain, taken)| {
          !taken && gain.is_some_and(|gain| gain.originator == Originator::Automatic)
        })
  }

  /// Whether it states a gain: the track's or the album's.
  pub(crate) const fn has_gain(&self) -> bool {
    self.track.is_some() || self.album.is_some()
  }

  /// The peak as FFmpeg hands it over beside a gain: in hundred-thousandths
  /// of full scale (`AVReplayGain`), rounded to the nearest
  /// (`av_rescale(v, 100000, 1 << 23)`, `libavformat/mp3dec.c` 224–225 in
  /// FFmpeg 9.0.1) — that API's precision — and zero, its unknown, of a
  /// peak below 42.
  pub(crate) const fn peak_to_ffmpeg(&self) -> u64 {
    (self.peak as u64 * 100_000 + (1 << 22)) >> 23
  }
}

/// The byte the LAME extension holds an average bit rate of `bits` a
/// second in: whole kbit/s, cut, and at most 255, as LAME writes it
/// (`VbrTag.c` 806–809 in LAME 4.0). Of any other rate it is not the rate
/// stated ([`Uncarried::AverageBitRate`](crate::Uncarried::AverageBitRate)).
pub(crate) const fn average_field(bits: u32) -> u8 {
  let kbits = bits / 1000;
  if kbits > u8::MAX as u32 {
    u8::MAX
  } else {
    kbits as u8
  }
}

/// The bag the table of contents is made from: at most [`BAGS`] byte
/// counts, one every `want` frames (see [the module](self)).
#[derive(Debug, Clone)]
pub(crate) struct Bag {
  counts: [u64; BAGS],
  /// The frames between two counts: a power of two.
  want: u64,
  /// The frames since the last count.
  seen: u64,
  /// The counts held.
  pos: usize,
}

impl Bag {
  pub(crate) const fn new() -> Self {
    Self {
      counts: [0; BAGS],
      want: 1,
      seen: 0,
      pos: 0,
    }
  }

  /// One more frame, after which the stream is `size` bytes from the Xing
  /// frame's first (`mp3_xing_add_frame`, `mp3enc.c` 292–316).
  pub(crate) fn push(&mut self, size: u64) {
    self.seen += 1;
    if self.seen != self.want {
      return;
    }
    self.seen = 0;
    self.counts[self.pos] = size;
    self.pos += 1;
    if self.pos == BAGS {
      // Full: keep every second count, and take one every twice as many
      // frames from here.
      for i in (1..BAGS).step_by(2) {
        self.counts[i / 2] = self.counts[i];
      }
      self.want *= 2;
      self.pos = BAGS / 2;
    }
  }

  /// The table of contents of a stream of `total` bytes from the Xing
  /// frame's first (`mp3_update_xing`, `mp3enc.c` 417–423): entry `i` the
  /// count at `i` percent of the bag, in 256ths of `total`, at most 255;
  /// the first entry zero.
  pub(crate) fn toc(&self, total: u64) -> [u8; TOC_ENTRIES] {
    let mut toc = [0u8; TOC_ENTRIES];
    if total == 0 {
      return toc;
    }
    for (i, entry) in toc.iter_mut().enumerate().skip(1) {
      let count = self.counts[i * self.pos / TOC_ENTRIES];
      // A count is of at most `total` bytes, so the quotient is at most
      // 256, and the product is taken in 128 bits.
      let point = (count as u128 * 256 / total as u128) as u64;
      *entry = if point > 255 { 255 } else { point as u8 };
    }
    toc
  }
}

/// What the Xing frame states of a finished stream.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fields {
  /// Whether the frame is signed `Xing`; else `Info`, which states that
  /// its own bit rate is every frame's.
  pub(crate) xing: bool,
  /// The kind of bit rate, or `None` where it is not known.
  pub(crate) kind: Option<BitRateKind>,
  /// The average bit rate an average kind was set to, in bits a second.
  pub(crate) average: Option<u32>,
  /// The audio frames.
  pub(crate) frames: u32,
  /// The stream's bytes, the Xing frame's among them.
  pub(crate) bytes: u32,
  /// The table of contents.
  pub(crate) toc: [u8; TOC_ENTRIES],
  /// The encoder's short version string.
  pub(crate) encoder: Encoder,
  /// The replay gain.
  pub(crate) replay_gain: ReplayGain,
  /// The encoder delay and padding.
  pub(crate) gapless: Gapless,
  /// The CRC-16 of the audio frames.
  pub(crate) audio_crc: u16,
}

/// The Xing frame: reserved before the first audio frame as an `Info`
/// frame that states no count, its header's original bit set against the
/// first frame's ([`Self::reserve_len`]), and filled in once the stream
/// is whole.
#[derive(Debug, Clone)]
pub(crate) struct XingFrame {
  /// The frame's header, which its first four bytes are.
  header: FrameHeader,
  bytes: [u8; FRAME_LEN_MAX],
  /// The frame's length.
  len: usize,
  /// Where the tag's four letters lie: after the header and the side
  /// information.
  tag_at: usize,
}

impl XingFrame {
  /// The bits the frame's header takes from the first audio frame's: the
  /// sync word, the version and the sample rate. Its layer is III, and
  /// its channel mode stereo or mono by the frame's channel count; every
  /// other bit is zero, as FFmpeg writes it (`mp3enc.c` 188–192).
  const KEPT: u32 = 0xFFF8_0C00;

  /// Layer III, and the protection bit set: no CRC follows the header,
  /// so the tag lies where every reader looks for it.
  const LAYER3_UNPROTECTED: u32 = (1 << 17) | (1 << 16);

  /// The channel mode of one channel.
  const MONO: u32 = 3 << 6;

  /// The channel mode's two bits, which a free format stream's Xing frame
  /// keeps ([`Self::free`]).
  const MODE_BITS: u32 = 3 << 6;

  /// The original bit: the one the reserved frame's header sets against
  /// the stream's first frame's ([`Self::reserve_len`]).
  const ORIGINAL: u32 = 1 << 2;

  /// The header of the Xing frame of the stream `first` opens: of its
  /// version, sample rate and channel count, at the lowest bit rate that
  /// holds the tag — counted up from the rate nearest `nominal`, the
  /// stream's stated bit rate, or where none is stated from `first`'s
  /// own (`mp3enc.c` 194–220). `None` where no rate's frame holds the
  /// tag — which is no stream's (law X1).
  pub(crate) fn header_for(first: FrameHeader, nominal: Option<u32>) -> Option<FrameHeader> {
    let mode = if first.channels() == 1 { Self::MONO } else { 0 };
    let base = (first.bits() & Self::KEPT) | Self::LAYER3_UNPROTECTED | mode;
    let at = |index: u32| FrameHeader::from_bits(base | (index << 12)).ok();
    let start = match nominal {
      // The first of the nearest, as FFmpeg's search keeps it.
      Some(nominal) => (1..15).min_by_key(|&index| {
        let rate = at(index).and_then(FrameHeader::bit_rate).unwrap_or(0);
        (rate as i64 - nominal as i64).unsigned_abs()
      })?,
      None => (first.bit_rate_index() as u32).clamp(1, 14),
    };
    (start..15).find_map(|index| {
      let header = at(index)?;
      let needed = 4 + header.side_info_len() + TAG_LEN;
      (header.frame_len()? as usize >= needed).then_some(header)
    })
  }

  /// The frame reserved, of `header`, before the stream's first frame
  /// `first` ([`Self::reserve_len`]).
  pub(crate) fn reserve(header: FrameHeader, first: FrameHeader) -> Option<Self> {
    Self::reserve_len(header, header.frame_len()? as u64, first)
  }

  /// The Xing frame of the free format stream `first` opens, whose frames
  /// are `len` bytes but for their padding: of `first`'s version, sample
  /// rate and channel mode, unprotected, at no stated bit rate, and `len`
  /// bytes long — the frame LAME writes of a free format stream
  /// (`--freeformat`, LAME 4.0). `None` where no such frame holds the tag,
  /// or is longer than [`FRAME_LEN_MAX`].
  ///
  /// A reader finds a free format frame's length once, from the first
  /// frame's header to the next of the same version, layer, bit rate
  /// index, sample rate and channel mode (`guess_freeformat_framesize`
  /// and `HDR_SAMEMASK`, `src/libmpg123/parse.c` 737–766 and
  /// `mpeghead.h` 81 in mpg123 1.34.1), and takes every frame after it
  /// for that long, and a slot more where padded. So the Xing frame
  /// keeps the channel mode's two bits, unlike a Xing frame of a stated
  /// bit rate, and is unpadded and of the frames' own length.
  pub(crate) fn free(first: FrameHeader, len: u64) -> Option<Self> {
    let base = first.bits() & (Self::KEPT | Self::MODE_BITS);
    let header = FrameHeader::from_bits(base | Self::LAYER3_UNPROTECTED).ok()?;
    Self::reserve_len(header, len, first)
  }

  /// The frame reserved, of `header` and `len` bytes, before the
  /// stream's first frame `first`: an `Info` tag of no flag — no count of
  /// frames or bytes, no table, no LAME extension — and zeros elsewhere,
  /// the side information among them; and its header's original bit set
  /// against `first`'s.
  ///
  /// It is what a stream never patched holds — one cut before `finish`,
  /// or whose sink was moved before it — and both readers decode none of
  /// it, on every path they read a file by:
  ///
  /// - libmpg123 takes any `Info` frame of layer III for a tag frame
  ///   (`check_lame_tag`, `src/libmpg123/parse.c` 618 in mpg123 1.34.1),
  ///   and the writer reserves no frame of another layer.
  /// - FFmpeg takes a tag frame only of a count of frames or bytes
  ///   (`mp3_parse_vbr_tags`, `libavformat/mp3dec.c` 350 in FFmpeg
  ///   9.0.1). Of none, it takes the stream from the first two frames in
  ///   a row whose headers agree in what it compares (`MP3_MASK`,
  ///   `mpegaudiodecheader.h` 33; `mp3dec.c` 425) — the original bit
  ///   among it — and skips what is before them as junk: this frame,
  ///   whose original bit is never the next frame's.
  ///
  /// It states no count, for every count it could state of a stream not
  /// finished is false, and readers act on one: a count of bytes
  /// libmpg123 takes for the file's length where it does not know it —
  /// fed, say (`parse.c` 231–232) — and FFmpeg for the file's size where
  /// it seeks fast (`mp3_seek`, `mp3dec.c` 562–590).
  ///
  /// It is signed `Info`, not `Xing`, though the stream may prove of a
  /// variable bit rate: libmpg123 takes a `Xing` frame for a variable bit
  /// rate (`parse.c` 182) and hands that over (`mpg123_info2`'s `vbr`,
  /// `MPG123_VBR`) whatever the frames, where of an `Info` frame, as of no
  /// tag frame, it states a constant one (`MPG123_CBR`, `frame.c` 528) —
  /// what it states of the frames written whole (law B21). Otherwise the
  /// two read alike: libmpg123's samples, lengths and seeks, by its path
  /// and fed; FFmpeg's samples, duration and seeks, default
  /// and fast; symphonia's packets, counts and seeks. FFmpeg takes an
  /// `Info` tag for a constant bit rate (`mp3dec.c` 183) even where it
  /// then refuses it for want of a count (350), and so, of a stream never
  /// patched, its fast seek does not warn that it scales the target by the
  /// file's size ("Using scaling to seek VBR MP3; may be imprecise.", 582):
  /// it seeks the same either way, the warning a log line only.
  ///
  /// Of the bits FFmpeg compares — the channel mode, the copyright, the
  /// original and the emphasis bits — the copyright and the original bits
  /// alone change neither how the frame is decoded nor how long its side
  /// information is; the original bit is the one set. It is the
  /// reservation's alone: the patch is the frame whole, its header among
  /// it, so a finished stream's Xing frame is of `header` as it was. A
  /// reader that knows no `Info` frame decodes the reservation as one
  /// frame of silence, as it would of LAME's or FFmpeg's own reservation
  /// — and so would FFmpeg, were its search for two frames alike ever to
  /// compare less.
  ///
  /// The readers then decode the frames written, no more and no fewer,
  /// and state the time by an estimate of their own (law B21).
  fn reserve_len(header: FrameHeader, len: u64, first: FrameHeader) -> Option<Self> {
    let tag_at = 4 + header.side_info_len();
    if len > FRAME_LEN_MAX as u64 || ((tag_at + TAG_LEN) as u64) > len {
      return None;
    }
    let mut bytes = [0u8; FRAME_LEN_MAX];
    let reserved = (header.bits() & !Self::ORIGINAL) | (!first.bits() & Self::ORIGINAL);
    bytes[..4].copy_from_slice(&reserved.to_be_bytes());
    bytes[tag_at..tag_at + 4].copy_from_slice(b"Info");
    Some(Self {
      header,
      bytes,
      len: len as usize,
      tag_at,
    })
  }

  /// The frame's header.
  pub(crate) const fn header(&self) -> FrameHeader {
    self.header
  }

  /// The frame's bytes: as reserved, or as filled.
  pub(crate) fn as_bytes(&self) -> &[u8] {
    &self.bytes[..self.len]
  }

  /// The frame's length.
  pub(crate) const fn len(&self) -> usize {
    self.len
  }

  /// Fills the frame in (see [the module](self) for each field's place).
  pub(crate) fn fill(&mut self, fields: &Fields) {
    // The header as it is, its original bit the reservation's no more.
    self.bytes[..4].copy_from_slice(&self.header.to_bytes());
    let tag_at = self.tag_at;
    let tag = &mut self.bytes[tag_at..tag_at + TAG_LEN];
    tag[..4].copy_from_slice(if fields.xing { b"Xing" } else { b"Info" });
    // Frames, bytes, table of contents, quality.
    tag[4..8].copy_from_slice(&0x0000_000Fu32.to_be_bytes());
    tag[8..12].copy_from_slice(&fields.frames.to_be_bytes());
    tag[12..16].copy_from_slice(&fields.bytes.to_be_bytes());
    tag[16..116].copy_from_slice(&fields.toc);
    // 116..120, the quality, stays zero.
    tag[120..129].copy_from_slice(fields.encoder.as_bytes());
    // 129: revision 0, and the method. The format's numbers for a variable
    // one, 3 to 6, each name an algorithm of LAME's, which nobody stated:
    // it is zero, unknown, as is a kind not known. 130, the lowpass, stays
    // zero.
    tag[129] = match fields.kind {
      Some(BitRateKind::Constant) => 1,
      Some(BitRateKind::Average) => 2,
      Some(BitRateKind::Variable) | None => 0,
    };
    tag[131..135].copy_from_slice(&fields.replay_gain.peak.to_be_bytes());
    if let Some(gain) = fields.replay_gain.track {
      tag[135..137].copy_from_slice(&gain.field(1).to_be_bytes());
    }
    if let Some(gain) = fields.replay_gain.album {
      tag[137..139].copy_from_slice(&gain.field(2).to_be_bytes());
    }
    // 139 stays zero, and 140 but for an average stated.
    tag[140] = fields.average.map_or(0, average_field);
    let delays = ((fields.gapless.delay as u32) << 12) | fields.gapless.padding as u32;
    tag[141..144].copy_from_slice(&delays.to_be_bytes()[1..]);
    // 144 to 147 stay zero.
    tag[148..152].copy_from_slice(&fields.bytes.to_be_bytes());
    tag[152..154].copy_from_slice(&fields.audio_crc.to_be_bytes());
    // The tag's own CRC: of every byte of the frame before it.
    let before = tag_at + TAG_LEN - 2;
    let tag_crc = crc::crc16(0, &self.bytes[..before]);
    self.bytes[before..before + 2].copy_from_slice(&tag_crc.to_be_bytes());
  }
}

#[cfg(test)]
mod tests {
  use std::vec::Vec;

  use proptest::prelude::*;

  use super::*;
  use crate::header::{Layer, Version};

  /// Every layer III header a stream can open with: each version, sample
  /// rate, bit rate, channel mode and protection.
  fn layer3_headers() -> impl Iterator<Item = FrameHeader> {
    (0..4u32).flat_map(|version| {
      (0..3u32).flat_map(move |rate| {
        (1..15u32).flat_map(move |bit_rate| {
          (0..4u32).flat_map(move |mode| {
            (0..2u32).filter_map(move |protection| {
              FrameHeader::from_bits(
                0xFFE0_0000
                  | (version << 19)
                  | (1 << 17)
                  | (protection << 16)
                  | (bit_rate << 12)
                  | (rate << 10)
                  | (mode << 6),
              )
              .ok()
            })
          })
        })
      })
    })
  }

  /// **X1 — every layer III stream has a frame that holds the tag, and
  /// its header is the one FFmpeg writes.** For each header a stream can
  /// open with, and each bit rate a caller may state for it or none, the
  /// Xing frame's header is of the stream's version, sample rate and
  /// channel count — stereo or mono, unprotected, unpadded, every other
  /// bit zero — at the lowest bit rate that holds the tag, counted up
  /// from the rate nearest the one stated, or from the stream's own; and
  /// no longer than the frame the writer keeps.
  #[test]
  fn x1_every_layer3_stream_has_a_frame_that_holds_the_tag() {
    // Miri walks a sample: it takes seconds over each header.
    let step = if cfg!(miri) { 53 } else { 1 };
    let mut seen = 0;
    for first in layer3_headers().step_by(step) {
      seen += 1;
      let rates = [8_000, 32_000, 128_000, 320_000];
      let stated = [0, 1, 20_000, 96_000, 136_000, 1_000_000, u32::MAX];
      let nominals =
        core::iter::once(None).chain(rates.iter().chain(&stated).map(|&rate| Some(rate)));
      for nominal in nominals {
        let header = XingFrame::header_for(first, nominal).expect("a rate that fits");
        assert_eq!(header.layer(), Layer::III);
        assert_eq!(header.version(), first.version());
        assert_eq!(header.sample_rate(), first.sample_rate());
        assert_eq!(header.channels(), first.channels());
        assert!(!header.is_protected() && !header.has_padding());
        // The sync word, the version, the layer, no CRC, the bit rate,
        // the sample rate and the mode's two bits — both or neither.
        assert_eq!(header.bits() & !0xFFFF_FCC0, 0, "{header:?}");
        assert!(matches!(header.bits() >> 6 & 3, 0 | 3), "{header:?}");

        let with = |index: u8| {
          FrameHeader::from_bits((header.bits() & !(0xF << 12)) | ((index as u32) << 12)).unwrap()
        };
        // Where the count starts: the first of the rates nearest the one
        // stated, by a search written out; or the stream's own.
        let start = match nominal {
          Some(nominal) => {
            let error = |index: u8| (with(index).bit_rate().unwrap() as i64 - nominal as i64).abs();
            let least = (1..15).map(error).min().unwrap();
            (1..15).find(|&index| error(index) == least).unwrap()
          }
          None => first.bit_rate_index(),
        };
        assert!(header.bit_rate_index() >= start, "{header:?} from {start}");
        let needed = 4 + header.side_info_len() + TAG_LEN;
        let len = header.frame_len().unwrap() as usize;
        assert!(len >= needed && len <= FRAME_LEN_MAX, "{header:?}: {len}");
        // No lower rate from the start up would have held it.
        for index in start..header.bit_rate_index() {
          assert!((with(index).frame_len().unwrap() as usize) < needed);
        }
        // Of a first frame not marked original, and of one marked so.
        let marked = FrameHeader::from_bits(first.bits() | XingFrame::ORIGINAL).unwrap();
        for first in [first, marked] {
          let frame = XingFrame::reserve(header, first).expect("reserved");
          assert_eq!(frame.len(), len);
          // The header but for its original bit, set against the first
          // frame's: so FFmpeg never finds the two alike (`MP3_MASK`).
          let reserved = u32::from_be_bytes(*frame.as_bytes().first_chunk().unwrap());
          assert_eq!(
            reserved ^ header.bits(),
            !first.bits() & XingFrame::ORIGINAL,
            "{first:?}"
          );
          assert_ne!((reserved ^ first.bits()) & 0xFFFE_0CCF, 0, "{first:?}");
          // An `Info` tag of no flag, and zeros elsewhere.
          let at = frame.tag_at;
          assert_eq!(&frame.as_bytes()[at..at + 4], b"Info", "{header:?}");
          assert!(
            frame.as_bytes()[4..at]
              .iter()
              .chain(&frame.as_bytes()[at + 4..])
              .all(|&byte| byte == 0),
            "{header:?}"
          );
        }
      }
    }
    // 3 versions × 3 sample rates × 14 bit rates × 4 modes × 2.
    assert_eq!(seen, (3 * 3 * 14 * 4 * 2usize).div_ceil(step));
    // The tag's place, by version and channels (`xing_offtbl`).
    let at = |bytes| {
      let first = FrameHeader::parse(bytes).unwrap();
      XingFrame::reserve(XingFrame::header_for(first, None).unwrap(), first)
        .unwrap()
        .tag_at
    };
    assert_eq!(at([0xFF, 0xFB, 0x90, 0x00]), 4 + 32);
    assert_eq!(at([0xFF, 0xFB, 0x90, 0xC0]), 4 + 17);
    assert_eq!(at([0xFF, 0xF3, 0x90, 0x00]), 4 + 17);
    assert_eq!(at([0xFF, 0xF3, 0x90, 0xC0]), 4 + 9);
    // A joint stereo frame with its extension, its copyright and original
    // bits and an emphasis, protected: the Xing frame keeps none of them.
    let first = FrameHeader::parse([0xFF, 0xE2, 0x92, 0x7F]).unwrap();
    let header = XingFrame::header_for(first, None).unwrap();
    assert_eq!(header.version(), Version::Mpeg25);
    assert_eq!(header.to_bytes(), [0xFF, 0xE3, 0x90, 0x00]);
    // FFmpeg's own, for libmp3lame's variable bit rate at 48 kHz: no rate
    // stated, so from the lowest, and 64 kbit/s is the first whose 192
    // bytes hold the tag (`mp3enc.c` 194–220).
    let first = FrameHeader::parse([0xFF, 0xFB, 0xB4, 0x64]).unwrap();
    let header = XingFrame::header_for(first, Some(0)).unwrap();
    assert_eq!(header.to_bytes(), [0xFF, 0xFB, 0x54, 0x00]);
    assert_eq!(header.frame_len(), Some(192));
  }

  /// The table the bag should make, from the whole list a writer does not
  /// keep: with `want` the lowest power of two that leaves fewer than
  /// [`BAGS`] counts, count `k` is the stream's size after `(k + 1) × want`
  /// frames.
  fn model(sizes: &[u64]) -> [u8; TOC_ENTRIES] {
    let mut want = 1;
    while sizes.len() / want >= BAGS {
      want *= 2;
    }
    let pos = sizes.len() / want;
    let total = *sizes.last().unwrap_or(&0);
    let mut toc = [0u8; TOC_ENTRIES];
    if pos == 0 {
      return toc;
    }
    for (i, entry) in toc.iter_mut().enumerate().skip(1) {
      let count = sizes[(i * pos / TOC_ENTRIES + 1) * want - 1];
      *entry = (count as u128 * 256 / total as u128).min(255) as u8;
    }
    toc
  }

  proptest! {
    #![proptest_config(ProptestConfig {
      cases: if cfg!(miri) { 2 } else { 64 },
      failure_persistence: None,
      ..ProptestConfig::default()
    })]

    /// **X2 — the bag is every `want`-th frame's count, whatever the
    /// stream's length.** For any run of frame lengths, the table the
    /// 400-entry bag makes is the table made from the whole list of the
    /// stream's sizes; it starts at zero and never falls.
    #[test]
    fn x2_the_bag_is_every_wantth_frames_count(
      lens in proptest::collection::vec(24u64..1441, 0..if cfg!(miri) { 500 } else { 4000 }),
      xing in 169u64..1441,
    ) {
      let mut bag = Bag::new();
      let mut size = xing;
      let mut sizes = Vec::with_capacity(lens.len());
      for len in &lens {
        size += len;
        bag.push(size);
        sizes.push(size);
      }
      let toc = bag.toc(size);
      prop_assert_eq!(toc, model(&sizes));
      prop_assert_eq!(toc[0], 0);
      prop_assert!(toc.windows(2).all(|pair| pair[0] <= pair[1]), "it never falls");
      prop_assert!(bag.pos < BAGS);
      prop_assert!(bag.want.is_power_of_two());
    }
  }

  /// **X3 — the bag holds 400 counts, however long the stream.** Past
  /// 400 frames it keeps between 200 and 399, and every count it holds is
  /// one the stream passed.
  #[test]
  fn x3_the_bag_holds_400_counts_however_long_the_stream() {
    let frames = if cfg!(miri) { 1_300 } else { 1_000_000 };
    let mut bag = Bag::new();
    for frame in 1..=frames {
      bag.push(frame * 417);
      if frame >= BAGS as u64 {
        assert!(
          (BAGS / 2..BAGS).contains(&bag.pos),
          "frame {frame}: {}",
          bag.pos
        );
      }
    }
    for (k, &count) in bag.counts[..bag.pos].iter().enumerate() {
      assert_eq!(count, (k as u64 + 1) * bag.want * 417);
    }
    // A stream of one length a frame is a straight line.
    let toc = bag.toc(frames * 417);
    for (i, &entry) in toc.iter().enumerate().skip(1) {
      let exact = i as f64 * 2.56;
      assert!(
        (entry as f64 - exact).abs() <= 2.56 + 1.0,
        "entry {i}: {entry}"
      );
    }
  }

  /// **X4 — each value of the extension is taken whole or refused by
  /// name.**
  #[test]
  fn x4_each_value_is_taken_whole_or_refused_by_name() {
    assert_eq!(Encoder::new(b"LAME3.100").unwrap().as_bytes(), b"LAME3.100");
    assert_eq!(Encoder::new(b"Lavf").unwrap(), Encoder::LAVF);
    assert_eq!(Encoder::new(b"").unwrap(), Encoder::NONE);
    assert!(Encoder::NONE.is_none() && !Encoder::LAVF.is_none());
    assert_eq!(
      Encoder::new(b"LAME3.100.1"),
      Err(LameRefusal::EncoderLen { len: 11 })
    );
    assert_eq!(
      Encoder::truncated(b"Lavc62.11.100 libmp3lame").as_bytes(),
      b"Lavc62.11"
    );
    // A zero before a byte that is not is refused, at the first zero:
    // FFmpeg's reader ends the string there. Zeros filling it out are
    // taken.
    assert_eq!(
      Encoder::new(b"LAME\0TAIL"),
      Err(LameRefusal::EncoderNul { at: 4 })
    );
    assert_eq!(
      Encoder::new(b"\0\0A"),
      Err(LameRefusal::EncoderNul { at: 0 })
    );
    assert_eq!(
      Encoder::new(b"LAME\0\0").map(|encoder| *encoder.as_bytes()),
      Ok(*b"LAME\0\0\0\0\0")
    );
    assert_eq!(Encoder::new(b"Lavf\0\0\0\0\0"), Ok(Encoder::LAVF));
    // FFmpeg's muxer reads the `encoder` tag as a C string, and names
    // libmp3lame under `-bitexact` its own way.
    assert_eq!(
      Encoder::truncated(b"LAME\0TAIL"),
      Encoder::new(b"LAME").unwrap()
    );
    assert_eq!(Encoder::truncated(b"Lavc libmp3lame"), Encoder::LAVF_LAME);
    assert_eq!(
      Encoder::truncated(b"Lavc libmp3lame\0x").as_bytes(),
      Encoder::LAVF_LAME.as_bytes()
    );
    assert_eq!(
      Encoder::truncated(b"Lavc libm"),
      Encoder::new(b"Lavc libm").unwrap()
    );

    let gapless = Gapless::new(576, 1_200).unwrap();
    assert_eq!((gapless.delay(), gapless.padding()), (576, 1_200));
    assert!(Gapless::new(4095, 4095).is_ok());
    assert_eq!(
      Gapless::new(4096, 0),
      Err(LameRefusal::Delay { samples: 4096 })
    );
    assert_eq!(
      Gapless::new(0, 4096),
      Err(LameRefusal::Padding { samples: 4096 })
    );
    // FFmpeg's skip samples: the decoder's 529 out of the one, into the
    // other; a skip below 529 refused, as no delay states it, and each
    // boundary taken whole.
    assert_eq!(
      Gapless::from_skip_samples(1105, 671),
      Gapless::new(576, 1_200)
    );
    assert_eq!(Gapless::from_skip_samples(529, 0), Gapless::new(0, 529));
    for skip in [0, 100, 528] {
      assert_eq!(
        Gapless::from_skip_samples(skip, 0),
        Err(LameRefusal::Skip { samples: skip })
      );
    }
    assert_eq!(
      Gapless::from_skip_samples(529 + 4095, 4095 - 529),
      Gapless::new(4095, 4095)
    );
    assert_eq!(
      Gapless::from_skip_samples(529 + 4096, 0),
      Err(LameRefusal::Delay { samples: 4096 })
    );
    assert_eq!(
      Gapless::from_skip_samples(529, 4095 - 528),
      Err(LameRefusal::Padding { samples: 4096 })
    );
    assert_eq!(
      Gapless::from_skip_samples(529, u32::MAX),
      Err(LameRefusal::Padding { samples: u32::MAX })
    );

    // The name, the originator — determined automatically, unless told —
    // the sign and the tenths.
    assert_eq!(
      Gain::from_tenths(-65).unwrap().field(1),
      0x2000 | 0x0C00 | 0x200 | 65
    );
    assert_eq!(
      Gain::from_tenths(12).unwrap().field(2),
      0x4000 | 0x0C00 | 12
    );
    for (originator, code) in [
      (Originator::Unset, 0),
      (Originator::Artist, 1),
      (Originator::User, 2),
      (Originator::Automatic, 3),
      (Originator::RmsAverage, 4),
    ] {
      let gain = Gain::from_tenths(-65).unwrap().with_originator(originator);
      assert_eq!(gain.originator(), originator);
      assert_eq!(gain.field(1), 0x2000 | (code << 10) | 0x200 | 65);
      assert_eq!(gain.tenths(), -65);
    }
    assert_eq!(
      Gain::from_microbels(-650_000).unwrap().originator(),
      Originator::Automatic
    );
    assert_eq!(Gain::from_microbels(-649_999).unwrap().tenths(), -64);
    // Hundred-thousandths of a decibel are judged as stated, before they
    // are cut: ±51.1 dB taken, a hundred-thousandth past it refused —
    // 51.19999 dB too, whose tenths are 511 — and what is cut kept, of
    // its sign; a gain of whole tenths cuts nothing.
    for microbels in [5_110_000, -5_110_000] {
      let gain = Gain::from_microbels(microbels).unwrap();
      assert_eq!(
        (gain.tenths(), gain.cut()),
        ((microbels / 10_000) as i16, 0)
      );
      assert_eq!(gain, Gain::from_tenths(microbels / 10_000).unwrap());
    }
    for microbels in [
      5_110_001,
      -5_110_001,
      5_119_999,
      -5_119_999,
      i32::MAX,
      i32::MIN,
    ] {
      assert_eq!(
        Gain::from_microbels(microbels),
        Err(LameRefusal::GainMicrobels { microbels })
      );
    }
    for (microbels, tenths, cut) in [
      (-649_999, -64, -9_999),
      (123_456, 12, 3_456),
      (5_109_999, 510, 9_999),
      (-1, 0, -1),
    ] {
      let gain = Gain::from_microbels(microbels).unwrap();
      assert_eq!((gain.tenths(), gain.cut()), (tenths, cut));
      assert_eq!(
        gain.field(1),
        Gain::from_tenths(tenths.into()).unwrap().field(1)
      );
    }
    assert_eq!(Gain::from_tenths(-65).unwrap().cut(), 0);
    assert_eq!(
      Gain::from_tenths(512),
      Err(LameRefusal::Gain { tenths: 512 })
    );
    assert_eq!(
      Gain::from_tenths(-512),
      Err(LameRefusal::Gain { tenths: -512 })
    );
    assert!(ReplayGain::new().is_empty());
    assert!(!ReplayGain::new().with_peak(1).is_empty());
  }

  /// **X5 — a filled frame holds each field at its place, and a tag CRC
  /// of every byte before it** — every byte of it the fields' and the
  /// header's, whatever the frame held as reserved, its header's original
  /// bit among it: the same as of a frame reserved of zeros, header and
  /// all; and its header the Xing frame's own, of whatever first frame.
  #[test]
  fn x5_a_filled_frame_holds_each_field_at_its_place() {
    for (first, tag_at) in [
      ([0xFF, 0xFB, 0x90, 0x64], 36usize),
      ([0xFF, 0xFB, 0x90, 0x00], 36),
      ([0xFF, 0xFB, 0x90, 0xC4], 21),
      ([0xFF, 0xF3, 0x80, 0x44], 21),
      ([0xFF, 0xF2, 0x80, 0xC0], 13),
      ([0xFF, 0xE3, 0x80, 0xC4], 13),
    ] {
      let first = FrameHeader::parse(first).unwrap();
      let header = XingFrame::header_for(first, None).unwrap();
      let mut frame = XingFrame::reserve(header, first).unwrap();
      // As reserved, the header's original bit is the first frame's
      // turned over.
      assert_eq!(
        frame.as_bytes()[3] ^ header.to_bytes()[3],
        !first.to_bytes()[3] & 0x04,
        "{first:?}"
      );
      let mut toc = [0u8; TOC_ENTRIES];
      for (i, entry) in toc.iter_mut().enumerate() {
        *entry = (i * 2) as u8;
      }
      let fields = Fields {
        xing: true,
        kind: Some(BitRateKind::Average),
        average: Some(160_000),
        frames: 0x0102_0304,
        bytes: 0x0506_0708,
        toc,
        encoder: Encoder::new(b"LAME3.100").unwrap(),
        replay_gain: ReplayGain::new()
          .with_peak(0x0A0B_0C0D)
          .with_track(Gain::from_tenths(-65).unwrap())
          .with_album(
            Gain::from_tenths(31)
              .unwrap()
              .with_originator(Originator::Unset),
          ),
        gapless: Gapless::new(576, 1_200).unwrap(),
        audio_crc: 0xBEEF,
      };
      let mut zeros = frame.clone();
      zeros.bytes.fill(0);
      frame.fill(&fields);
      zeros.fill(&fields);
      assert_eq!(frame.as_bytes(), zeros.as_bytes());
      let bytes = frame.as_bytes();
      assert_eq!(bytes[..4], header.to_bytes(), "{first:?}");
      let tag = &bytes[tag_at..tag_at + TAG_LEN];
      assert!(
        bytes[4..tag_at].iter().all(|&byte| byte == 0),
        "the side information"
      );
      assert_eq!(&tag[..4], b"Xing");
      assert_eq!(tag[4..8], [0, 0, 0, 0x0F]);
      assert_eq!(tag[8..12], [1, 2, 3, 4]);
      assert_eq!(tag[12..16], [5, 6, 7, 8]);
      assert_eq!(tag[16..116], toc);
      assert_eq!(tag[116..120], [0; 4]);
      assert_eq!(&tag[120..129], b"LAME3.100");
      // Average, the method 2; and the lowpass, zero.
      assert_eq!(tag[129..131], [2, 0]);
      assert_eq!(tag[131..135], [0x0A, 0x0B, 0x0C, 0x0D]);
      // The radio gain, determined automatically; the audiophile, with
      // the originator FFmpeg's muxer writes: none.
      assert_eq!(
        tag[135..137],
        (0x2000u16 | 0x0C00 | 0x200 | 65).to_be_bytes()
      );
      assert_eq!(tag[137..139], (0x4000u16 | 31).to_be_bytes());
      // The average of 160 kbit/s; and of others, of no frame header's
      // rate, the whole kbit/s, below a part of one, and 255 past it.
      assert_eq!(tag[139..141], [0, 160]);
      for (stated, held) in [
        (145_000, 145),
        (145_500, 145),
        (255_000, 255),
        (280_000, 255),
        (999, 0),
      ] {
        let mut other = frame.clone();
        other.fill(&Fields {
          average: Some(stated),
          ..fields
        });
        assert_eq!(other.as_bytes()[tag_at + 140], held, "{stated}");
        assert_eq!(average_field(stated), held, "{stated}");
      }
      assert_eq!(
        std::format!("{}", crate::Uncarried::AverageBitRate { stated: 280_000 }),
        "the average bit rate of 280000 bits a second, to mpg123: written as 255 kbit/s, the \
         whole kbit/s to 255 LAME's field holds"
      );
      // 576 = 0x240, 1200 = 0x4B0.
      assert_eq!(tag[141..144], [0x24, 0x04, 0xB0]);
      assert_eq!(tag[144..148], [0; 4]);
      assert_eq!(tag[148..152], [5, 6, 7, 8]);
      assert_eq!(tag[152..154], [0xBE, 0xEF]);
      let before = tag_at + TAG_LEN - 2;
      assert_eq!(
        tag[154..156],
        crc::bytewise(0, &bytes[..before]).to_be_bytes()
      );
      assert!(
        bytes[tag_at + TAG_LEN..].iter().all(|&byte| byte == 0),
        "the rest"
      );

      // A constant bit rate stream's is `Info`.
      let mut info = XingFrame::reserve(header, first).unwrap();
      info.fill(&Fields {
        xing: false,
        kind: Some(BitRateKind::Constant),
        average: None,
        frames: 1,
        bytes: 1,
        toc,
        encoder: Encoder::NONE,
        replay_gain: ReplayGain::new(),
        gapless: Gapless::default(),
        audio_crc: 0,
      });
      assert_eq!(&info.as_bytes()[tag_at..tag_at + 4], b"Info");
    }
  }
}
