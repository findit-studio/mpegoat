//! The MPEG audio frame header: the four bytes every frame of layer I, II
//! and III opens with (ISO/IEC 11172-3 2.4.1.3, 13818-3 2.4.1.3, and the
//! 2.5 extension's third sample rate table).
//!
//! [`FrameHeader::parse`] reads a header and refuses by name
//! ([`HeaderRefusal`]) what no decoder reads: a missing sync word, the
//! reserved version, the reserved layer, the forbidden bit rate index and
//! the reserved sample rate index — the five checks FFmpeg's
//! `ff_mpa_check_header` makes (`libavcodec/mpegaudiodecheader.h` in
//! FFmpeg 9.0.1), in its order. What it reads it keeps as the 32 bits it
//! was handed, so a header parsed and written again is the same header.
//!
//! | bits | field |
//! |---|---|
//! | 31–21 | the sync word, eleven set bits |
//! | 20–19 | the version: `11` MPEG-1, `10` MPEG-2, `00` MPEG-2.5, `01` reserved |
//! | 18–17 | the layer: `11` I, `10` II, `01` III, `00` reserved |
//! | 16 | protection: **clear** where a CRC-16 follows the header |
//! | 15–12 | the bit rate index: `0000` free format, `1111` forbidden |
//! | 11–10 | the sample rate index: `11` reserved |
//! | 9 | padding: one more slot in this frame |
//! | 8 | the private bit |
//! | 7–6 | the channel mode |
//! | 5–4 | the mode extension |
//! | 3 | copyright |
//! | 2 | original |
//! | 1–0 | emphasis |
//!
//! The frame's length follows from the header alone, but for a free format
//! frame's, whose bit rate the header does not state
//! ([`FrameHeader::frame_len`]):
//!
//! | layer | bytes | samples |
//! |---|---|---|
//! | I | `(12 × bit rate ÷ sample rate + padding) × 4` | 384 |
//! | II | `144 × bit rate ÷ sample rate + padding` | 1152 |
//! | III, MPEG-1 | `144 × bit rate ÷ sample rate + padding` | 1152 |
//! | III, MPEG-2 and 2.5 | `72 × bit rate ÷ sample rate + padding` | 576 |

/// The MPEG audio version a header names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Version {
  /// MPEG-1 (ISO/IEC 11172-3): 32, 44.1 and 48 kHz.
  Mpeg1,
  /// MPEG-2 (ISO/IEC 13818-3), the lower sampling frequencies: 16, 22.05
  /// and 24 kHz.
  Mpeg2,
  /// MPEG-2.5, the unofficial extension: 8, 11.025 and 12 kHz.
  Mpeg25,
}

impl Version {
  /// Whether this is a lower-sampling-frequency version — MPEG-2 or 2.5 —
  /// whose layer III frame holds one granule, 576 samples.
  pub const fn is_lsf(self) -> bool {
    !matches!(self, Self::Mpeg1)
  }
}

/// The layer a header names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Layer {
  /// Layer I — an `.mp1` stream.
  I,
  /// Layer II — an `.mp2` stream.
  II,
  /// Layer III — an `.mp3` stream.
  III,
}

/// The channel mode a header names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChannelMode {
  /// Two channels, coded apart.
  Stereo,
  /// Two channels, coded jointly as the mode extension says.
  JointStereo,
  /// Two independent mono channels.
  DualChannel,
  /// One channel.
  Mono,
}

impl ChannelMode {
  /// The channels a frame of this mode carries: one, or two.
  pub const fn channels(self) -> u8 {
    match self {
      Self::Mono => 1,
      Self::Stereo | Self::JointStereo | Self::DualChannel => 2,
    }
  }
}

/// Why four bytes are not a frame header. Each is a check FFmpeg's
/// `ff_mpa_check_header` makes, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum HeaderRefusal {
  /// The first eleven bits are not all set.
  #[error("the header does not open with the sync word's eleven set bits")]
  Sync,
  /// The version field is `01`, which names none.
  #[error("the header names the reserved MPEG version")]
  Version,
  /// The layer field is `00`, which names none.
  #[error("the header names the reserved layer")]
  Layer,
  /// The bit rate index is `1111`, which the standard forbids.
  #[error("the header names the forbidden bit rate index")]
  BitRate,
  /// The sample rate index is `11`, which names none.
  #[error("the header names the reserved sample rate index")]
  SampleRate,
}

