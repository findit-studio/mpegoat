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
//! It is a reader of headers, as permissive as FFmpeg's: it reads every
//! header FFmpeg's decoder reads. The standard says more of a header than
//! those five checks do: ISO/IEC 11172-3 allows an MPEG-1 layer II frame
//! only some bit rates in each channel mode (2.4.2.3), which
//! [`FrameHeader::mode_allowed`] answers, and which the writer holds a
//! frame to ([`FrameRefusal::Mode`](crate::FrameRefusal::Mode)).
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

/// A frame header FFmpeg's decoder reads, kept as the 32 bits it was read
/// from.
///
/// It is not every reader's: symphonia refuses a layer II header of a bit
/// rate the standard does not allow its channel mode
/// ([`Self::mode_allowed`]), and a free format header. A header of the
/// free format — bit rate index `0000` — is one here: its frame's length
/// is the encoder's to keep constant, and the header does not state it
/// ([`Self::frame_len`] answers `None`). A reserved emphasis (`10`) is one
/// too, as it is to FFmpeg's reader.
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

  /// Whether the standard allows the frame's bit rate in its channel
  /// mode. Every frame but one of MPEG-1's layer II is allowed every bit
  /// rate in every mode; an MPEG-1 layer II frame of 32, 48, 56 or
  /// 80 kbit/s only in one channel, and of 224, 256, 320 or 384 kbit/s
  /// only in two (ISO/IEC 11172-3 2.4.2.3, the table of allowed modes). A
  /// free format frame is allowed every mode.
  ///
  /// The rule follows from how layer II is decoded: MPEG-1 picks the bit
  /// allocation table by the bit rate per channel, and has none for those
  /// eight; the lower sampling frequencies have one table for every bit
  /// rate and mode (ISO/IEC 13818-3's; `II_select_table`,
  /// `src/libmpg123/layer2.c` 294–320 in mpg123 1.34.1). symphonia 0.6.1
  /// holds those of MPEG-2 and 2.5 to the same eight rates
  /// (`parse_frame_header`, `symphonia-bundle-mp3` `header.rs` 180–192),
  /// which no standard asks.
  pub const fn mode_allowed(self) -> bool {
    if !matches!((self.version(), self.layer()), (Version::Mpeg1, Layer::II)) {
      return true;
    }
    let mono = self.channels() == 1;
    match self.bit_rate_index() {
      // 32, 48, 56 and 80 kbit/s.
      1 | 2 | 3 | 5 => mono,
      // 224, 256, 320 and 384 kbit/s.
      11..=14 => !mono,
      _ => true,
    }
  }

  /// Whether the frame holds one slot more than its bit rate gives.
  pub const fn has_padding(self) -> bool {
    self.0 & (1 << 9) != 0
  }

  /// The bytes the padding bit adds to the frame: a slot, of four bytes
  /// in layer I and of one in the others; zero where the bit is clear.
  pub const fn padding_len(self) -> u32 {
    match (self.has_padding(), self.layer()) {
      (false, _) => 0,
      (true, Layer::I) => 4,
      (true, _) => 1,
    }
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

  /// The bytes before `frame`, one of this header, its audio starts at:
  /// the first field of a layer III frame's side information,
  /// `main_data_begin`, nine bits of MPEG-1 and eight of the lower
  /// sampling frequencies (ISO/IEC 11172-3 2.4.1.7, 13818-3 2.4.1.7),
  /// after the header and its CRC. `None` of layers I and II, whose frames
  /// hold their own audio, and of a frame cut short of it.
  pub(crate) fn main_data_begin(self, frame: &[u8]) -> Option<u16> {
    if self.layer() != Layer::III {
      return None;
    }
    let at = 4 + 2 * self.is_protected() as usize;
    let bits = u16::from_be_bytes(*frame.get(at..)?.first_chunk()?);
    Some(bits >> if self.version().is_lsf() { 8 } else { 7 })
  }

  /// Whether `other` is a frame of the stream this one opens: of its
  /// version, its layer and its sample rate, and of as many channels.
  pub(crate) const fn same_stream(self, other: Self) -> bool {
    self.0 & Self::STREAM_MASK == other.0 & Self::STREAM_MASK && self.channels() == other.channels()
  }
}

#[cfg(test)]
mod tests {
  use proptest::prelude::*;

  use super::*;