/// A frame header no decoder would refuse for its four bytes alone, kept
/// as the 32 bits it was read from.
///
/// A header of the free format — bit rate index `0000` — is one: its
/// frame's length is the encoder's to keep constant, and the header does
/// not state it ([`Self::frame_len`] answers `None`). A reserved emphasis
/// (`10`) is one too, as it is to FFmpeg's reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameHeader(u32);

/// Kilobits a second by `[lsf][layer][index]`, index 0 the free format
/// (`ff_mpa_bitrate_tab`, `libavcodec/mpegaudiotabs.h` 27–35 in FFmpeg
/// 9.0.1; ISO/IEC 11172-3 table 2.4.2.3 and 13818-3's).
const BIT_RATES: [[[u16; 15]; 3]; 2] = [
  [
    [
      0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448,
    ],
    [
      0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384,
    ],
    [
      0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
    ],
  ],
  [
    [
      0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256,
    ],
    [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
    [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
  ],
];

/// MPEG-1's sample rates by index; MPEG-2's are half, MPEG-2.5's a quarter
/// (`ff_mpa_freq_tab`, `mpegaudiotabs.h` 37).
const SAMPLE_RATES: [u32; 3] = [44_100, 48_000, 32_000];

impl FrameHeader {
  /// The bits a stream keeps from frame to frame: the sync word, the
  /// version, the layer and the sample rate index.
  pub(crate) const STREAM_MASK: u32 = 0xFFFE_0C00;

  /// Reads the four bytes a frame opens with.
  pub const fn parse(bytes: [u8; 4]) -> Result<Self, HeaderRefusal> {
    Self::from_bits(u32::from_be_bytes(bytes))
  }

  /// Reads a header from its 32 bits, the first byte the most significant.
  pub const fn from_bits(bits: u32) -> Result<Self, HeaderRefusal> {
    if bits & 0xFFE0_0000 != 0xFFE0_0000 {
      return Err(HeaderRefusal::Sync);
    }
    if bits & (3 << 19) == 1 << 19 {
      return Err(HeaderRefusal::Version);
    }
    if bits & (3 << 17) == 0 {
      return Err(HeaderRefusal::Layer);
    }
    if bits & (0xF << 12) == 0xF << 12 {
      return Err(HeaderRefusal::BitRate);
    }
    if bits & (3 << 10) == 3 << 10 {
      return Err(HeaderRefusal::SampleRate);
    }
    Ok(Self(bits))
  }

  /// The header's 32 bits, the first byte the most significant.
  pub const fn bits(self) -> u32 {
    self.0
  }

  /// The four bytes, as a frame opens with them.
  pub const fn to_bytes(self) -> [u8; 4] {
    self.0.to_be_bytes()
  }

  /// The MPEG version.
  pub const fn version(self) -> Version {
    match (self.0 >> 19) & 3 {
      3 => Version::Mpeg1,
      2 => Version::Mpeg2,
      // `01` is refused at the parse, so this is `00`.
      _ => Version::Mpeg25,
    }
  }

  /// The layer.
  pub const fn layer(self) -> Layer {
    match (self.0 >> 17) & 3 {
      3 => Layer::I,
      2 => Layer::II,
      // `00` is refused at the parse, so this is `01`.
      _ => Layer::III,
    }
  }

  /// Whether a CRC-16 follows the header — the protection bit clear.
  pub const fn is_protected(self) -> bool {
    self.0 & (1 << 16) == 0
  }

  /// The bit rate index: 0 the free format, 1 to 14 a rate of the
  /// version's and the layer's table.
  pub const fn bit_rate_index(self) -> u8 {
    ((self.0 >> 12) & 0xF) as u8
  }

  /// The bit rate, in bits a second, or `None` for a free format frame,
  /// whose rate the header does not state.
  pub const fn bit_rate(self) -> Option<u32> {
    let index = self.bit_rate_index() as usize;
    if index == 0 {
      return None;
    }
    let layer = match self.layer() {
      Layer::I => 0,
      Layer::II => 1,
      Layer::III => 2,
    };
    Some(BIT_RATES[self.version().is_lsf() as usize][layer][index] as u32 * 1000)
  }

  /// The sample rate index, 0 to 2.
  pub const fn sample_rate_index(self) -> u8 {
    ((self.0 >> 10) & 3) as u8
  }

  /// The sample rate, in hertz.
  pub const fn sample_rate(self) -> u32 {
    let base = SAMPLE_RATES[self.sample_rate_index() as usize];
    match self.version() {
      Version::Mpeg1 => base,
      Version::Mpeg2 => base / 2,
      Version::Mpeg25 => base / 4,
    }
  }

  /// Whether the frame holds one slot more than its bit rate gives.
  pub const fn has_padding(self) -> bool {
    self.0 & (1 << 9) != 0
  }

  /// The channel mode.
  pub const fn channel_mode(self) -> ChannelMode {
    match (self.0 >> 6) & 3 {
      0 => ChannelMode::Stereo,
      1 => ChannelMode::JointStereo,
      2 => ChannelMode::DualChannel,
      _ => ChannelMode::Mono,
    }
  }

  /// The channels the frame carries: one, or two.
  pub const fn channels(self) -> u8 {
    self.channel_mode().channels()
  }

  /// The samples a channel of the frame decodes to: 384 of layer I, 1152
  /// of layer II and of MPEG-1's layer III, 576 of layer III's lower
  /// sampling frequencies.
  pub const fn samples(self) -> u32 {
    match self.layer() {
      Layer::I => 384,
      Layer::II => 1152,
      Layer::III if self.version().is_lsf() => 576,
      Layer::III => 1152,
    }
  }

  /// The frame's length in bytes, its header among them, or `None` for a
  /// free format frame — as `avpriv_mpegaudio_decode_header` counts it
  /// (`libavcodec/mpegaudiodecheader.c` 76–94 in FFmpeg 9.0.1).
  pub const fn frame_len(self) -> Option<u32> {
    let Some(bit_rate) = self.bit_rate() else {
      return None;
    };
    let kilobits = bit_rate / 1000;
    let sample_rate = self.sample_rate();
    let padding = self.has_padding() as u32;
    Some(match self.layer() {
      Layer::I => (kilobits * 12_000 / sample_rate + padding) * 4,
      Layer::II => kilobits * 144_000 / sample_rate + padding,
      Layer::III => kilobits * 144_000 / (sample_rate << self.version().is_lsf() as u32) + padding,
    })
  }

  /// The bytes of a layer III frame's side information: 32 for MPEG-1's
  /// two channels, 17 for its one and for the lower sampling frequencies'
  /// two, 9 for their one. The Xing frame's tag follows them
  /// (`xing_offtbl`, `libavformat/mp3enc.c` 140 in FFmpeg 9.0.1).
  pub const fn side_info_len(self) -> usize {
    match (self.version().is_lsf(), self.channels() == 1) {
      (false, false) => 32,
      (false, true) | (true, false) => 17,
      (true, true) => 9,
    }
  }

  /// Whether `other` is a frame of the stream this one opens: of its
  /// version, its layer and its sample rate, and of as many channels.
  pub(crate) const fn same_stream(self, other: Self) -> bool {
    self.0 & Self::STREAM_MASK == other.0 & Self::STREAM_MASK && self.channels() == other.channels()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  /// **H1 — the tables are the standard's.** A header of each version and
  /// layer reads back the rate, the length and the samples the standard
  /// gives it.
  #[test]
  fn h1_the_tables_are_the_standards() {
    // MPEG-1 layer III, 128 kbit/s, 44.1 kHz, joint stereo, no padding.
    let h = FrameHeader::parse([0xFF, 0xFB, 0x90, 0x64]).unwrap();
    assert_eq!(h.version(), Version::Mpeg1);
    assert_eq!(h.layer(), Layer::III);
    assert!(!h.is_protected());
    assert_eq!(h.bit_rate(), Some(128_000));
    assert_eq!(h.sample_rate(), 44_100);
    assert_eq!(h.channel_mode(), ChannelMode::JointStereo);
    assert_eq!(h.frame_len(), Some(417));
    assert_eq!(h.samples(), 1152);
    assert_eq!(h.side_info_len(), 32);
    // The same with its padding bit: one byte more.
    let padded = FrameHeader::parse([0xFF, 0xFB, 0x92, 0x64]).unwrap();
    assert_eq!(padded.frame_len(), Some(418));

    // MPEG-1 layer II, 192 kbit/s, 48 kHz, stereo.
    let h = FrameHeader::parse([0xFF, 0xFD, 0xA4, 0x00]).unwrap();
    assert_eq!(h.layer(), Layer::II);
    assert_eq!(h.bit_rate(), Some(192_000));
    assert_eq!(h.sample_rate(), 48_000);
    assert_eq!(h.frame_len(), Some(576));
    assert_eq!(h.samples(), 1152);

    // MPEG-1 layer I, 384 kbit/s, 32 kHz, mono, padded: slots of four
    // bytes.
    let h = FrameHeader::parse([0xFF, 0xFF, 0xCA, 0xC0]).unwrap();
    assert_eq!(h.layer(), Layer::I);
    assert_eq!(h.bit_rate(), Some(384_000));
    assert_eq!(h.sample_rate(), 32_000);
    assert_eq!(h.channels(), 1);
    assert_eq!(h.frame_len(), Some((12 * 384_000 / 32_000 + 1) * 4));
    assert_eq!(h.samples(), 384);

    // MPEG-2 layer III, 64 kbit/s, 22.05 kHz, mono: one granule.
    let h = FrameHeader::parse([0xFF, 0xF3, 0x80, 0xC0]).unwrap();
    assert_eq!(h.version(), Version::Mpeg2);
    assert_eq!(h.bit_rate(), Some(64_000));
    assert_eq!(h.sample_rate(), 22_050);
    assert_eq!(h.frame_len(), Some(72 * 64_000 / 22_050));
    assert_eq!(h.samples(), 576);
    assert_eq!(h.side_info_len(), 9);

    // MPEG-2.5 layer III, 8 kbit/s, 8 kHz, stereo.
    let h = FrameHeader::parse([0xFF, 0xE3, 0x18, 0x00]).unwrap();
    assert_eq!(h.version(), Version::Mpeg25);
    assert_eq!(h.bit_rate(), Some(8_000));
    assert_eq!(h.sample_rate(), 8_000);
    assert_eq!(h.frame_len(), Some(72));
    assert_eq!(h.side_info_len(), 17);
  }

  /// **H2 — each refusal names its field, in FFmpeg's order.**
  #[test]
  fn h2_each_refusal_names_its_field() {
    let refused = |bytes| FrameHeader::parse(bytes).unwrap_err();
    assert_eq!(refused([0x00, 0xFB, 0x90, 0x64]), HeaderRefusal::Sync);
    assert_eq!(refused([0xFF, 0xDB, 0x90, 0x64]), HeaderRefusal::Sync);
    assert_eq!(refused([0xFF, 0xEB, 0x90, 0x64]), HeaderRefusal::Version);
    assert_eq!(refused([0xFF, 0xF9, 0x90, 0x64]), HeaderRefusal::Layer);
    assert_eq!(refused([0xFF, 0xFB, 0xF0, 0x64]), HeaderRefusal::BitRate);
    assert_eq!(refused([0xFF, 0xFB, 0x9C, 0x64]), HeaderRefusal::SampleRate);
    // The reserved version is named before the reserved layer.
    assert_eq!(refused([0xFF, 0xE9, 0xFC, 0x64]), HeaderRefusal::Version);
  }

  /// **H3 — a free format header is a header of no stated length.**
  #[test]
  fn h3_a_free_format_header_states_no_length() {
    let h = FrameHeader::parse([0xFF, 0xFB, 0x00, 0x64]).unwrap();
    assert_eq!(h.bit_rate_index(), 0);
    assert_eq!(h.bit_rate(), None);
    assert_eq!(h.frame_len(), None);
  }
}