  /// What the standard says of a header's 32 bits, written out apart from
  /// the reader: the fields, or the first of them that names nothing, in
  /// the order FFmpeg's reader checks them (`ff_mpa_check_header`,
  /// `libavcodec/mpegaudiodecheader.h`).
  #[derive(Debug, PartialEq, Eq)]
  struct Stated {
    version: Version,
    layer: Layer,
    protected: bool,
    bit_rate: Option<u32>,
    sample_rate: u32,
    padding: bool,
    mode: ChannelMode,
    samples: u32,
    frame_len: Option<u32>,
    mode_allowed: bool,
  }

  fn stated(bits: u32) -> Result<Stated, HeaderRefusal> {
    let field = |shift: u32, width: u32| (bits >> shift) & ((1 << width) - 1);
    if field(21, 11) != 0x7FF {
      return Err(HeaderRefusal::Sync);
    }
    let version = match field(19, 2) {
      0b11 => Version::Mpeg1,
      0b10 => Version::Mpeg2,
      0b00 => Version::Mpeg25,
      _ => return Err(HeaderRefusal::Version),
    };
    let layer = match field(17, 2) {
      0b11 => Layer::I,
      0b10 => Layer::II,
      0b01 => Layer::III,
      _ => return Err(HeaderRefusal::Layer),
    };
    if field(12, 4) == 15 {
      return Err(HeaderRefusal::BitRate);
    }
    if field(10, 2) == 3 {
      return Err(HeaderRefusal::SampleRate);
    }
    // ISO/IEC 11172-3 table 2.4.2.3, and 13818-3's for the lower sampling
    // frequencies, in kilobits a second.
    let rates: [u32; 14] = match (version, layer) {
      (Version::Mpeg1, Layer::I) => [
        32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448,
      ],
      (Version::Mpeg1, Layer::II) => [
        32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384,
      ],
      (Version::Mpeg1, Layer::III) => [
        32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
      ],
      (_, Layer::I) => [
        32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256,
      ],
      (_, _) => [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
    };
    let bit_rate = match field(12, 4) {
      0 => None,
      index => Some(rates[index as usize - 1] * 1000),
    };
    let sample_rate = match (version, field(10, 2)) {
      (Version::Mpeg1, 0) => 44_100,
      (Version::Mpeg1, 1) => 48_000,
      (Version::Mpeg1, _) => 32_000,
      (Version::Mpeg2, 0) => 22_050,
      (Version::Mpeg2, 1) => 24_000,
      (Version::Mpeg2, _) => 16_000,
      (Version::Mpeg25, 0) => 11_025,
      (Version::Mpeg25, 1) => 12_000,
      (Version::Mpeg25, _) => 8_000,
    };
    let padding = field(9, 1) == 1;
    let samples = match (version, layer) {
      (_, Layer::I) => 384,
      (_, Layer::II) | (Version::Mpeg1, Layer::III) => 1152,
      (_, Layer::III) => 576,
    };
    // A frame is the bytes its samples take at its bit rate, in whole
    // slots — of four bytes in layer I, of one in the others — and one
    // slot more where the padding bit is set.
    let slot = if layer == Layer::I { 4 } else { 1 };
    let frame_len = bit_rate.map(|bit_rate| {
      let slots = samples as u64 * bit_rate as u64 / (8 * slot * sample_rate as u64);
      (slots as u32 + padding as u32) * slot as u32
    });
    let mode = match field(6, 2) {
      0 => ChannelMode::Stereo,
      1 => ChannelMode::JointStereo,
      2 => ChannelMode::DualChannel,
      _ => ChannelMode::Mono,
    };
    // ISO/IEC 11172-3 2.4.2.3, the allowed modes of layer II: of MPEG-1's
    // alone, by the rate in kilobits a second.
    let mode_allowed = match (version, layer, bit_rate.map(|rate| rate / 1000)) {
      (Version::Mpeg1, Layer::II, Some(32 | 48 | 56 | 80)) => mode == ChannelMode::Mono,
      (Version::Mpeg1, Layer::II, Some(224 | 256 | 320 | 384)) => mode != ChannelMode::Mono,
      _ => true,
    };
    Ok(Stated {
      version,
      layer,
      protected: field(16, 1) == 0,
      bit_rate,
      sample_rate,
      padding,
      mode,
      samples,
      frame_len,
      mode_allowed,
    })
  }

  /// Holds the reader to the standard for one header's bits.
  fn held(bits: u32) {
    let read = FrameHeader::from_bits(bits);
    assert_eq!(FrameHeader::parse(bits.to_be_bytes()), read, "{bits:#010X}");
    match (read, stated(bits)) {
      (Err(refusal), Err(expected)) => assert_eq!(refusal, expected, "{bits:#010X}"),
      (Ok(header), Ok(expected)) => {
        let found = Stated {
          version: header.version(),
          layer: header.layer(),
          protected: header.is_protected(),
          bit_rate: header.bit_rate(),
          sample_rate: header.sample_rate(),
          padding: header.has_padding(),
          mode: header.channel_mode(),
          samples: header.samples(),
          frame_len: header.frame_len(),
          mode_allowed: header.mode_allowed(),
        };
        assert_eq!(found, expected, "{bits:#010X}");
        assert_eq!(
          (header.bits(), header.to_bytes()),
          (bits, bits.to_be_bytes())
        );
        assert_eq!(
          header.channels(),
          if expected.mode == ChannelMode::Mono {
            1
          } else {
            2
          }
        );
        assert_eq!(header.bit_rate_index() as u32, (bits >> 12) & 15);
        assert_eq!(header.sample_rate_index() as u32, (bits >> 10) & 3);
        // The shortest frame of all is 24 bytes — 8 kbit/s at 24 kHz —
        // and each layer has its longest, padded.
        if let Some(len) = header.frame_len() {
          let longest = match header.layer() {
            Layer::I => 1540,
            Layer::II => 2881,
            Layer::III => 1441,
          };
          assert!((24..=longest).contains(&len), "{bits:#010X}: {len}");
        }
        // Layer III's side information lies within every frame that
        // states a length, the header and a CRC before it.
        if header.layer() == Layer::III {
          let lsf = header.version() != Version::Mpeg1;
          let side = match (lsf, header.channels()) {
            (false, 2) => 32,
            (false, _) | (true, 2) => 17,
            (true, _) => 9,
          };
          assert_eq!(header.side_info_len(), side, "{bits:#010X}");
        }
        assert!(header.same_stream(header));
      }
      (read, expected) => panic!("{bits:#010X}: read {read:?}, and the standard {expected:?}"),
    }
  }

  /// **H4 — every header is read as the standard's tables give it, or
  /// refused for the first of its fields that names nothing.** Against
  /// the standard written out apart from the reader — the tables typed
  /// afresh, a frame's length taken from its samples and its bit rate —
  /// for each of the 2²¹ headers that open with the sync word (a spread of
  /// them under Miri): the version, the layer, the protection, the bit
  /// rate, the sample rate, the padding, the channel mode, the samples,
  /// the frame's length and whether the standard allows its bit rate in
  /// its mode are the standard's, the bits are handed back as they were
  /// read, and a header the standard has no reading of is refused by the
  /// name of its first such field.
  #[test]
  fn h4_every_header_is_the_standards() {
    let step = if cfg!(miri) { 4099 } else { 1 };
    let (mut accepted, mut disallowed) = (0u32, 0u32);
    for low in (0..1u32 << 21).step_by(step) {
      let bits = 0xFFE0_0000 | low;
      held(bits);
      let read = FrameHeader::from_bits(bits);
      accepted += read.is_ok() as u32;
      disallowed += read.is_ok_and(|header| !header.mode_allowed()) as u32;
    }
    if !cfg!(miri) {
      // Three versions, three layers, fifteen bit rates, three sample
      // rates, and the eleven bits nothing is refused for.
      assert_eq!(accepted, (3 * 3 * 15 * 3) << 11);
      // Of MPEG-1's layer II, at each of its three sample rates: four rates
      // in three modes of two channels, four in the mode of one — and the
      // nine bits besides the version, layer, bit rate, sample rate and mode.
      assert_eq!(disallowed, (3 * (4 * 3 + 4)) << 9);
    }
  }

  proptest! {
    #![proptest_config(ProptestConfig {
      cases: if cfg!(miri) { 16 } else { 4096 },
      failure_persistence: None,
      ..ProptestConfig::default()
    })]

    /// **H5 — any four bytes are a header by the same rule.** Of any 32
    /// bits — the sync word whole, broken in one bit, or absent — the
    /// reader answers as the standard does: bytes that do not open with
    /// eleven set bits are refused for the sync word, whatever follows.
    #[test]
    fn h5_any_four_bytes_are_read_by_the_same_rule(bits in any::<u32>(), broken in 0u32..11) {
      held(bits);
      held(bits | 0xFFE0_0000);
      let no_sync = (bits | 0xFFE0_0000) & !(1 << (21 + broken));
      held(no_sync);
      prop_assert_eq!(FrameHeader::from_bits(no_sync), Err(HeaderRefusal::Sync));
    }
  }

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
