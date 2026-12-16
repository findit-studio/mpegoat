//! The laws of the writer itself: what a stream's bytes are, what a
//! refusal leaves behind, and what the Xing frame states — held against
//! models written out here, with no reader and no CLI.

mod support;

use mpegoat::{
  BitRateKind, ChannelMode, Encoder, FrameHeader, FrameId, FrameRefusal, Gain, Gapless, Head,
  HeaderRefusal, Id3v1, Id3v2, Layer, Options, Picture, Reader, ReplayGain, Report, Seam, Sink,
  Step, TextFrame, Uncarried, Version, Writer,
};
use proptest::prelude::*;
use support::{
  Parsed, TaggedEnd, beside_delay, crc16, filled, header, probe_report, silent, write,
  write_spliced,
};

/// **W1 — a stream is the head, the reserved frame, the frames and the
/// tail, in that order; and the patch is the reserved frame's bytes, at
/// its place.** With both tags: the head's runs are the ID3v2 tag; the
/// first frame's turn yields the reserved frame — an `Info` frame of no
/// count, of the stream, its original bit set against the first frame's
/// — and then the frame, every other turn the frame alone;
/// each frame yielded is the caller's own slice, not a copy; the tail is
/// the ID3v1 tag; the patch is as long as what was reserved and lies at
/// the head's length; and the lengths the writer states along the way
/// are the bytes yielded so far.
#[test]
fn w1_a_stream_is_the_head_the_frames_and_the_tail() {
  let text = [TextFrame::new(FrameId::TIT2, "W1")];
  let options = Options::new(Layer::III)
    .with_id3v2(Id3v2::new().with_text(&text))
    .with_id3v1(Id3v1::new().with_title("W1"));
  let first = header(
    Version::Mpeg1,
    Layer::III,
    9,
    0,
    false,
    ChannelMode::JointStereo,
  );
  let frames: Vec<Vec<u8>> = (0..25).map(|index| filled(first, index)).collect();

  let (mut writer, mut head) = Writer::open(&options).unwrap();
  assert!(writer.is_empty() || !head.is_empty());
  let mut stream = Vec::new();
  while let Some(run) = head.next() {
    stream.extend_from_slice(run);
  }
  // The tag's header, the frame's and its two bytes, and the padding.
  assert_eq!(stream.len(), 10 + 10 + 3 + 10);
  assert_eq!(writer.len(), stream.len() as u64);
  assert_eq!(
    (writer.frames(), writer.samples(), writer.header()),
    (0, 0, None)
  );

  let mut reserved = Vec::new();
  for (index, frame) in frames.iter().enumerate() {
    let yielded = writer.frame(frame).unwrap();
    assert!(
      core::ptr::eq(yielded.frame(), &frame[..]),
      "the frame is the caller's own"
    );
    assert_eq!(yielded.slices(), [yielded.reserved(), yielded.frame()]);
    if index == 0 {
      reserved = yielded.reserved().to_vec();
      // 128 kbit/s at 44.1 kHz: 417 bytes, the stream's version and
      // sample rate, stereo, marked original against the first frame,
      // and an `Info` tag in zeros.
      assert_eq!(reserved.len(), 417);
      assert_eq!(reserved[..4], [0xFF, 0xFB, 0x90, 0x04]);
    } else {
      assert!(
        yielded.reserved().is_empty(),
        "frame {index} reserves nothing"
      );
    }
    stream.extend_from_slice(yielded.reserved());
    stream.extend_from_slice(yielded.frame());
    assert_eq!(writer.len(), stream.len() as u64);
    assert_eq!(writer.frames(), index as u64 + 1);
    assert_eq!(writer.samples(), (index as u64 + 1) * 1152);
    assert_eq!(writer.header(), Some(first));
  }

  let finished = writer.finish();
  // All carried, but the ID3v1 title, which FFmpeg reads none of beside
  // the ID3v2 one, and, no delay stated, the decoder's, which mpg123
  // drops.
  assert_eq!(
    finished.report().uncarried(),
    [
      Uncarried::Id3v1Unread,
      Uncarried::DecoderDelayTrimmed {
        reader: Reader::Mpg123
      }
    ]
  );
  assert_eq!(finished.tail().len(), 128);
  assert_eq!(&finished.tail()[..5], b"TAGW1");
  stream.extend_from_slice(finished.tail());
  assert_eq!(finished.len(), stream.len() as u64);
  assert!(!finished.is_empty());
  assert_eq!((finished.frames(), finished.samples()), (25, 25 * 1152));
  assert_eq!(finished.header(), Some(first));

  let patch = finished.patch().expect("a patch");
  assert_eq!(patch.offset(), 33);
  assert_eq!(patch.bytes().len(), reserved.len());
  // The patch is the frame whole: its header the Xing frame's own.
  assert_eq!(patch.bytes()[..4], [0xFF, 0xFB, 0x90, 0x00]);
  assert_eq!(reserved, support::reserved(patch.bytes(), &frames[0]));
  let at = patch.offset() as usize;
  assert_eq!(stream[at..at + reserved.len()], reserved[..]);
  stream[at..at + reserved.len()].copy_from_slice(patch.bytes());

  let parsed = Parsed::read(&stream);
  assert_eq!(parsed.id3v2.len(), 33);
  assert_eq!(parsed.frames.len(), 26);
  assert!(
    parsed
      .audio()
      .iter()
      .zip(&frames)
      .all(|(read, made)| **read == **made)
  );
  assert_eq!(parsed.id3v1, Some(finished.tail()));
}

/// A stream's kind: what every frame of it shares.
#[derive(Debug, Clone, Copy)]
struct Kind {
  version: Version,
  sample_rate: u32,
  mono: bool,
}

impl Kind {
  /// A frame of the stream, by a seed: its bit rate, its padding and,
  /// with two channels, its mode.
  fn frame(self, seed: u64) -> Vec<u8> {
    let mode = match (self.mono, seed / 30 % 3) {
      (true, _) => ChannelMode::Mono,
      (false, 0) => ChannelMode::Stereo,
      (false, 1) => ChannelMode::JointStereo,
      (false, _) => ChannelMode::DualChannel,
    };
    let rate = 1 + (seed % 14) as u32;
    let padding = seed / 14 % 2 == 1;
    filled(
      header(
        self.version,
        Layer::III,
        rate,
        self.sample_rate,
        padding,
        mode,
      ),
      seed,
    )
  }
}

fn kind() -> impl Strategy<Value = Kind> {
  (
    prop_oneof![
      Just(Version::Mpeg1),
      Just(Version::Mpeg2),
      Just(Version::Mpeg25)
    ],
    0u32..3,
    any::<bool>(),
  )
    .prop_map(|(version, sample_rate, mono)| Kind {
      version,
      sample_rate,
      mono,
    })
}

/// What a stream is handed: a frame of it, or something it refuses.
#[derive(Debug, Clone)]
enum Offer {
  /// A frame of the stream.
  Frame(u64),
  /// Fewer than four bytes.
  Short(usize),
  /// Four bytes that are no header.
  NoHeader([u8; 4]),
  /// A frame of layer II.
  OtherLayer,
  /// A free format header alone: of four bytes, too short for a stream's
  /// first free format frame, and of free format in a stream of stated
  /// bit rates.
  FreeFormat,
  /// A frame cut by a byte, or with a byte more.
  OtherLength(u64, bool),
  /// A frame of another sample rate.
  OtherRate(u64),
  /// A frame of the other channel count.
  OtherChannels(u64),
}

fn offer() -> impl Strategy<Value = Offer> {
  prop_oneof![
    12 => any::<u64>().prop_map(Offer::Frame),
    1 => (0usize..4).prop_map(Offer::Short),
    1 => prop_oneof![
      Just([0xFF, 0x1B, 0x90, 0x00]),
      Just([0xFF, 0xEB, 0x90, 0x00]),
      Just([0xFF, 0xF9, 0x90, 0x00]),
      Just([0xFF, 0xFB, 0xF0, 0x00]),
      Just([0xFF, 0xFB, 0x9C, 0x00]),
      Just([0x49, 0x44, 0x33, 0x04]),
    ]
    .prop_map(Offer::NoHeader),
    1 => Just(Offer::OtherLayer),
    1 => Just(Offer::FreeFormat),
    1 => (any::<u64>(), any::<bool>()).prop_map(|(seed, long)| Offer::OtherLength(seed, long)),
    1 => any::<u64>().prop_map(Offer::OtherRate),
    1 => any::<u64>().prop_map(Offer::OtherChannels),
  ]
}

impl Offer {
  /// The bytes handed in, and the refusal they should meet — `None` for a
  /// frame that is taken. A whole frame is of another stream only once
  /// the stream has a first frame, and differs from it in version, sample
  /// rate or channel count — so a frame of another rate may open a
  /// stream, and the frames after it are then the ones refused.
  fn make(&self, kind: Kind, opened: Option<FrameHeader>) -> (Vec<u8>, Option<FrameRefusal>) {
    let whole = |frame: Vec<u8>| {
      let offered = FrameHeader::parse(frame[..4].try_into().unwrap()).unwrap();
      let refusal = opened
        .filter(|first| {
          (first.version(), first.sample_rate(), first.channels())
            != (offered.version(), offered.sample_rate(), offered.channels())
        })
        .map(|first| FrameRefusal::Stream { first, offered });
      (frame, refusal)
    };
    match *self {
      Self::Frame(seed) => whole(kind.frame(seed)),
      Self::Short(len) => (vec![0xFF; len], Some(FrameRefusal::Truncated { len })),
      Self::NoHeader(bytes) => {
        let refusal = FrameHeader::parse(bytes).expect_err("no header");
        (bytes.to_vec(), Some(FrameRefusal::Header(refusal)))
      }
      Self::OtherLayer => {
        let frame = silent(header(
          kind.version,
          Layer::II,
          8,
          kind.sample_rate,
          false,
          ChannelMode::Stereo,
        ));
        let refusal = FrameRefusal::Layer {
          declared: Layer::III,
          offered: Layer::II,
        };
        (frame, Some(refusal))
      }
      Self::FreeFormat => {
        let bits = kind.frame(1)[..4]
          .try_into()
          .map(u32::from_be_bytes)
          .unwrap()
          & !0xF000;
        let refusal = match opened {
          Some(_) => FrameRefusal::FreeFormat,
          None => FrameRefusal::Truncated { len: 4 },
        };
        (bits.to_be_bytes().to_vec(), Some(refusal))
      }
      Self::OtherLength(seed, long) => {
        let mut frame = kind.frame(seed);
        let expected = frame.len() as u64;
        if long {
          frame.push(0);
        } else {
          frame.pop();
        }
        let refusal = FrameRefusal::Length {
          expected,
          offered: frame.len(),
        };
        (frame, Some(refusal))
      }
      Self::OtherRate(seed) => whole(
        Kind {
          sample_rate: (kind.sample_rate + 1) % 3,
          ..kind
        }
        .frame(seed),
      ),
      Self::OtherChannels(seed) => whole(
        Kind {
          mono: !kind.mono,
          ..kind
        }
        .frame(seed),
      ),
    }
  }
}

/// FFmpeg's table of contents, as its muxer makes it: `mp3_xing_add_frame`
/// and `mp3_update_xing` (`mp3enc.c` 292–316, 416–423), line for line.
fn ffmpeg_toc(xing_len: usize, frames: &[Vec<u8>]) -> [u8; 100] {
  const XING_NUM_BAGS: usize = 400;
  let mut bag = [0u64; XING_NUM_BAGS];
  let (mut want, mut seen, mut pos) = (1u64, 0u64, 0usize);
  let mut size = xing_len as u64;
  for frame in frames {
    seen += 1;
    size += frame.len() as u64;
    if want == seen {
      bag[pos] = size;
      pos += 1;
      if pos == XING_NUM_BAGS {
        for i in (1..XING_NUM_BAGS).step_by(2) {
          bag[i >> 1] = bag[i];
        }
        want *= 2;
        pos = XING_NUM_BAGS / 2;
      }
      seen = 0;
    }
  }
  let mut toc = [0u8; 100];
  for (i, entry) in toc.iter_mut().enumerate().skip(1) {
    let j = i * pos / 100;
    let seek_point = 256 * bag[j] / size;
    *entry = seek_point.min(255) as u8;
  }
  toc
}

/// What `finish` reports of a delay and padding stated beside an encoder
/// readers heed, of a stream of `frames` frames and `samples` samples with
/// a Xing frame, written as the file `stream`: past the stream, or of a
/// padding below the decoder's delay; the kind of its bit rate, stated by
/// nobody, where the frames are of more than one; how FFmpeg's probe takes
/// the file ([`probe_report`]); where FFmpeg opens the stream ([`opening`]); and,
/// of a delay and padding written as none beside a string every reader
/// knows, the decoder's own that each reader of the stream drops; and the
/// delay and padding the Xing frame holds.
fn finish_report(
  gapless: Gapless,
  frames: &[Vec<u8>],
  samples: u64,
  stream: &[u8],
) -> (Vec<Uncarried>, Gapless) {
  let (delay, padding) = (gapless.delay(), gapless.padding());
  let past = delay as u64 + padding as u64 > samples;
  let (mut report, written) = if past {
    let past = Uncarried::GaplessPastStream {
      delay,
      padding,
      samples,
    };
    (vec![past], Gapless::NONE)
  } else if padding < 529 {
    (
      vec![Uncarried::PaddingBelowDecoderDelay { padding }],
      gapless,
    )
  } else {
    (vec![], gapless)
  };
  // No kind of bit rate stated, of frames of more than one: libmpg123
  // takes them for a variable one.
  if frames
    .iter()
    .any(|frame| frame[2] >> 4 != frames[0][2] >> 4)
  {
    report.push(Uncarried::BitRateKind {
      read: BitRateKind::Variable,
    });
  }
  report.extend(probe_report(stream));
  let opening = opening(frames);
  report.extend(opening);
  if past {
    if !matches!(opening, Some(Uncarried::ShortStream { .. })) {
      report.push(Uncarried::DecoderDelayTrimmed {
        reader: Reader::Ffmpeg,
      });
    }
    report.push(Uncarried::DecoderDelayTrimmed {
      reader: Reader::Mpg123,
    });
  }
  (report, written)
}

/// What the report says of where FFmpeg opens a stream of `frames` and
/// no tag, written out here frame by frame (`mp3_read_header`,
/// `libavformat/mp3dec.c` 414–436 in FFmpeg 9.0.1): at the first two
/// consecutive frames alike but for the CRC bit, the bit rate, the
/// padding, the private bit and the mode extension, the first of which
/// starts within 64 KiB of the audio's start, the frames before them
/// skipped; and where there are none, no stream, where the stream ends
/// within the search — a header's four bytes of it read at each of the
/// 65,536 places.
fn opening(frames: &[Vec<u8>]) -> Option<Uncarried> {
  let compared =
    |frame: &[u8]| u32::from_be_bytes([frame[0], frame[1], frame[2], frame[3]]) & 0xFFFE_0CCF;
  let mut at = 0;
  for (index, pair) in frames.windows(2).enumerate() {
    if at >= 65_536 {
      return None;
    }
    if compared(&pair[0]) == compared(&pair[1]) {
      return (index > 0).then_some(Uncarried::FramesSkipped {
        frames: index as u64,
      });
    }
    at += pair[0].len();
  }
  // The last place, 65,535, reads to the 65,539th byte.
  let len: usize = frames.iter().map(Vec::len).sum();
  (!frames.is_empty() && len < 65_535 + 4).then_some(Uncarried::ShortStream {
    frames: frames.len() as u64,
  })
}

/// Holds a stream's Xing frame to the frames it was written from.
fn check_xing(stream: &[u8], frames: &[Vec<u8>], gapless: Gapless) -> Result<(), TestCaseError> {
  let parsed = Parsed::read(stream);
  let xing = parsed.xing().expect("a Xing frame");
  let reserved = parsed.frames[0];
  prop_assert_eq!(parsed.audio().len(), frames.len());
  // `Info` where every frame is of the Xing frame's own bit rate.
  let constant = frames.iter().all(|frame| frame[2] >> 4 == reserved[2] >> 4);
  prop_assert_eq!(&xing.id, if constant { b"Info" } else { b"Xing" });
  // Constant, the method 1, where every frame is of one; unknown, 0, of
  // any other, whose kind nobody stated.
  let alike = frames
    .iter()
    .all(|frame| frame[2] >> 4 == frames[0][2] >> 4);
  prop_assert_eq!(xing.revision, u8::from(alike));
  prop_assert_eq!(xing.flags, 0xF);
  prop_assert_eq!(xing.frames as usize, frames.len());
  let audio: usize = frames.iter().map(Vec::len).sum();
  prop_assert_eq!(xing.bytes as usize, reserved.len() + audio);
  prop_assert_eq!(xing.music_len, xing.bytes);
  prop_assert_eq!(xing.music_crc, crc16(&frames.concat()));
  prop_assert_eq!(xing.tag_crc, crc16(&reserved[..xing.at + 154]));
  prop_assert_eq!(
    (xing.delay, xing.padding),
    (gapless.delay() as u32, gapless.padding() as u32)
  );
  prop_assert!(
    xing.toc == ffmpeg_toc(reserved.len(), frames),
    "the table of contents"
  );
  // Everything of the frame that is no field is zero: after the header,
  // up to the tag, and from the tag's end.
  prop_assert!(reserved[4..xing.at].iter().all(|&byte| byte == 0));
  prop_assert!(reserved[xing.at + 156..].iter().all(|&byte| byte == 0));
  Ok(())
}

proptest! {
  #![proptest_config(ProptestConfig {
    cases: if cfg!(miri) { 2 } else { 128 },
    failure_persistence: None,
    ..ProptestConfig::default()
  })]

  /// **W2 — a refused frame leaves the stream as it was.** Into a stream
  /// of any kind, frames are handed in among everything a writer refuses:
  /// too few bytes for a header, bytes that are none, another layer's
  /// frame, a free format one, a frame a byte short or a byte long, and a
  /// frame of another sample rate or channel count. Each refusal is the
  /// one its cause names, and after it the writer states the length, the
  /// frames and the report it stated before; and the stream that comes of
  /// it all is, byte for byte, the stream of the frames that were taken —
  /// its Xing frame the one a stream of those frames alone states.
  #[test]
  fn w2_a_refused_frame_leaves_the_stream_as_it_was(
    kind in kind(),
    offers in proptest::collection::vec(offer(), 0..if cfg!(miri) { 40 } else { 200 }),
    delay in 0u32..=4095,
    padding in 0u32..=4095,
  ) {
    let options = Options::new(Layer::III).with_encoder(Encoder::LAVF);
    let gapless = Gapless::new(delay, padding).unwrap();
    let (mut writer, mut head) = Writer::open(&options).unwrap();
    prop_assert!(head.next().is_none() && head.is_empty());
    let mut stream = Vec::new();
    let mut taken: Vec<Vec<u8>> = Vec::new();
    for offered in &offers {
      let (bytes, refusal) = offered.make(kind, writer.header());
      let before = (writer.len(), writer.frames(), writer.samples(), writer.header(), *writer.report());
      match (writer.frame(&bytes), refusal) {
        (Ok(yielded), None) => {
          prop_assert_eq!(yielded.reserved().is_empty(), !taken.is_empty());
          stream.extend_from_slice(yielded.reserved());
          stream.extend_from_slice(yielded.frame());
          taken.push(bytes);
        }
        (Err(found), Some(expected)) => {
          prop_assert_eq!(found, expected);
          let after = (writer.len(), writer.frames(), writer.samples(), writer.header(), *writer.report());
          prop_assert_eq!(after, before, "{:?} changed the writer", offered);
        }
        (result, expected) => {
          prop_assert!(false, "{:?}: {:?}, where {:?} was due", offered, result.map(|_| ()), expected);
        }
      }
      prop_assert_eq!(writer.len(), stream.len() as u64);
    }
    writer.set_gapless(gapless);
    let finished = writer.finish();
    prop_assert_eq!(finished.frames(), taken.len() as u64);
    prop_assert!(finished.tail().is_empty());
    let written = match finished.patch() {
      Some(patch) => {
        prop_assert!(!taken.is_empty());
        prop_assert_eq!(patch.offset(), 0);
        stream[..patch.bytes().len()].copy_from_slice(patch.bytes());
        let (report, written) = finish_report(gapless, &taken, finished.samples(), &stream);
        prop_assert_eq!(finished.report().uncarried(), &report[..]);
        written
      }
      // A stream of no frame: nothing reserved, so nothing to patch.
      None => {
        prop_assert!(taken.is_empty() && stream.is_empty());
        Gapless::NONE
      }
    };
    prop_assert_eq!(finished.len(), stream.len() as u64);

    // The same stream as the taken frames alone make.
    let (alone, _) = write(&options, taken.iter().map(Vec::as_slice), |writer| {
      writer.set_gapless(gapless)
    });
    prop_assert!(stream == alone, "the refusals left a mark");
    if !taken.is_empty() {
      check_xing(&stream, &taken, written)?;
    }
  }

  /// **W3 — the Xing frame states the stream, however long: the counts,
  /// the two CRCs, and FFmpeg's table of contents.** For a stream of any
  /// kind and any frames — up to several times the bag's 400 counts, so
  /// it is halved more than once — the frame count is the frames', the
  /// byte count and the music length the frames' with the Xing frame's,
  /// the music CRC the frames' and the tag CRC that of all before it, by
  /// a CRC written out here; it is `Xing` where two frames differ in bit
  /// rate and `Info` where none do; and its table of contents is, entry
  /// for entry, the one FFmpeg's muxer makes, by its own two functions
  /// ported here line for line.
  #[test]
  fn w3_the_xing_frame_states_the_stream(
    kind in kind(),
    seeds in proptest::collection::vec(any::<u64>(), 1..if cfg!(miri) { 60 } else { 2500 }),
    constant in any::<bool>(),
  ) {
    let frames: Vec<Vec<u8>> = seeds
      .iter()
      // A constant bit rate: every frame of the first one's rate.
      .map(|&seed| kind.frame(if constant { seed - seed % 14 + seeds[0] % 14 } else { seed }))
      .collect();
    let gapless = Gapless::new(576, 1105).unwrap();
    // An encoder named, so the delay stated is one a reader heeds (W7).
    let options = Options::new(Layer::III).with_encoder(Encoder::LAVF);
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |writer| {
      writer.set_gapless(gapless)
    });
    let spf = if kind.version == Version::Mpeg1 { 1152 } else { 576 };
    prop_assert_eq!(finished.samples(), frames.len() as u64 * spf);
    let (report, written) = finish_report(gapless, &frames, finished.samples(), &stream);
    prop_assert_eq!(finished.report().uncarried(), &report[..]);
    check_xing(&stream, &frames, written)?;
  }
}

/// **W4 — a stream of a hundred thousand frames is written in the memory
/// of one.** The writer and the head are of a fixed size, under 11 KiB
/// together, whatever the stream's length; and a long stream's table of
/// contents is still FFmpeg's, the bag halved eight times over.
#[test]
fn w4_a_long_stream_is_written_in_constant_memory() {
  let (writer, head) = (size_of::<Writer>(), size_of::<Head<'_>>());
  assert!(writer + head <= 22 * 512, "{writer} and {head}");
  assert!(
    size_of::<mpegoat::Finished>() <= 6 * 1024,
    "{}",
    size_of::<mpegoat::Finished>()
  );

  let kind = Kind {
    version: Version::Mpeg2,
    sample_rate: 2,
    mono: true,
  };
  let count = if cfg!(miri) { 450 } else { 100_000 };
  let frames: Vec<Vec<u8>> = (0..count).map(|index| kind.frame(index * 7 + 3)).collect();
  let gapless = Gapless::NONE;
  let (stream, finished) = write(
    &Options::new(Layer::III),
    frames.iter().map(Vec::as_slice),
    |_| {},
  );
  assert_eq!(finished.frames(), count);
  check_xing(&stream, &frames, gapless).unwrap();
  let toc = Parsed::read(&stream).xing().unwrap().toc;
  assert_eq!(toc[0], 0);
  assert!(
    toc.windows(2).all(|pair| pair[0] <= pair[1]),
    "the table never falls"
  );
  assert!(toc[99] >= 250);
}

/// **W5 — what the stream cannot carry is reported by name, and never
/// written half.** A sink that cannot seek, a layer that holds no tag,
/// and a stream of no frame each leave out what has no place — and the
/// report says what, at open where the options settle it and at `finish`
/// where the stream does. Of a layer I or II stream it names the count of
/// frames whatever is stated and whatever the sink: no reader finds one.
#[test]
fn w5_what_a_stream_cannot_carry_is_reported() {
  let text = [TextFrame::new(FrameId::TIT2, "W5")];
  let tag = Id3v2::new().with_text(&text);
  let lame = Encoder::new(b"LAME3.100").unwrap();
  let gapless = Gapless::new(576, 1000).unwrap();
  let gain = ReplayGain::new().with_track(Gain::from_tenths(-65).unwrap());
  let first = header(Version::Mpeg1, Layer::III, 9, 0, false, ChannelMode::Stereo);
  let frames: Vec<Vec<u8>> = (0..10).map(|index| filled(first, index)).collect();
  let settle = |writer: &mut Writer| {
    writer.set_gapless(gapless);
    writer.set_replay_gain(gain);
  };
  let lost = Uncarried::Gapless {
    delay: 576,
    padding: 1000,
  };

  // Everything has its place: nothing to report.
  let options = Options::new(Layer::III)
    .with_encoder(lame)
    .with_bit_rate_kind(BitRateKind::Variable)
    .with_id3v2(tag);
  let (writer, _) = Writer::open(&options).unwrap();
  assert!(writer.report().is_empty());
  let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), settle);
  assert!(finished.report().is_empty());
  let xing = Parsed::read(&stream).xing().unwrap();
  assert_eq!((&xing.id, &xing.encoder), (b"Xing", b"LAME3.100"));
  // The gain's name, its originator — determined automatically — its
  // sign and its tenths of a decibel.
  assert_eq!(xing.track_gain, (1 << 13) | (3 << 10) | (1 << 9) | 65);
  assert_eq!(xing.album_gain, 0);

  // A sink that cannot seek: known at open, but for what the caller
  // states afterwards.
  let unseekable = options.with_sink(Sink::Unseekable);
  let (writer, _) = Writer::open(&unseekable).unwrap();
  let at_open = [
    Uncarried::FrameCount,
    Uncarried::SeekTable,
    Uncarried::AudioChecksum,
    Uncarried::Encoder,
    Uncarried::BitRateKind {
      read: BitRateKind::Constant,
    },
  ];
  assert_eq!(writer.report().uncarried(), at_open);
  let (stream, finished) = write(&unseekable, frames.iter().map(Vec::as_slice), settle);
  assert_eq!(finished.report().uncarried()[..5], at_open);
  assert_eq!(
    finished.report().uncarried()[5..],
    [lost, Uncarried::ReplayGain]
  );
  assert!(finished.patch().is_none());
  let parsed = Parsed::read(&stream);
  assert!(parsed.xing().is_none());
  assert_eq!(parsed.frames.len(), 10);
  assert_eq!(finished.len(), (parsed.id3v2.len() + 10 * 417) as u64);

  // A stream of no frame: the tags, and no Xing frame to hold the rest
  // — and the ID3v1 title, which FFmpeg reads none of beside the ID3v2
  // one.
  let with_tail = options.with_id3v1(Id3v1::new().with_title("W5"));
  let (stream, finished) = write(&with_tail, [], settle);
  assert_eq!(
    finished.report().uncarried(),
    [
      Uncarried::Id3v1Unread,
      Uncarried::Encoder,
      Uncarried::BitRateKind {
        read: BitRateKind::Constant,
      },
      lost,
      Uncarried::ReplayGain,
      Uncarried::LowProbeScore { chained: 0 },
      Uncarried::ShortStream { frames: 0 }
    ]
  );
  assert!(finished.patch().is_none());
  assert_eq!((finished.frames(), finished.header()), (0, None));
  assert_eq!(stream.len(), 33 + 128);
  // No tag and no frame: no byte.
  let (stream, finished) = write(&Options::new(Layer::III), [], |_| {});
  assert!(stream.is_empty() && finished.is_empty() && finished.report().is_empty());

  // Layers I and II: frames alone.
  for layer in [Layer::I, Layer::II] {
    let options = Options::new(layer)
      .with_encoder(lame)
      .with_bit_rate_kind(BitRateKind::Variable)
      .with_id3v2(tag)
      .with_id3v1(Id3v1::new().with_title("W5"));
    let (writer, mut head) = Writer::open(&options).unwrap();
    assert!(head.is_empty() && head.next().is_none());
    let at_open = [
      Uncarried::Id3v2,
      Uncarried::Id3v1,
      Uncarried::FrameCount,
      Uncarried::Encoder,
      Uncarried::BitRateKind {
        read: BitRateKind::Constant,
      },
    ];
    assert_eq!(writer.report().uncarried(), at_open);
    let first = header(Version::Mpeg1, layer, 9, 0, false, ChannelMode::Stereo);
    let frames: Vec<Vec<u8>> = (0..10).map(|index| filled(first, index)).collect();
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), settle);
    assert!(stream == frames.concat(), "{layer:?}: frames alone");
    assert_eq!(
      finished.report().uncarried()[5..],
      [lost, Uncarried::ReplayGain]
    );
    // Nothing stated, of either sink: the count alone, at open.
    for sink in [Sink::Seekable, Sink::Unseekable] {
      let options = Options::new(layer).with_sink(sink);
      let (writer, _) = Writer::open(&options).unwrap();
      assert_eq!(writer.report().uncarried(), [Uncarried::FrameCount]);
      let (_, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
      assert_eq!(finished.report().uncarried(), [Uncarried::FrameCount]);
    }
    // An ID3v2 tag such a stream would not carry is not judged either.
    let empty = Options::new(layer).with_id3v2(Id3v2::new());
    assert!(Writer::open(&empty).is_ok());
  }
  // Layer III judges it, before a byte.
  let empty = Options::new(Layer::III).with_id3v2(Id3v2::new());
  assert_eq!(
    Writer::open(&empty).map(|_| ()).unwrap_err(),
    mpegoat::OpenError::Id3v2(mpegoat::Id3v2Refusal::Empty)
  );
}

/// **W6 — the first frame's refusal opens nothing.** A stream whose first
/// offers are refused has no header, reserves nothing and counts nothing;
/// the first frame that is taken opens it, and it is that frame's stream.
#[test]
fn w6_a_refused_first_frame_opens_nothing() {
  let (mut writer, _) = Writer::open(&Options::new(Layer::III)).unwrap();
  let layer2 = silent(header(
    Version::Mpeg1,
    Layer::II,
    9,
    0,
    false,
    ChannelMode::Stereo,
  ));
  assert_eq!(
    writer.frame(&layer2).map(|_| ()).unwrap_err(),
    FrameRefusal::Layer {
      declared: Layer::III,
      offered: Layer::II
    }
  );
  assert_eq!(
    writer.frame(&[0xFF, 0xFB, 0x90]).map(|_| ()).unwrap_err(),
    FrameRefusal::Truncated { len: 3 }
  );
  assert_eq!(
    writer.frame(&[0, 0, 0, 0]).map(|_| ()).unwrap_err(),
    FrameRefusal::Header(HeaderRefusal::Sync)
  );
  assert!(writer.is_empty() && writer.header().is_none());

  // A 22.05 kHz mono frame opens it; a 44.1 kHz one is then another
  // stream's, though it would have opened this one a moment before.
  let mono = filled(
    header(Version::Mpeg2, Layer::III, 4, 0, false, ChannelMode::Mono),
    1,
  );
  let other = filled(
    header(Version::Mpeg1, Layer::III, 9, 0, false, ChannelMode::Mono),
    2,
  );
  let reserved = writer.frame(&mono).unwrap().reserved().to_vec();
  // Its Xing frame is of 56 kbit/s, the first rate from the frame's 32
  // whose frame — 182 bytes — holds the 169 the tag ends at; and as
  // reserved, marked original against the frame, which is not.
  assert_eq!(reserved[..4], [0xFF, 0xF3, 0x70, 0xC4]);
  assert_eq!(reserved.len(), 182);
  let first = writer.header().unwrap();
  assert_eq!(
    writer.frame(&other).map(|_| ()).unwrap_err(),
    FrameRefusal::Stream {
      first,
      offered: FrameHeader::parse(other[..4].try_into().unwrap()).unwrap()
    }
  );
  assert_eq!(writer.frames(), 1);
}

/// **W7 — a delay readers will not heed is written, and reported by name.**
/// The Xing frame holds the delay and padding whatever encoder it names,
/// and FFmpeg and symphonia take them only beside a string that opens
/// with `LAME`, `Lavf` or `Lavc` (F9 holds FFmpeg to that, R2 symphonia).
/// Stated beside any other string — or beside none, which is the
/// options' default — they are in the file all the same, and `finish`
/// says those readers will not heed them; stated beside one of the
/// three, there is nothing to say.
///
/// And where the Xing frame gives a reader no delay and padding, it names
/// each reader that drops the decoder's own 529 samples all the same (B25
/// holds both to it): none stated, FFmpeg beside one of the three strings,
/// and mpg123 beside any or none; stated beside no string, mpg123, which
/// takes them beside any other. With no Xing frame, neither.
///
/// Whatever is stated is reported as stated: a padding with no delay,
/// as `from_skip_samples` makes of a first packet that skips no more
/// than the decoder's own delay; and a delay and padding of zero, which
/// the tag cannot tell from none stated, but the writer can: a padding
/// below the decoder's delay, as every other is
/// ([`Uncarried::PaddingBelowDecoderDelay`]).
///
/// Under Miri, of four strings — two taken, two not — and two figures,
/// in streams of seven frames.
#[test]
fn w7_a_delay_readers_will_not_heed_is_reported() {
  let first = header(Version::Mpeg1, Layer::III, 9, 0, false, ChannelMode::Stereo);
  // Seven at the least, which FFmpeg's probe asks of a stream with no Xing
  // frame to be sure of the file.
  let count = if cfg!(miri) { 7 } else { 10 };
  let frames: Vec<Vec<u8>> = (0..count).map(|index| filled(first, index)).collect();
  let gapless = Gapless::new(576, 1000).unwrap();
  let unheeded = Uncarried::GaplessUnheeded {
    delay: 576,
    padding: 1000,
  };
  let stated = [
    gapless,
    Gapless::new(0, 800).unwrap(),
    Gapless::from_skip_samples(529, 271).unwrap(),
    Gapless::NONE,
  ];
  assert_eq!(stated[1], stated[2]);
  let finish = |options: &Options<'_>, gapless: Option<Gapless>| {
    let (stream, finished) = write(options, frames.iter().map(Vec::as_slice), |writer| {
      if let Some(gapless) = gapless {
        writer.set_gapless(gapless)
      }
    });
    let xing = Parsed::read(&stream).xing().expect("a Xing frame");
    // Written, whoever is named; zeros where nothing was stated.
    let written = gapless.unwrap_or(Gapless::NONE);
    assert_eq!(
      (xing.delay, xing.padding),
      (written.delay() as u32, written.padding() as u32)
    );
    finished.report().uncarried().to_vec()
  };
  let dropped = |reader| Uncarried::DecoderDelayTrimmed { reader };

  // The default: no encoder named.
  let report = finish(&Options::new(Layer::III), Some(gapless));
  assert_eq!(report, [unheeded, dropped(Reader::Mpg123)]);
  assert_eq!(
    dropped(Reader::Mpg123).to_string(),
    "the first 529 samples, to mpg123: it drops them as the decoder's own delay, as the Xing \
     frame gives it no delay and padding to trim by"
  );
  assert_eq!(
    unheeded.to_string(),
    "the encoder delay of 576 samples and padding of 1000, to FFmpeg and symphonia: written, \
     and taken only beside an encoder string that opens with LAME, Lavf or Lavc"
  );

  let names = [
    (&b"LAME3.100"[..], true),
    (b"Lavc62.11", true),
    (b"", false),
    (b"LAM", false),
    (b"LAME", true),
    (b"Lavf", true),
    (b"Lavf lame", true),
    (b"lame3.100", false),
    (b"Lav", false),
    (b"mpegoat", false),
    (b"XLAME", false),
  ];
  // Every string is judged; a stream is written of each — under Miri of the
  // first four, with the first figures and none.
  let (written, stated) = match cfg!(miri) {
    true => (4, &[stated[0], stated[3]][..]),
    false => (names.len(), &stated[..]),
  };
  for (index, (name, heeded)) in names.into_iter().enumerate() {
    let encoder = Encoder::new(name).unwrap();
    assert_eq!(encoder.is_heeded(), heeded, "{name:?}");
    if index >= written {
      continue;
    }
    let options = Options::new(Layer::III).with_encoder(encoder);
    for &gapless in stated {
      let what = format!("{name:?}, {gapless:?}");
      let report = finish(&options, Some(gapless));
      let mut named = Vec::new();
      if gapless == Gapless::NONE {
        named.push(Uncarried::PaddingBelowDecoderDelay { padding: 0 });
      }
      if !heeded {
        named.push(Uncarried::GaplessUnheeded {
          delay: gapless.delay(),
          padding: gapless.padding(),
        });
      }
      named.extend(name.is_empty().then_some(dropped(Reader::Mpg123)));
      assert_eq!(report, named, "{what}");
    }
    // Nothing stated: nothing a reader could fail to heed, and the
    // decoder's own delay dropped.
    let mut named = Vec::from_iter(heeded.then_some(dropped(Reader::Ffmpeg)));
    named.push(dropped(Reader::Mpg123));
    assert_eq!(finish(&options, None), named, "{name:?}");
  }
  assert!(Encoder::LAVF.is_heeded() && Encoder::LAVF_LAME.is_heeded());
  assert!(!Encoder::NONE.is_heeded());

  // No Xing frame at all: not carried, which is the other name, and not
  // both — zeros stated too; and nothing where nothing was stated.
  let unseekable = Options::new(Layer::III).with_sink(Sink::Unseekable);
  for &gapless in stated {
    let (_, finished) = write(&unseekable, frames.iter().map(Vec::as_slice), |writer| {
      writer.set_gapless(gapless)
    });
    assert_eq!(
      finished.report().uncarried()[3..],
      [Uncarried::Gapless {
        delay: gapless.delay(),
        padding: gapless.padding()
      }],
      "{gapless:?}"
    );
  }
  let (_, finished) = write(&unseekable, frames.iter().map(Vec::as_slice), |_| {});
  assert_eq!(finished.report().uncarried().len(), 3);
}

/// **W8 — a version 2.3 tag that unsynchronisation put a zero into a
/// frame of is reported at open, for FFmpeg misreads it; and one written
/// with the scheme at all, for mpg123 skips it.** The scheme
/// puts a zero after a `0xFF` that would read as a sync word, and version
/// 2.3 counts a frame's size before the zeros went in — which FFmpeg's
/// reader does not (F4 holds FFmpeg to that). So a version 2.3 tag the
/// scheme put a zero into a frame of is written as the format has it,
/// and named in the report before a byte of it is yielded. A zero after
/// the last frame's last byte, where that is `0xFF` — before the padding,
/// or at the tag's end — FFmpeg reads as padding (F4 again): written, and
/// not named. A tag the scheme left as it was — no two of its bytes read
/// as a sync word — is written without it, the same bytes as a tag that
/// never asked for it, its flag unset; nor is it named. Every version 2.3
/// tag written with the flag set mpg123 skips whole, and it is named for
/// that, the zero in a frame or not. Nor is a version 2.4 tag named,
/// whose unsynchronisation FFmpeg reads right, nor a layer that carries
/// no tag at all, which has its own name.
#[test]
fn w8_a_tag_ffmpeg_misreads_is_reported_at_open() {
  use mpegoat::Id3v2Version::{V3, V4};

  let bytes = |options: &Options<'_>| write(options, [], |_| {}).0;
  // UTF-16 with its byte order mark, `FF FE`: a zero goes in.
  let marked = [TextFrame::new(FrameId::TIT2, "Zwischenspiel — entr’acte")];
  // ISO-8859-1, and no `0xFF` in the tag: none does.
  let plain = [TextFrame::new(FrameId::TIT2, "W8")];
  // And a last frame that ends on `0xFF`: a zero goes in after it.
  let ending = [Picture::new(b"BM\xFF")];
  for (text, pictures, version, on, padding, named, changed) in [
    (&marked, &[][..], V3, true, 0, true, true),
    (&marked, &[], V3, false, 0, false, false),
    (&plain, &[], V3, true, 0, false, false),
    (&plain, &ending, V3, true, 0, false, true),
    (&plain, &ending, V3, true, 10, false, true),
    // Version 2.4 marks a frame where a zero goes into it alone (ID3v2.4
    // structure §6.1): its UTF-8 holds no `0xFF`, so no text frame is,
    // and a picture that ends on one is.
    (&marked, &[], V4, true, 0, false, false),
    (&plain, &[], V4, true, 0, false, false),
    (&plain, &ending, V4, true, 0, false, true),
  ] {
    let what = format!(
      "{:?} and {} pictures in {version:?}, unsynchronised: {on}, padding: {padding}",
      text[0],
      pictures.len()
    );
    let tag = Id3v2::new()
      .with_version(version)
      .with_text(text)
      .with_pictures(pictures)
      .with_padding(padding);
    let options = Options::new(Layer::III).with_id3v2(tag.with_unsynchronisation(on));
    let (writer, _) = Writer::open(&options).unwrap();
    let skipped = version == V3 && changed;
    let expected = [Uncarried::Id3v2Unsynchronised, Uncarried::Id3v2Skipped];
    assert_eq!(
      writer.report().uncarried(),
      &expected[usize::from(!named)..1 + usize::from(skipped)],
      "{what}"
    );
    let without = bytes(&Options::new(Layer::III).with_id3v2(tag));
    let with = bytes(&options);
    assert_eq!(with[10..] != without[10..], changed, "{what}");
    if version == V3 {
      // Flagged where a zero went in; and where none did, the tag that
      // never asked for the scheme, byte for byte.
      assert_eq!(with[5] == 0x80, changed, "{what}");
      if !changed {
        assert!(with == without, "{what}");
      }
    } else {
      // Flagged where every frame is marked: here the title never is.
      assert_eq!(with[5], 0, "{what}");
      if !changed {
        assert!(with == without, "{what}");
      }
    }
  }
  assert_eq!(
    Uncarried::Id3v2Unsynchronised.to_string(),
    "the ID3v2 tag, to FFmpeg: written as version 2.3 has it, with the zeros of \
     unsynchronisation in it, which FFmpeg's reader misreads"
  );
  assert_eq!(
    Uncarried::Id3v2Skipped.to_string(),
    "the ID3v2 tag, to mpg123: of version 2.3 and unsynchronised, which mpg123 skips whole"
  );

  // A layer that carries no tag: not carried, and nothing to misread.
  let tag = Id3v2::new()
    .with_version(V3)
    .with_unsynchronisation(true)
    .with_text(&marked);
  let (writer, _) = Writer::open(&Options::new(Layer::II).with_id3v2(tag)).unwrap();
  assert_eq!(
    writer.report().uncarried(),
    [Uncarried::Id3v2, Uncarried::FrameCount]
  );
}

/// **W9 — a stream so short that FFmpeg takes the ID3v1 tag after it for
/// more stream is reported at `finish`.** FFmpeg measures the file from
/// after the Xing frame's header, and where that is more than the frame
/// counts by over a sixteenth of the count, it drops the count of frames
/// as a concatenated file's (F10 holds FFmpeg to that). Before an ID3v1
/// tag, the measure is the count and 124 bytes more: a count of 1983 bytes
/// is named, and one of 1984 is not; nor is either without the tag, nor a
/// stream of no Xing frame, which has no count to drop.
#[test]
fn w9_a_count_ffmpeg_will_drop_is_reported() {
  let at = |bit_rate, padding, seed| {
    filled(
      header(
        Version::Mpeg1,
        Layer::III,
        bit_rate,
        0,
        padding,
        ChannelMode::Stereo,
      ),
      seed,
    )
  };
  // The Xing frame is of the first frame's 128 kbit/s, 417 bytes; then
  // 417, 1044 or 1045 at 320 kbit/s, and 105 at 32 kbit/s.
  let short = [at(9, false, 1), at(14, false, 2), at(1, true, 3)];
  let shortest_not = [at(9, false, 1), at(14, true, 2), at(1, true, 3)];
  let long: Vec<Vec<u8>> = (0..10).map(|index| at(9, false, index)).collect();
  let gapless = Gapless::new(576, 1000).unwrap();
  let lame = Encoder::new(b"LAME3.100").unwrap();
  let options = Options::new(Layer::III)
    .with_encoder(lame)
    .with_bit_rate_kind(BitRateKind::Variable);
  let tagged = options.with_id3v1(Id3v1::new().with_title("W9"));
  for (frames, bytes, named) in [
    (&short[..], 1983, true),
    (&shortest_not[..], 1984, false),
    (&long[..], 11 * 417, false),
  ] {
    for (options, tag) in [(&tagged, true), (&options, false)] {
      let (stream, finished) = write(options, frames.iter().map(Vec::as_slice), |writer| {
        writer.set_gapless(gapless)
      });
      // The count is the stream's, from the Xing frame's first byte.
      assert_eq!(Parsed::read(&stream).xing().unwrap().bytes, bytes);
      // Three frames and the Xing frame are too few for FFmpeg's probe
      // to be sure of (W15).
      let probed = (frames.len() < 6).then_some(Uncarried::LowProbeScore { chained: 4 });
      assert_eq!(probed, probe_report(&stream));
      let named = (named && tag).then_some(Uncarried::FrameCountUnheeded { bytes });
      assert_eq!(
        finished.report().uncarried(),
        named.into_iter().chain(probed).collect::<Vec<_>>(),
        "{bytes} bytes, tag: {tag}"
      );
    }
  }
  assert_eq!(
    Uncarried::FrameCountUnheeded { bytes: 1983 }.to_string(),
    "the count of frames, and the padding with it, to FFmpeg: written, and dropped, as the ID3v1 \
     tag after a stream of 1983 bytes makes the file a concatenated one to FFmpeg"
  );

  // No Xing frame: no count to drop, but what a sink that cannot seek
  // leaves out, and the three frames FFmpeg's probe is not sure of.
  let unseekable = tagged.with_sink(Sink::Unseekable);
  let (_, finished) = write(&unseekable, short.iter().map(Vec::as_slice), |_| {});
  assert_eq!(
    finished.report().uncarried(),
    [
      Uncarried::FrameCount,
      Uncarried::SeekTable,
      Uncarried::AudioChecksum,
      Uncarried::Encoder,
      Uncarried::BitRateKind {
        read: BitRateKind::Constant
      },
      Uncarried::LowProbeScore { chained: 3 },
    ]
  );
}

/// **W10 — the fullest report a stream can have holds every line of it.**
/// No stream has all the report's lines: a Xing frame's absence, which
/// leaves out six things, is what the lines of what a Xing frame holds
/// and readers drop — and a gain it cuts — cannot be beside; a free
/// format stream is searched by FFmpeg from no header, so skips no frame;
/// a text frame FFmpeg takes at the tag's top level, where it would read
/// the frame otherwise, keeps it from reading the ID3v1 tag — a `TXXX`
/// of a replay gain among them — so the tag it does not read is named
/// one line, where six fields it misreads are six; a layer I or II
/// stream, which leaves out both tags, judges neither; and a cut stated
/// takes the place of the line of audio taken from before the stream. The
/// fullest this law knows is of 40 — a sink that cannot seek under a named
/// encoder of a variable bit rate, a delay and a replay gain; two free
/// format frames past 3460 bytes, of which mpg123 finds no spacing and
/// FFmpeg's probe chains none, the first stated a cut, whose audio starts
/// before it, the second a join after a padding; a version 2.4 tag whose
/// text of its own is an empty value and a list that opens with one, a
/// chapter of a frame of 128 bytes, of which no other line says anything,
/// a chapter of a genre that opens with a number, a key two frames share
/// and a key that is another frame's, and one of no title, and a picture
/// whose description ends in a space; and every ID3v1 field cut, respelled
/// and misread, and a genre past FFmpeg's list — and the report holds every
/// one of them, in the order they were found, none dropped.
#[test]
fn w10_the_fullest_report_holds_every_line() {
  use mpegoat::{Chapter, Id3v1Field, Id3v2Version, Place};

  let first = header(Version::Mpeg1, Layer::III, 9, 0, false, ChannelMode::Stereo);
  // Two free format frames past 3460 bytes, of which mpg123 finds no
  // spacing: the first cut from a recording, its audio starting 1 byte
  // before it; the second joined on, after a padding of 100 samples.
  let mut frame = free_frame(first, 3500, false, 1);
  frame[5] |= 0x80;
  let next = free_frame(first, 3500, false, 2);
  // An empty first value, which FFmpeg does not take: FFmpeg takes no
  // text from the tag, and reads the ID3v1 tag. And a list opening with
  // one, which libmpg123 drops.
  let dropped = ["", "x"];
  let text = [
    TextFrame::new(FrameId::TALB, ""),
    TextFrame::list(FrameId::TIT2, &dropped),
  ];
  let pictures = [
    Picture::new(b"BM").with_description("kept"),
    Picture::new(b"BM").with_description("trimmed "),
  ];
  let note = "w".repeat(130);
  let misread = [
    TextFrame::new(FrameId::TCON, "80s Pop"),
    TextFrame::new(FrameId::new(*b"TIT3"), &note),
  ];
  let chapter = [
    TextFrame::new(FrameId::TCON, "80s Pop"),
    TextFrame::new(FrameId::TIT2, "Overture"),
    TextFrame::user("Title", "Ouverture"),
    TextFrame::user("TCMP", "1"),
  ];
  let chapters = [
    Chapter::new(0, 26, &misread),
    Chapter::new(26, 52, &chapter),
    Chapter::new(52, 78, &[]),
  ];
  // 31 characters: the first ISO-8859-1's and past ASCII, the rest none
  // of ISO-8859-1's; and five for the year.
  let long = format!("é{}", "—".repeat(30));
  let options = Options::new(Layer::III)
    .with_sink(Sink::Unseekable)
    .with_encoder(Encoder::new(b"LAME3.100").unwrap())
    .with_bit_rate_kind(BitRateKind::Variable)
    .with_id3v2(
      Id3v2::new()
        .with_version(Id3v2Version::V4)
        .with_text(&text)
        .with_pictures(&pictures)
        .with_chapters(&chapters),
    )
    .with_id3v1(
      Id3v1::new()
        .with_title(&long)
        .with_artist(&long)
        .with_album(&long)
        .with_year("é二〇二六")
        .with_comment(&long)
        .with_genre(200),
    );
  let frames = [
    (Some(Seam::NONE), &frame[..]),
    (Some(Seam::new(100, 0)), &next[..]),
  ];
  let (_, finished) = write_spliced(&options, frames, |writer| {
    writer.set_gapless(Gapless::new(576, 1000).unwrap());
    writer.set_replay_gain(ReplayGain::new().with_track(Gain::from_tenths(-65).unwrap()));
  });
  let in_chapter = |chapter, frame| Place::ChapterText { chapter, frame };
  let mut every = vec![
    Uncarried::Id3v2EmptyText { at: Place::Text(0) },
    Uncarried::Id3v2ValuesUnread { at: Place::Text(1) },
    Uncarried::Id3v2GenreRenamed {
      at: in_chapter(1, 0),
    },
    Uncarried::Id3v2KeyShared {
      at: in_chapter(1, 2),
      first: in_chapter(1, 1),
    },
    Uncarried::Id3v2KeyRenamed {
      at: in_chapter(1, 3),
    },
    Uncarried::Id3v2ChapterMisread {
      at: in_chapter(0, 1),
    },
    Uncarried::Id3v2ChapterUntitled { chapter: 2 },
    Uncarried::Id3v2EmptyValuesDropped { at: Place::Text(1) },
    Uncarried::Id3v2ChaptersUnread,
    Uncarried::Id3v2DescriptionTrimmed { picture: 1 },
  ];
  for field in [
    Id3v1Field::Title,
    Id3v1Field::Artist,
    Id3v1Field::Album,
    Id3v1Field::Year,
    Id3v1Field::Comment,
  ] {
    every.push(Uncarried::Id3v1Cut { field });
    every.push(Uncarried::Id3v1Respelled { field });
    every.push(Uncarried::Id3v1Misread { field });
  }
  every.extend([
    Uncarried::Id3v1Misread {
      field: Id3v1Field::Genre,
    },
    Uncarried::FrameCount,
    Uncarried::SeekTable,
    Uncarried::AudioChecksum,
    Uncarried::Encoder,
    Uncarried::BitRateKind {
      read: BitRateKind::Constant,
    },
    Uncarried::FreeFormat,
    Uncarried::Unsynced,
    Uncarried::Gapless {
      delay: 576,
      padding: 1000,
    },
    Uncarried::ReplayGain,
    Uncarried::LowProbeScore { chained: 0 },
    Uncarried::ShortStream { frames: 2 },
    // Of the sound as stated, from the delay and the decoder's 529 to the
    // padding, 1105 to 1833: the first frame, which lacks audio, to the
    // join; the padding at the join; and the first frame's last samples
    // its padding leaves within the 529, out of the decoder with the
    // second, and of the second, a granule and the 480 past the 529, to
    // the padding.
    Uncarried::CutHistory {
      samples: 1152 - (576 + 529),
    },
    Uncarried::JoinTrim { samples: 100 },
    Uncarried::JoinHistory {
      samples: (529 - 100) + (2304 + 529 - 1000) - (1152 + 529),
    },
  ]);
  assert_eq!(every.len(), 40);
  assert_eq!(finished.report().uncarried(), every);
}

/// **W17 — a stream whose first frame takes audio from before it is
/// reported, with the bytes it takes, and no other is.** The field is the
/// first of a layer III frame's side information, after the header and
/// its CRC: nine bits of MPEG-1 and eight of the lower sampling
/// frequencies, each bit of it set here by hand. For each version, one
/// channel and two, with a CRC and without, of a stated bit rate and of
/// none, into a sink of either kind: the first frame's is named at that
/// frame, once, of every value that is not zero, whatever the field's
/// neighbours hold; the second frame's, which looks back within the
/// stream, is not, nor is a layer I or II frame's, whose bytes there are
/// something else.
#[test]
fn w17_audio_taken_from_before_the_stream_is_reported() {
  /// `frame` with a CRC, its bit cleared, or as it is; its field's bits
  /// `value` and every other bit of the 16 there set.
  fn with(frame: &[u8], crc: bool, lsf: bool, value: u16) -> Vec<u8> {
    let mut frame = frame.to_vec();
    if crc {
      frame[1] &= !1;
      frame[4..6].copy_from_slice(&[0xFF; 2]);
    }
    let at = if crc { 6 } else { 4 };
    let field = match lsf {
      true => value << 8 | 0xFF,
      false => value << 7 | 0x7F,
    };
    frame[at..at + 2].copy_from_slice(&field.to_be_bytes());
    frame
  }
  let cut = |finished: &[Uncarried]| -> Vec<u16> {
    finished
      .iter()
      .filter_map(|line| match line {
        Uncarried::ReservoirCut { bytes } => Some(*bytes),
        _ => None,
      })
      .collect()
  };
  let mut judged = 0;
  for (version, lsf) in [
    (Version::Mpeg1, false),
    (Version::Mpeg2, true),
    (Version::Mpeg25, true),
  ] {
    let values: &[u16] = match lsf {
      true => &[0, 1, 2, 4, 8, 16, 32, 64, 128, 255],
      false => &[0, 1, 2, 4, 8, 16, 32, 64, 128, 256, 255, 489, 511],
    };
    for mode in [ChannelMode::JointStereo, ChannelMode::Mono] {
      let coded = header(version, Layer::III, 8, 0, false, mode);
      for (plain, crc, sink) in [
        (filled(coded, 1), false, Sink::Seekable),
        (filled(coded, 1), true, Sink::Seekable),
        (filled(coded, 1), false, Sink::Unseekable),
        (free_frame(coded, 500, false, 1), false, Sink::Seekable),
        (free_frame(coded, 500, false, 1), true, Sink::Unseekable),
      ] {
        for &value in values {
          let what = format!("{version:?}, {mode:?}, CRC {crc}, {sink:?}, {value}");
          let first = with(&plain, crc, lsf, value);
          let second = with(&plain, crc, lsf, 77);
          let expected: Vec<u16> = (value != 0).then_some(value).into_iter().collect();
          let options = Options::new(Layer::III).with_sink(sink);
          let (mut writer, _) = Writer::open(&options).unwrap();
          writer.frame(&first).unwrap();
          assert_eq!(cut(writer.report().uncarried()), expected, "{what}");
          writer.frame(&second).unwrap();
          let finished = writer.finish();
          assert_eq!(cut(finished.report().uncarried()), expected, "{what}");
          judged += 1;
        }
      }
    }
  }
  assert_eq!(judged, 5 * 2 * (13 + 10 + 10));
  for layer in [Layer::I, Layer::II] {
    let mut frame = filled(
      header(Version::Mpeg1, layer, 8, 0, false, ChannelMode::Stereo),
      1,
    );
    frame[4..8].copy_from_slice(&[0xFF; 4]);
    let (_, finished) = write(&Options::new(layer), [&frame[..], &frame[..]], |_| {});
    assert!(cut(finished.report().uncarried()).is_empty());
  }
  assert_eq!(
    Uncarried::ReservoirCut { bytes: 489 }.to_string(),
    "the audio the first frames take from before the stream: the 489 bytes before it, which \
     they are decoded without"
  );
}

/// **W18 — a cut and a join stated are reported as the frames show them,
/// and none where none is stated.** Of layer III frames of 128 kbit/s at
/// 44.1 kHz, with 381 bytes for audio each — 379 with a CRC — the bytes
/// back each one's audio starts at set by hand, and of layer II frames.
/// Past a cut, the frames whose audio starts before it, and after them a
/// granule and the filterbank's 480 samples, are decoded without what was
/// before it ([`mpegoat::seam`]) — and the frames whose audio holds the two
/// bytes libmpg123 blanks of a frame with a CRC that lacks audio — of
/// which the report counts those past the delay stated and the decoder's
/// 529 ([`Uncarried::CutHistory`]), from the first sample where no delay
/// is stated; of layer II, the 480 alone, past the delay. At a join it
/// counts the padding and delay ([`Uncarried::JoinTrim`]), and the piece
/// before's samples that its padding leaves within the decoder's 529, with
/// the joined piece's decoded so past its delay and the 529
/// ([`Uncarried::JoinHistory`]): of each join, summed. Each counts only the
/// samples in the sound the stream's delay and padding leave, and says
/// nothing where they drop it all, partly or wholly, at the stream's start
/// or its end, of the first joins and the last; each sample is counted
/// once, as what it is — a padding past the sound of the piece before, or
/// a delay past its own samples, is taken as those samples, and the
/// samples a padding or a delay takes are not the sound's — and of 39
/// joins, those of the middle, which nothing drops, in full. Not stated, a
/// first frame's audio from before it is reported alone
/// ([`Uncarried::ReservoirCut`]); a cut's padding and delay are not read; a
/// statement before a frame refused is kept for the next, the last of two
/// is taken, and one after the last frame states nothing.
#[test]
fn w18_cuts_and_joins_are_reported_as_the_frames_show_them() {
  use Uncarried::{CutHistory, JoinHistory, JoinTrim, ReservoirCut};

  const FRAME: u64 = 1152;
  // A granule and the filterbank's 480.
  const CARRIED: u64 = 576 + 480;
  assert_eq!(u64::from(mpegoat::seam::CARRIED), CARRIED);
  assert_eq!(mpegoat::seam::FILTERBANK, 480);
  let coded = header(
    Version::Mpeg1,
    Layer::III,
    9,
    0,
    false,
    ChannelMode::JointStereo,
  );
  // A frame whose audio starts `back` bytes before it, with a CRC or
  // without.
  let frame = |back: u16, crc: bool| {
    let mut frame = filled(coded, u64::from(back) + 1);
    let at = if crc { 6 } else { 4 };
    if crc {
      frame[1] &= !1;
    }
    let field = back << 7 | u16::from_be_bytes([frame[at], frame[at + 1]]) & 0x7F;
    frame[at..at + 2].copy_from_slice(&field.to_be_bytes());
    frame
  };
  let plain = |back| (None, frame(back, false));
  let protected = |back| (None, frame(back, true));
  // The lines of cuts and joins of `frames`, each with its statement.
  let lines = |layer, frames: &[(Option<Seam>, Vec<u8>)], gapless: Option<Gapless>| {
    let frames = frames.iter().map(|(seam, frame)| (*seam, frame.as_slice()));
    let (_, finished) = write_spliced(&Options::new(layer), frames, |writer| {
      if let Some(gapless) = gapless {
        writer.set_gapless(gapless);
      }
    });
    let lines = finished.report().uncarried().iter().copied();
    let of = |line: &Uncarried| {
      matches!(
        line,
        ReservoirCut { .. } | CutHistory { .. } | JoinTrim { .. } | JoinHistory { .. }
      )
    };
    lines.filter(of).collect::<Vec<_>>()
  };
  let three = |frames: &[(Option<Seam>, Vec<u8>)], gapless| lines(Layer::III, frames, gapless);
  let cut = Some(Seam::NONE);

  // Not stated: the first frame's bytes from before it, alone.
  assert_eq!(
    three(&[plain(100), plain(0)], None),
    [ReservoirCut { bytes: 100 }]
  );
  assert_eq!(three(&[plain(0), plain(0)], None), []);
  // A cut that takes nothing from before it: a granule and the 480, from
  // the first sample, or past the delay and the 529.
  let whole = [(cut, frame(0, false)), plain(0)];
  let skip = |samples| Some(Gapless::from_skip_samples(samples, 0).unwrap());
  assert_eq!(three(&whole, None), [CutHistory { samples: CARRIED }]);
  assert_eq!(
    three(&whole, Some(Gapless::NONE)),
    [CutHistory {
      samples: CARRIED - 529
    }]
  );
  assert_eq!(three(&whole, skip(1055)), [CutHistory { samples: 1 }]);
  assert_eq!(three(&whole, skip(1056)), []);
  // Of a sound the padding ends 833 or 529 in, to there.
  let padding = |padding| Some(Gapless::new(0, padding).unwrap());
  assert_eq!(
    three(&whole, padding(2000)),
    [CutHistory {
      samples: 2304 + 529 - 2000 - 529
    }]
  );
  assert_eq!(three(&whole, padding(2304)), []);
  // Its padding and delay, not read.
  let stated = [(Some(Seam::new(100, 200)), frame(0, false)), plain(0)];
  assert_eq!(three(&stated, None), [CutHistory { samples: CARRIED }]);
  // The first frame's audio 100 bytes before it: that frame too, of one
  // with a CRC or without, but not the second, whose audio starts at the
  // first's for audio.
  for crc in [false, true] {
    let frames = [(cut, frame(100, crc)), (None, frame(0, crc))];
    assert_eq!(
      three(&frames, None),
      [CutHistory {
        samples: FRAME + CARRIED
      }]
    );
  }
  // The second frame's 450 back, of the first's 381: both.
  assert_eq!(
    three(&[(cut, frame(0, false)), plain(450), plain(0)], None),
    [CutHistory {
      samples: 2 * FRAME + CARRIED
    }]
  );
  // Of 511 bytes held, no frame can start before the cut: the third's 511
  // back, of 762, is within it.
  assert_eq!(
    three(&[(cut, frame(0, false)), plain(0), plain(511)], None),
    [CutHistory { samples: CARRIED }]
  );
  // The two bytes libmpg123 blanks of a first frame with a CRC that lacks
  // audio, the first of its 379: the second frame's audio, 379 back, holds
  // them, and 377 back does not; without a CRC, none are blanked.
  assert_eq!(
    three(
      &[(cut, frame(100, true)), protected(379), protected(0)],
      None
    ),
    [CutHistory {
      samples: 2 * FRAME + CARRIED
    }]
  );
  assert_eq!(
    three(&[(cut, frame(100, true)), protected(377)], None),
    [CutHistory {
      samples: FRAME + CARRIED
    }]
  );
  assert_eq!(
    three(&[(cut, frame(100, false)), plain(381)], None),
    [CutHistory {
      samples: FRAME + CARRIED
    }]
  );

  // A join after three frames, its first `back` bytes back.
  let join = |seam, back| {
    let frames = [
      plain(0),
      plain(0),
      plain(0),
      (Some(seam), frame(back, false)),
      plain(0),
    ];
    three(&frames, None)
  };
  // A padding of 1000 and a delay of 576: played between; the piece
  // before's sound out of the decoder within its padding, the joined
  // one's history within its delay and the 529.
  assert_eq!(join(Seam::new(1000, 576), 0), [JoinTrim { samples: 1576 }]);
  // Of neither, as of two cuts joined: the piece before's last 529, and
  // the joined one's granule and 480 past them.
  assert_eq!(join(Seam::NONE, 0), [JoinHistory { samples: CARRIED }]);
  // Its first frame's audio 200 bytes back, in the piece before: it too.
  assert_eq!(
    join(Seam::NONE, 200),
    [JoinHistory {
      samples: FRAME + CARRIED
    }]
  );
  // A padding of 100: 429 of the piece before, and 527 of its own.
  assert_eq!(
    join(Seam::new(100, 0), 0),
    [
      JoinTrim { samples: 100 },
      JoinHistory {
        samples: 429 + CARRIED - 529
      }
    ]
  );
  // Two joins: their sums.
  let frames = [
    plain(0),
    (Some(Seam::new(100, 0)), frame(0, false)),
    plain(0),
    (Some(Seam::NONE), frame(0, false)),
    plain(0),
  ];
  assert_eq!(
    three(&frames, None),
    [
      JoinTrim { samples: 100 },
      JoinHistory {
        samples: 429 + CARRIED - 529 + CARRIED
      }
    ]
  );

  // The stream's delay or padding across a join: of a padding of 1000
  // and a delay of 576 after one frame, played from 681 to 2257, the
  // sound from 2029 holds 228 of them, and from 2257 none.
  let at = |before: usize, seam, after: usize| {
    let mut frames = vec![plain(0); before];
    frames.push((Some(seam), frame(0, false)));
    frames.extend(vec![plain(0); after]);
    frames
  };
  let delay = |delay| Some(Gapless::new(delay, 0).unwrap());
  let early = at(1, Seam::new(1000, 576), 3);
  assert_eq!(three(&early, None), [JoinTrim { samples: 1576 }]);
  assert_eq!(
    three(&early, delay(1500)),
    [JoinTrim {
      samples: 2257 - (1500 + 529)
    }]
  );
  assert_eq!(three(&early, delay(1728)), []);
  // After three frames, from 2985 to 4561: the sound to 4289 holds 1304,
  // and to 2985 none.
  let late = at(3, Seam::new(1000, 576), 1);
  assert_eq!(
    three(&late, padding(2000)),
    [JoinTrim {
      samples: 5760 + 529 - 2000 - 2985
    }]
  );
  assert_eq!(three(&late, padding(5760 + 529 - 2985)), []);
  // Of a join of neither, the piece before's last 529 and the joined
  // one's 527 past them: the sound to 4289 holds the 529 and 304.
  assert_eq!(
    three(&at(3, Seam::NONE, 1), padding(2000)),
    [JoinHistory { samples: 529 + 304 }]
  );

  // A padding past the piece before's 1152 samples is those samples; a
  // delay past the joined piece's, those, of which the 2304 samples hold
  // 623 past its 529.
  assert_eq!(
    three(&at(1, Seam::new(2000, 0), 1), None),
    [JoinTrim { samples: 1152 }, JoinHistory { samples: 527 }]
  );
  assert_eq!(
    three(&at(1, Seam::new(0, 2000), 0), None),
    [JoinTrim { samples: 623 }, JoinHistory { samples: 529 }]
  );
  // Each sample once. Of a piece of a frame before a padding of 1000, its
  // sound ends at 1833, where the samples the padding takes start: of its
  // granule and 480 past the 529, 152 are its sound. Of a cut so, 681 of
  // its 1056 are.
  let frames = [
    plain(0),
    (Some(Seam::NONE), frame(0, false)),
    (Some(Seam::new(1000, 0)), frame(0, false)),
    plain(0),
  ];
  assert_eq!(
    three(&frames, None),
    [
      JoinTrim { samples: 1000 },
      JoinHistory {
        samples: 529 + 152 + (CARRIED - 529)
      }
    ]
  );
  assert_eq!(
    three(
      &[
        (cut, frame(0, false)),
        (Some(Seam::new(1000, 0)), frame(0, false)),
        plain(0)
      ],
      None
    ),
    [
      CutHistory { samples: 681 },
      JoinTrim { samples: 1000 },
      JoinHistory {
        samples: CARRIED - 529
      }
    ]
  );
  // Of a piece of a frame of a delay of 1000, its sound starts at 2681,
  // where the samples the delay takes end: of the 529 out of the decoder
  // with the next piece's frame, from 2304, 152 are its sound.
  let frames = [
    plain(0),
    (Some(Seam::new(0, 1000)), frame(0, false)),
    (Some(Seam::NONE), frame(0, false)),
    plain(0),
  ];
  assert_eq!(
    three(&frames, None),
    [
      JoinTrim { samples: 1000 },
      JoinHistory {
        samples: 529 + 152 + (CARRIED - 529)
      }
    ]
  );
  // Of 39 joins of a padding of 100, each plays the 100 and has 429 and
  // 527 not the source's; a delay of 1152 drops all but the first's 527,
  // and a padding of 1252 all but the last's 429.
  let many = |gapless| {
    let mut frames = vec![plain(0)];
    frames.extend(vec![(Some(Seam::new(100, 0)), frame(0, false)); 39]);
    three(&frames, gapless)
  };
  assert_eq!(
    many(None),
    [
      JoinTrim { samples: 39 * 100 },
      JoinHistory {
        samples: 39 * (429 + 527)
      }
    ]
  );
  assert_eq!(
    many(Some(Gapless::new(1152, 1252).unwrap())),
    [
      JoinTrim { samples: 37 * 100 },
      JoinHistory {
        samples: 37 * (429 + 527) + 527 + 429
      }
    ]
  );

  // A statement before a frame refused, kept; of two, the last; after the
  // last frame, none.
  let layer_two = silent(header(
    Version::Mpeg1,
    Layer::II,
    8,
    0,
    false,
    ChannelMode::Stereo,
  ));
  let (mut writer, _) = Writer::open(&Options::new(Layer::III)).unwrap();
  writer.frame(&frame(0, false)).unwrap();
  writer.splice(Seam::new(7, 0));
  writer.splice(Seam::new(5, 600));
  assert!(writer.frame(&layer_two).is_err());
  writer.frame(&frame(0, false)).unwrap();
  writer.splice(Seam::new(3000, 3000));
  let finished = writer.finish();
  let taken = finished.report().uncarried();
  assert_eq!(
    taken[taken.len() - 2..],
    [JoinTrim { samples: 605 }, JoinHistory { samples: 529 - 5 }],
    "{taken:?}"
  );
  assert!(!taken[..taken.len() - 2].iter().any(|line| matches!(
    line,
    JoinTrim { .. } | JoinHistory { .. } | CutHistory { .. }
  )));

  // Layer II: the filterbank's 480, past the delay; no decoder's delay.
  let two = |seams: [Option<Seam>; 2], gapless| {
    let frame = filled(
      header(Version::Mpeg1, Layer::II, 8, 0, false, ChannelMode::Stereo),
      1,
    );
    let frames = seams.map(|seam| (seam, frame.clone()));
    lines(Layer::II, &frames, gapless)
  };
  assert_eq!(two([cut, None], None), [CutHistory { samples: 480 }]);
  assert_eq!(two([cut, None], delay(100)), [CutHistory { samples: 380 }]);
  assert_eq!(two([cut, None], delay(480)), []);
  assert_eq!(
    two([None, Some(Seam::NONE)], None),
    [JoinHistory { samples: 480 }]
  );
  assert_eq!(
    two([None, Some(Seam::new(0, 481))], None),
    [JoinTrim { samples: 481 }]
  );
  // Layer I, of frames of 384 samples, the fewest: of 29 joins of
  // neither, each piece's 384 are not the source's, and the sound the
  // most delay and padding leave, from 4095 to 11520 less 4095, holds 3330
  // of them, of the tenth joined piece's last 129 to the nineteenth's
  // first 129.
  let frame = filled(
    header(Version::Mpeg1, Layer::I, 8, 0, false, ChannelMode::Stereo),
    1,
  );
  let mut frames = vec![(None, frame.clone())];
  frames.extend(vec![(Some(Seam::NONE), frame); 29]);
  assert_eq!(
    lines(Layer::I, &frames, None),
    [JoinHistory { samples: 29 * 384 }]
  );
  assert_eq!(
    lines(Layer::I, &frames, Some(Gapless::new(4095, 4095).unwrap())),
    [JoinHistory {
      samples: 11520 - 2 * 4095
    }]
  );

  assert_eq!(
    CutHistory { samples: 1103 }.to_string(),
    "the audio before the cut: the first 1103 samples of the sound are decoded without it, and \
     are not the source's"
  );
  assert_eq!(
    JoinTrim { samples: 1000 }.to_string(),
    "the padding and delay at the joins: 1000 samples, played between the pieces' sounds"
  );
  assert_eq!(
    JoinHistory { samples: 527 }.to_string(),
    "the audio before the pieces joined on: 527 samples of the sound after the joins are \
     decoded without it, and are not the source's"
  );
}

/// **W19 — no step adds more lines than the most the report says it may,
/// and a frame other than the first may add one.** Every stream the laws
/// write is written so, each step's lines counted
/// ([`Report::most_added`](mpegoat::Report::most_added)). The stream's
/// first frame adds all six a frame may — a free format frame past 3460
/// bytes, too long for a Xing frame, whose audio starts a byte before it:
/// the Xing frame's three, free format, the bit reservoir cut and unsynced
/// — and a later layer I frame padded otherwise than the first adds
/// unsynced.
#[test]
fn w19_no_step_adds_more_lines_than_the_most() {
  let first = header(Version::Mpeg1, Layer::III, 9, 0, false, ChannelMode::Stereo);
  let mut frame = free_frame(first, 3500, false, 1);
  frame[5] |= 0x80;
  let (mut writer, _) = Writer::open(&Options::new(Layer::III)).unwrap();
  assert!(writer.report().is_empty());
  writer.frame(&frame).unwrap();
  assert_eq!(
    writer.report().uncarried(),
    [
      Uncarried::FrameCount,
      Uncarried::SeekTable,
      Uncarried::AudioChecksum,
      Uncarried::FreeFormat,
      Uncarried::ReservoirCut { bytes: 1 },
      Uncarried::Unsynced,
    ]
  );
  assert_eq!(
    writer.report().uncarried().len(),
    Report::most_added(Step::Frame)
  );

  // Layer I, free format: the second frame padded, the first not.
  let one = header(Version::Mpeg1, Layer::I, 9, 0, false, ChannelMode::Stereo);
  let (mut writer, _) = Writer::open(&Options::new(Layer::I)).unwrap();
  writer.frame(&free_frame(one, 400, false, 1)).unwrap();
  let before = writer.report().uncarried().len();
  writer.frame(&free_frame(one, 400, true, 2)).unwrap();
  let added = &writer.report().uncarried()[before..];
  assert_eq!(added, [Uncarried::Unsynced]);
  assert_eq!(
    [Step::Open, Step::Frame, Step::Finish].map(Report::most_added),
    [34, 6, 20]
  );
}

/// **W11 — an MPEG-1 layer II frame is taken in the modes the standard
/// allows its bit rate, and refused by name in the others; the lower
/// sampling frequencies' in every mode.** For each layer II header of
/// each version, bit rate, sample rate, channel mode, padding and
/// protection, a writer takes the frame or refuses it as a table written
/// out here from ISO/IEC 11172-3 2.4.2.3 says — 32, 48, 56 and 80 kbit/s
/// in one channel alone, 224, 256, 320 and 384 in two alone — naming
/// the rate and the mode, and stays as it was: as a stream's first
/// frame, and after a first of the same mode at the bit rate index 4 —
/// 64 kbit/s in MPEG-1, which every mode is allowed — as where two
/// streams are joined. Of MPEG-1's 672 headers 480 are taken and 192
/// refused, and all 672 of MPEG-2's and of 2.5's are taken, as the lower
/// sampling frequencies have one allocation table for every rate and
/// mode. Under Miri, seven headers of each version: of MPEG-1's, five
/// taken and two refused.
#[test]
fn w11_layer_two_frames_are_held_to_the_allowed_modes() {
  let allowed = |kilobits: u32, mode: ChannelMode| match kilobits {
    32 | 48 | 56 | 80 => mode == ChannelMode::Mono,
    224 | 256 | 320 | 384 => mode != ChannelMode::Mono,
    _ => true,
  };
  let modes = [
    ChannelMode::Stereo,
    ChannelMode::JointStereo,
    ChannelMode::DualChannel,
    ChannelMode::Mono,
  ];
  for version in [Version::Mpeg1, Version::Mpeg2, Version::Mpeg25] {
    let (mut taken, mut seen) = (0, 0);
    for index in 1..15 {
      for sample_rate in 0..3 {
        for mode in modes {
          for padding in [false, true] {
            for protected in [false, true] {
              seen += 1;
              // Miri takes a sample: a writer a header is slow there.
              if cfg!(miri) && seen % 89 != 0 {
                continue;
              }
              let plain = header(version, Layer::II, index, sample_rate, padding, mode);
              let bits = plain.bits() & !((protected as u32) << 16);
              let opener = header(version, Layer::II, 4, sample_rate, false, mode);
              let header = FrameHeader::from_bits(bits).unwrap();
              let kilobits = header.bit_rate().unwrap() / 1000;
              let lawful = version != Version::Mpeg1 || allowed(kilobits, mode);
              let (mut writer, _) = Writer::open(&Options::new(Layer::II)).unwrap();
              match writer.frame(&silent(header)).map(|_| ()) {
                Ok(()) => {
                  assert!(lawful, "{header:?} taken");
                  taken += 1;
                }
                Err(refusal) => {
                  assert!(!lawful, "{header:?}: {refusal}");
                  assert_eq!(
                    refusal,
                    FrameRefusal::Mode {
                      bit_rate: kilobits * 1000,
                      mode
                    }
                  );
                  assert_eq!((writer.frames(), writer.len()), (0, 0));
                }
              }
              let (mut writer, _) = Writer::open(&Options::new(Layer::II)).unwrap();
              writer.frame(&silent(opener)).unwrap();
              let len = writer.len();
              match writer.frame(&silent(header)).map(|_| ()) {
                Ok(()) => assert!(lawful, "{header:?} taken after {opener:?}"),
                Err(refusal) => {
                  assert!(!lawful, "{header:?} after {opener:?}: {refusal}");
                  assert_eq!(
                    refusal,
                    FrameRefusal::Mode {
                      bit_rate: kilobits * 1000,
                      mode
                    }
                  );
                  assert_eq!((writer.frames(), writer.len()), (1, len));
                }
              }
            }
          }
        }
      }
    }
    assert_eq!(seen, 672);
    let expected = match (cfg!(miri), version) {
      (false, Version::Mpeg1) => 480,
      (false, _) => 672,
      (true, Version::Mpeg1) => 5,
      (true, _) => 7,
    };
    assert_eq!(taken, expected);
  }
}

/// A free format frame of `unpadded` bytes, padded or not: `header`'s
/// bits with no bit rate, and filled as [`filled`] fills.
fn free_frame(header: FrameHeader, unpadded: usize, padding: bool, seed: u64) -> Vec<u8> {
  let bits = (header.bits() & !(0xF << 12) & !(1 << 9)) | ((padding as u32) << 9);
  let free = FrameHeader::from_bits(bits).unwrap();
  let slot = if free.layer() == Layer::I { 4 } else { 1 };
  let mut frame = filled(header, seed);
  frame.resize(unpadded + padding as usize * slot, 0x55);
  frame[..4].copy_from_slice(&free.to_bytes());
  frame
}

/// **W12 — a free format stream is taken whole, its frames held to the
/// first's length, and its Xing frame is the one a reader finds that
/// length by.** A stream whose first frame states no bit rate is of that
/// frame's length, but for each frame's padding slot (ISO/IEC 11172-3
/// 2.4.2.3), the first's own padded or not: a frame of another length is
/// refused, naming the length due; a frame of a stated bit rate is
/// refused as not of the stream, as is a free format frame after one of a
/// stated bit rate; and a first frame of no more bytes than its header,
/// its CRC and its side information, its padding slot aside — no byte of
/// the audio — is refused as cut short. Its Xing frame keeps the first
/// frame's channel mode, states no bit rate, is unpadded and of the
/// frames' own length — so the frames are found from it as mpg123 finds
/// them — and is signed `Info`; the report names the free format, which
/// FFmpeg and symphonia do not decode, and a stream within FFmpeg's
/// search, which FFmpeg does not open. Where no Xing frame of that length
/// holds the tag, or the frames are longer than 2880 bytes, there is
/// none, and its fields are reported. A layer I frame is of four-byte
/// slots: a first free format frame of layer I of any other length is
/// refused by name ([`FrameRefusal::Slots`]).
#[test]
fn w12_a_free_format_stream_is_taken_whole() {
  let joint = header(
    Version::Mpeg1,
    Layer::III,
    9,
    0,
    false,
    ChannelMode::JointStereo,
  );
  let frames: Vec<Vec<u8>> = (0..12)
    .map(|index| free_frame(joint, 1306, index % 3 == 1, index))
    .collect();
  // LAME pads most of its free format frames: a stream cut from one opens
  // as often as not on a padded frame, and is of the length but for it.
  let padded_first: Vec<Vec<u8>> = (0..12)
    .map(|index| free_frame(joint, 1306, index % 3 == 0, index))
    .collect();
  // No delay stated, and mpg123 drops the decoder's; FFmpeg decodes none
  // of the stream, whoever is named.
  let delayed = Uncarried::DecoderDelayTrimmed {
    reader: Reader::Mpg123,
  };
  let named = Options::new(Layer::III).with_encoder(Encoder::LAVF);
  let (_, finished) = write(&named, frames.iter().map(Vec::as_slice), |_| {});
  assert_eq!(finished.report().uncarried().last(), Some(&delayed));
  assert_eq!(finished.report().uncarried().len(), 4);
  for frames in [&frames, &padded_first] {
    let (stream, finished) = write(
      &Options::new(Layer::III),
      frames.iter().map(Vec::as_slice),
      |_| {},
    );
    assert_eq!(
      finished.report().uncarried(),
      [
        Uncarried::FreeFormat,
        Uncarried::LowProbeScore { chained: 0 },
        Uncarried::ShortStream { frames: 12 },
        delayed
      ]
    );
    let parsed = Parsed::read(&stream);
    assert_eq!(parsed.frames.len(), 13);
    let reserved = FrameHeader::parse(*parsed.frames[0].first_chunk().unwrap()).unwrap();
    assert_eq!(parsed.frames[0].len(), 1306);
    assert_eq!(reserved.bit_rate_index(), 0);
    assert_eq!(reserved.channel_mode(), ChannelMode::JointStereo);
    assert!(!reserved.has_padding() && !reserved.is_protected());
    // The mask mpg123 finds the next frame by: the sync word, the
    // version, the layer, the bit rate, the sample rate and the channel
    // mode.
    assert_eq!(
      reserved.bits() & 0xFFFE_FCC0,
      frames[0][..4]
        .iter()
        .fold(0, |bits, &byte| bits << 8 | byte as u32)
        & 0xFFFE_FCC0
    );
    check_xing(&stream, frames, Gapless::NONE).unwrap();
    assert!(stream[1306..] == frames.concat()[..]);
  }

  // The least a first frame holds: its header, its CRC and its side
  // information, and a byte past them, its padding slot aside.
  let protected = FrameHeader::from_bits(joint.bits() & !(1 << 16)).unwrap();
  for (first, least) in [(joint, 4 + 32), (protected, 4 + 2 + 32)] {
    for padding in [false, true] {
      let (mut writer, _) = Writer::open(&Options::new(Layer::III)).unwrap();
      let short = free_frame(first, least, padding, 0);
      assert_eq!(
        writer.frame(&short).map(|_| ()),
        Err(FrameRefusal::Truncated { len: short.len() }),
        "{least} {padding}"
      );
      assert_eq!(writer.len(), 0);
      let taken = free_frame(first, least + 1, padding, 0);
      writer
        .frame(&taken)
        .unwrap_or_else(|refusal| panic!("{least} {padding}: {refusal}"));
    }
  }

  // Refused, each by name, and the stream as it was.
  for first in [&frames[0], &padded_first[0]] {
    let (mut writer, _) = Writer::open(&Options::new(Layer::III)).unwrap();
    writer.frame(first).unwrap();
    let len = writer.len();
    for (offered, refusal) in [
      (
        free_frame(joint, 1305, false, 1),
        FrameRefusal::Length {
          expected: 1306,
          offered: 1305,
        },
      ),
      (
        free_frame(joint, 1305, true, 1),
        FrameRefusal::Length {
          expected: 1307,
          offered: 1306,
        },
      ),
      (silent(joint), FrameRefusal::FreeFormat),
    ] {
      assert_eq!(writer.frame(&offered).map(|_| ()), Err(refusal));
      assert_eq!(writer.len(), len);
    }
  }
  let (mut writer, _) = Writer::open(&Options::new(Layer::III)).unwrap();
  writer.frame(&silent(joint)).unwrap();
  assert_eq!(
    writer.frame(&frames[0]).map(|_| ()),
    Err(FrameRefusal::FreeFormat)
  );

  // Into a sink that cannot seek: the frames alone.
  let unseekable = Options::new(Layer::III).with_sink(Sink::Unseekable);
  let (stream, finished) = write(&unseekable, frames.iter().map(Vec::as_slice), |_| {});
  assert!(stream == frames.concat());
  let no_xing = [
    Uncarried::FrameCount,
    Uncarried::SeekTable,
    Uncarried::AudioChecksum,
    Uncarried::FreeFormat,
  ];
  let short = |frames| Uncarried::ShortStream { frames };
  let unprobed = Uncarried::LowProbeScore { chained: 0 };
  assert_eq!(
    finished.report().uncarried(),
    [&no_xing[..], &[unprobed, short(12)]].concat()
  );

  // Frames too short for the tag, and too long for the writer's Xing
  // frame: no Xing frame, and its fields reported.
  for unpadded in [191, 2881] {
    let frames: Vec<Vec<u8>> = (0..4)
      .map(|index| free_frame(joint, unpadded, index == 2, index))
      .collect();
    let (stream, finished) = write(
      &Options::new(Layer::III),
      frames.iter().map(Vec::as_slice),
      |_| {},
    );
    assert!(stream == frames.concat(), "{unpadded}");
    assert_eq!(
      finished.report().uncarried(),
      [&no_xing[..], &[unprobed, short(4)]].concat(),
      "{unpadded}"
    );
  }
  // The longest that holds one, and the shortest.
  for unpadded in [192, 2880] {
    let frames: Vec<Vec<u8>> = (0..4)
      .map(|index| free_frame(joint, unpadded, index == 2, index))
      .collect();
    let (stream, finished) = write(
      &Options::new(Layer::III),
      frames.iter().map(Vec::as_slice),
      |_| {},
    );
    assert_eq!(
      finished.report().uncarried(),
      [Uncarried::FreeFormat, unprobed, short(4), delayed]
    );
    assert_eq!(Parsed::read(&stream).frames[0].len(), unpadded);
  }

  // Layer I's slot is of four bytes.
  let layer1 = header(Version::Mpeg1, Layer::I, 9, 0, false, ChannelMode::Stereo);
  let frames: Vec<Vec<u8>> = (0..6)
    .map(|index| free_frame(layer1, 400, index % 2 == 1, index))
    .collect();
  assert_eq!(frames[1].len(), 404);
  let (stream, finished) = write(
    &Options::new(Layer::I),
    frames.iter().map(Vec::as_slice),
    |_| {},
  );
  assert!(stream == frames.concat());
  // Padded by turns, of a slot libmpg123 counts a byte (law B19).
  assert_eq!(
    finished.report().uncarried(),
    [
      Uncarried::FrameCount,
      Uncarried::FreeFormat,
      Uncarried::Unsynced,
      unprobed,
      short(6)
    ]
  );

  // And of no other length: a first frame of a part of a slot more is
  // refused by name, padded or not, and nothing is taken — the review's
  // header, `FF FF 00 C0`, at 217 bytes among them.
  let mono = header(Version::Mpeg1, Layer::I, 9, 0, false, ChannelMode::Mono);
  for padding in [false, true] {
    for residue in 0..4 {
      let frame = free_frame(mono, 216 + residue, padding, 0);
      assert_eq!(frame[..4], [0xFF, 0xFF, (padding as u8) << 1, 0xC0]);
      assert_eq!(frame.len(), 216 + 4 * padding as usize + residue);
      let (mut writer, _) = Writer::open(&Options::new(Layer::I)).unwrap();
      let taken = writer.frame(&frame).map(|_| ());
      if residue == 0 {
        taken.unwrap_or_else(|refusal| panic!("{padding}: {refusal}"));
      } else {
        assert_eq!(
          taken,
          Err(FrameRefusal::Slots { len: frame.len() }),
          "{padding} {residue}"
        );
        assert_eq!(writer.len(), 0);
        assert_eq!(writer.finish().frames(), 0);
      }
    }
  }
}

/// **W13 — an encoder's Xing, Info or VBRI frame is refused as a stream's
/// first, by name; after the first, a frame is audio whatever it holds.**
/// Where FFmpeg and mpg123 look for an encoder's frame of counts — `Xing`
/// or `Info` after a layer III frame's side information, `VBRI` 32 bytes
/// after its header — a first frame that holds the four letters is
/// refused, naming them, and opens nothing — after a frame's CRC as without one, for LAME (`-p`)
/// writes the tag, and FFmpeg's `xing_offtbl` and mpg123's `lame_offset`
/// look for it, at the side information's length from the header's end,
/// the CRC not counted. The same frame after the first is taken, as
/// readers decode it; and a layer II frame is no such frame.
#[test]
fn w13_an_encoders_xing_frame_is_refused_as_the_first() {
  for (version, mode, protected, at, signature) in [
    (Version::Mpeg1, ChannelMode::Stereo, false, 4 + 32, *b"Xing"),
    (
      Version::Mpeg1,
      ChannelMode::JointStereo,
      false,
      4 + 32,
      *b"Info",
    ),
    (Version::Mpeg1, ChannelMode::Mono, false, 4 + 17, *b"Info"),
    (Version::Mpeg1, ChannelMode::Stereo, false, 4 + 32, *b"VBRI"),
    (Version::Mpeg1, ChannelMode::Mono, false, 4 + 32, *b"VBRI"),
    // LAME's `-p`: a CRC after the header, the tag where it is without.
    (
      Version::Mpeg1,
      ChannelMode::JointStereo,
      true,
      4 + 32,
      *b"Info",
    ),
    (Version::Mpeg1, ChannelMode::Mono, true, 4 + 17, *b"Info"),
    (
      Version::Mpeg2,
      ChannelMode::JointStereo,
      true,
      4 + 17,
      *b"Info",
    ),
    (Version::Mpeg2, ChannelMode::Mono, true, 4 + 9, *b"Xing"),
    // `VBRI` 32 bytes after the header, a CRC or none.
    (Version::Mpeg1, ChannelMode::Stereo, true, 4 + 32, *b"VBRI"),
  ] {
    let unprotected = header(version, Layer::III, 9, 0, false, mode);
    let plain = FrameHeader::from_bits(unprotected.bits() & !(u32::from(protected) << 16)).unwrap();
    assert_eq!(plain.is_protected(), protected);
    let mut tagged = silent(plain);
    tagged[at..at + 4].copy_from_slice(&signature);
    let (mut writer, _) = Writer::open(&Options::new(Layer::III)).unwrap();
    assert_eq!(
      writer.frame(&tagged).map(|_| ()),
      Err(FrameRefusal::XingFrame { signature })
    );
    assert_eq!(
      (writer.frames(), writer.len(), writer.header()),
      (0, 0, None)
    );
    writer.frame(&silent(plain)).unwrap();
    writer.frame(&tagged).unwrap();
    assert_eq!(writer.frames(), 2);
  }
  // `VBRI` lies 32 bytes after the header whatever the channels; `Xing`
  // only after the side information.
  let mono = header(Version::Mpeg1, Layer::III, 9, 0, false, ChannelMode::Mono);
  let mut elsewhere = silent(mono);
  elsewhere[36..40].copy_from_slice(b"Xing");
  let (mut writer, _) = Writer::open(&Options::new(Layer::III)).unwrap();
  assert!(writer.frame(&elsewhere).is_ok());
  let layer2 = header(Version::Mpeg1, Layer::II, 9, 0, false, ChannelMode::Stereo);
  let mut frame = silent(layer2);
  frame[36..40].copy_from_slice(b"Xing");
  let (mut writer, _) = Writer::open(&Options::new(Layer::II)).unwrap();
  assert!(writer.frame(&frame).is_ok());
}

/// **W14 — where FFmpeg opens a stream is reported: the frames it skips,
/// and a stream it opens none of.** FFmpeg's demuxer opens a stream at
/// the first two consecutive frames alike in all but the CRC bit, the bit
/// rate, the padding, the private bit and the mode extension, the first
/// of them starting within 64 KiB of where the audio starts; and opens
/// none where the file ends within that search — where the stream, with
/// the ID3v1 tag after it and a free format stream's Xing frame before
/// it, is of no more than 65,538 bytes, as its last look reads four bytes
/// from the 65,536th (`mp3_read_header`, `libavformat/mp3dec.c` 414–431
/// in FFmpeg 9.0.1); the ID3v2 tag, which it reads first, it does not
/// count. A first frame unlike the rest in a bit FFmpeg compares is
/// named skipped, and in a bit it does not, nothing; two first frames
/// unlike the rest and each other, both; and of two frames, the stream is
/// named short. Frames each unlike the next are named short at 65,538
/// bytes and not at 65,539, with the ID3v1 tag and without, and with an
/// ID3v2 tag before them; a pair that starts at the 65,536th byte is
/// found, the frames before it named skipped, and one a byte later is
/// not, and nothing is named. A free format stream, of whose headers FFmpeg reads none, is
/// named short at 65,538 bytes, its Xing frame counted, and not at
/// 65,539, and no frame of it is named skipped.
#[test]
fn w14_where_ffmpeg_opens_the_stream_is_reported() {
  let plain = header(Version::Mpeg1, Layer::III, 9, 0, false, ChannelMode::Stereo);
  let flipped =
    |header: FrameHeader, bits: u32| FrameHeader::from_bits(header.bits() ^ bits).unwrap();
  let report = |options: &Options<'_>, frames: &[Vec<u8>]| {
    let (_, finished) = write(options, frames.iter().map(Vec::as_slice), |_| {});
    beside_delay(&finished)
  };
  let seekable = Options::new(Layer::III).with_bit_rate_kind(BitRateKind::Variable);

  // Bit by bit.
  for (bit, first, compared) in [
    ("channel mode", flipped(plain, 1 << 6), true),
    ("copyright", flipped(plain, 1 << 3), true),
    ("original", flipped(plain, 1 << 2), true),
    ("emphasis", flipped(plain, 1), true),
    ("CRC", flipped(plain, 1 << 16), false),
    (
      "bit rate",
      header(
        Version::Mpeg1,
        Layer::III,
        10,
        0,
        false,
        ChannelMode::Stereo,
      ),
      false,
    ),
    ("padding", flipped(plain, 1 << 9), false),
    ("private", flipped(plain, 1 << 8), false),
    ("mode extension", flipped(plain, 3 << 4), false),
  ] {
    let mut frames = vec![silent(plain); 20];
    frames[0] = silent(first);
    let skipped = [Uncarried::FramesSkipped { frames: 1 }];
    assert_eq!(
      report(&seekable, &frames),
      &skipped[..usize::from(compared)],
      "{bit}"
    );
    // Too few for FFmpeg's probe, alike or not (W15).
    let short = [
      Uncarried::LowProbeScore { chained: 3 },
      Uncarried::ShortStream { frames: 2 },
    ];
    assert_eq!(
      report(&seekable, &frames[..2]),
      &short[..1 + usize::from(compared)],
      "{bit}"
    );
  }
  let mut frames = vec![silent(plain); 20];
  frames[0] = silent(flipped(plain, 1 << 3));
  frames[1] = silent(flipped(plain, 1 << 2));
  assert_eq!(
    report(&seekable, &frames),
    [Uncarried::FramesSkipped { frames: 2 }]
  );

  // Miri takes the bits alone: a stream of 64 KiB is slow there.
  if cfg!(miri) {
    return;
  }

  // Frames each unlike the next in the copyright bit, of 128 kbit/s and
  // 160, the first `padded` of them padded.
  let frame = |index: usize, bit_rate: u32, padding: bool| {
    let header = header(
      Version::Mpeg1,
      Layer::III,
      bit_rate,
      0,
      padding,
      ChannelMode::Stereo,
    );
    silent(flipped(header, ((index % 2) as u32) << 3))
  };
  let alternating = |count: usize, faster: usize, padded: usize| -> Vec<Vec<u8>> {
    (0..count)
      .map(|index| frame(index, if index < faster { 10 } else { 9 }, index < padded))
      .collect()
  };
  let bytes = |frames: &[Vec<u8>]| frames.iter().map(Vec::len).sum::<usize>();
  let id3v1 = seekable.with_id3v1(Id3v1::new().with_title("W14"));
  // The ID3v2 tag FFmpeg reads before its search, which counts none of it.
  let title = [TextFrame::new(FrameId::TIT2, "W14")];
  let id3v2 = seekable.with_id3v2(Id3v2::new().with_text(&title));
  for (options, faster, padded, tagged) in [
    (&seekable, 0, 69, 0),
    (&seekable, 0, 70, 0),
    (&id3v1, 3, 43, 128),
    (&id3v1, 3, 44, 128),
    (&id3v2, 0, 69, 0),
    (&id3v2, 0, 70, 0),
  ] {
    let count = 157 - usize::from(tagged > 0);
    let frames = alternating(count, faster, padded);
    let searched = bytes(&frames) + tagged;
    assert!((65_538..=65_539).contains(&searched));
    let short = [Uncarried::ShortStream {
      frames: count as u64,
    }];
    assert_eq!(
      report(options, &frames),
      &short[..usize::from(searched <= 65_538)],
      "{searched}"
    );
  }

  // A pair that starts at the search's last place, and one a byte past
  // it.
  for (padded, at) in [(66, 65_535), (67, 65_536)] {
    let mut frames = alternating(157, 0, padded);
    frames.extend((0..3).map(|_| frame(157, 9, false)));
    assert_eq!(bytes(&frames[..157]), at);
    let skipped = [Uncarried::FramesSkipped { frames: 157 }];
    assert_eq!(
      report(&seekable, &frames),
      &skipped[..usize::from(at < 65_536)],
      "{at}"
    );
  }

  // Free format: frames of 1024 bytes, the first unlike the rest, behind
  // a Xing frame of 1024, and without one.
  let unseekable = Options::new(Layer::III).with_sink(Sink::Unseekable);
  for (options, count, lines) in [
    (&seekable, 63, &[Uncarried::FreeFormat][..]),
    (
      &unseekable,
      64,
      &[
        Uncarried::FrameCount,
        Uncarried::SeekTable,
        Uncarried::AudioChecksum,
        Uncarried::FreeFormat,
      ][..],
    ),
  ] {
    for padded in [2, 3] {
      let frames: Vec<Vec<u8>> = (0..count)
        .map(|index| {
          let header = if index == 0 {
            flipped(plain, 1 << 3)
          } else {
            plain
          };
          free_frame(header, 1024, index < padded, index as u64)
        })
        .collect();
      let short = [Uncarried::ShortStream {
        frames: count as u64,
      }];
      let mut expected = lines.to_vec();
      expected.push(Uncarried::LowProbeScore { chained: 0 });
      expected.extend_from_slice(&short[..usize::from(padded == 2)]);
      assert_eq!(report(options, &frames), expected, "{count} {padded}");
    }
  }
}

/// **W15 — a file FFmpeg's probe is not sure of is reported, by the
/// frames it chains.** FFmpeg is sure of a file as MPEG audio only
/// where its probe chains seven frames from where the audio starts, the
/// Xing frame among them: each at the last's length on, the seventh's
/// header within the 1 MiB the probe reads (`mp3_read_probe`, B22 holds
/// FFmpeg to it). Of every version and layer, one to ten frames, into a
/// sink that seeks and one that does not, with and without either tag, the
/// report names the frames chained where they are fewer than seven, and
/// nothing of seven or more — as a model written out here of the file's
/// bytes, by FFmpeg's own frame lengths, says ([`probe_report`]). A tag
/// that puts the seventh frame's header past the probe's 1 MiB is
/// reported, a byte shorter not — of frames of the Xing frame's length, and
/// of shorter ones, which it is longer than; a tag within 16 bytes of
/// 1 MiB, which the probe does not skip, chains none; a tag of 1 MiB, which
/// it scores 48 by, is not.
#[test]
fn w15_a_file_ffmpegs_probe_is_unsure_of_is_reported() {
  let unsure = |finished: &mpegoat::Finished| {
    finished
      .report()
      .uncarried()
      .iter()
      .find_map(|line| match line {
        Uncarried::LowProbeScore { chained } => Some(*chained),
        _ => None,
      })
  };
  let check = |options: &Options<'_>, frames: &[Vec<u8>], chained: Option<u64>, what: &str| {
    let (stream, finished) = write(options, frames.iter().map(Vec::as_slice), |_| {});
    assert_eq!(unsure(&finished), chained, "{what}");
    let modelled = chained.map(|chained| Uncarried::LowProbeScore { chained });
    assert_eq!(probe_report(&stream), modelled, "{what}: the model");
  };

  // Every version and layer.
  let text = [TextFrame::new(FrameId::TIT2, "W15")];
  // Miri takes the shortest frames, about the seventh, with both tags or
  // neither.
  let (counts, rates, tags): (&[u64], &[_], &[_]) = if cfg!(miri) {
    (
      &[6, 7],
      &[(1, 2, ChannelMode::Mono)],
      &[(false, false), (true, true)],
    )
  } else {
    (
      &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
      &[
        (1, 0, ChannelMode::Mono),
        (1, 2, ChannelMode::Mono),
        (14, 0, ChannelMode::Stereo),
      ],
      &[(false, false), (true, false), (false, true), (true, true)],
    )
  };
  for version in [Version::Mpeg1, Version::Mpeg2, Version::Mpeg25] {
    for layer in [Layer::I, Layer::II, Layer::III] {
      for &(bit_rate, sample_rate, mode) in rates {
        let frame = silent(header(version, layer, bit_rate, sample_rate, false, mode));
        for &count in counts {
          let frames = vec![frame.clone(); count as usize];
          for sink in [Sink::Seekable, Sink::Unseekable] {
            for &(id3v2, id3v1) in tags {
              let mut options = Options::new(layer).with_sink(sink);
              if id3v2 {
                options = options.with_id3v2(Id3v2::new().with_text(&text));
              }
              if id3v1 {
                options = options.with_id3v1(Id3v1::new().with_title("W15"));
              }
              let xing = u64::from(layer == Layer::III && sink == Sink::Seekable);
              let chained = count + xing;
              let what = format!(
                "{version:?} {layer:?} {bit_rate} {sample_rate}: {count}, {sink:?}, {id3v2} {id3v1}"
              );
              check(&options, &frames, (chained < 7).then_some(chained), &what);
            }
          }
        }
      }
    }
  }

  // The 1 MiB the probe reads, of ten frames: the seventh's header is read
  // where its four bytes end within the 1 MiB. It starts six frames after
  // the tag, the Xing frame among them: of 417 bytes each, and of 104
  // behind a Xing frame of more.
  if cfg!(miri) {
    return;
  }
  const MIB: u64 = 1 << 20;
  for (bit_rate, mode, long) in [
    (9, ChannelMode::Stereo, false),
    (1, ChannelMode::Mono, true),
  ] {
    let frame = silent(header(Version::Mpeg1, Layer::III, bit_rate, 0, false, mode));
    let frames = vec![frame; 10];
    for sink in [Sink::Seekable, Sink::Unseekable] {
      let options = Options::new(Layer::III).with_sink(sink);
      let sized = |len: u64| {
        let base = Writer::open(&options.with_id3v2(Id3v2::new().with_text(&text).with_padding(0)))
          .unwrap()
          .1
          .len();
        let padding = u32::try_from(len - base).unwrap();
        let tag = Id3v2::new().with_text(&text).with_padding(padding);
        let (_, head) = Writer::open(&options.with_id3v2(tag)).unwrap();
        assert_eq!(head.len(), len);
        options.with_id3v2(tag)
      };
      let (_, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
      let first = finished
        .patch()
        .map_or(frames[0].len(), |patch| patch.bytes().len());
      assert_eq!(
        first > frames[0].len(),
        long && sink == Sink::Seekable,
        "{first}"
      );
      let seventh = (first + 5 * frames[0].len()) as u64;
      for (len, chained) in [
        (MIB - 4 - seventh - 1, None),
        (MIB - 4 - seventh, Some(6)),
        (MIB - 17, Some(1)),
        (MIB - 16, Some(0)),
        (MIB - 1, Some(0)),
        (MIB, None),
      ] {
        check(
          &sized(len),
          &frames,
          chained,
          &format!("a tag of {len} bytes, {bit_rate}, {sink:?}"),
        );
      }
    }
  }
}

/// **W16 — a stream of no ID3v1 tag whose last 128 bytes read as one is
/// reported, and no other is.** Where they open with `TAG` — in the last
/// frame, in a small frame before it, in the Xing frame before three
/// small ones, its encoder string — of every layer, beside an ID3v2 tag
/// and into a sink that cannot seek; not a byte off, nor a letter, not in
/// an earlier frame, and not before a tag the options state. Held against
/// the stream's own bytes, of streams of one to twelve small frames, `TAG`
/// at each place of the last 200 bytes a frame holds it; and of one to
/// five of 24 bytes after an ID3v2 tag, with no Xing frame, where the 128
/// open in the tag or the stream has fewer, which is not named.
///
/// Under Miri, of one frame and five, `TAG` only where the 128 open — of
/// the one, where its header ends — and a byte to either side.
#[test]
fn w16_an_end_read_as_an_id3v1_tag_is_reported() {
  let named = |finished: &mpegoat::Finished| {
    finished
      .report()
      .uncarried()
      .contains(&Uncarried::AudioReadAsId3v1)
  };
  let read = |stream: &[u8]| stream.len() > 128 && stream[stream.len() - 128..].starts_with(b"TAG");
  let mut found = Vec::new();
  for case in TaggedEnd::all() {
    case.with(|stream, finished| {
      let read = read(stream) && !case.id3v1;
      assert_eq!(named(finished), read, "{}", case.name);
      if read {
        found.push(case.name);
      }
    });
  }
  assert_eq!(
    found,
    [
      "TAG in the last frame",
      "TAG in a frame of five before the last",
      "TAG beside an ID3v2 tag",
      "TAG and no Xing frame",
      "TAG in a layer II frame",
      "TAG in a layer I frame",
      "TAG in the Xing frame",
    ]
  );

  // Frames of 26 bytes and, the last four, of 27: the 128th byte from the
  // end is then one of a frame's own, past its header.
  let small = |padding| {
    silent(header(
      Version::Mpeg2,
      Layer::III,
      1,
      0,
      padding,
      ChannelMode::Mono,
    ))
  };
  assert_eq!((small(false).len(), small(true).len()), (26, 27));
  let text = [TextFrame::new(FrameId::TALB, "album")];
  let tagged = Id3v2::new().with_text(&text).with_padding(0);
  let counts: &[usize] = if cfg!(miri) { &[1, 5] } else { &[1, 4, 5, 12] };
  let mut ends = 0;
  for &count in counts {
    let frames: Vec<Vec<u8>> = (0..count).map(|index| small(index + 4 >= count)).collect();
    let total: usize = frames.iter().map(Vec::len).sum();
    for options in [
      Options::new(Layer::III),
      Options::new(Layer::III).with_sink(Sink::Unseekable),
      Options::new(Layer::III).with_id3v2(tagged),
      Options::new(Layer::III)
        .with_sink(Sink::Unseekable)
        .with_id3v2(tagged),
    ] {
      let mut start = 0;
      for (index, frame) in frames.iter().enumerate() {
        for at in 4..frame.len() - 2 {
          let to_end = total - (start + at);
          if to_end > 200 || cfg!(miri) && to_end.abs_diff(128.min(total - 4)) > 1 {
            continue;
          }
          let mut frames = frames.clone();
          frames[index][at..at + 3].copy_from_slice(b"TAG");
          let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
          let what = format!("{count} frames, TAG {to_end} bytes to the end, {options:?}");
          assert_eq!(read(&stream), to_end == 128, "{what}");
          assert_eq!(named(&finished), to_end == 128, "{what}");
          if to_end != 128 {
            continue;
          }
          ends += 1;
          // A letter off is no tag.
          for near in [b"tAG", b"TaG", b"TAg"] {
            frames[index][at..at + 3].copy_from_slice(near);
            let (_, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
            assert!(!named(&finished), "{near:?} for {what}");
          }
        }
        start += frame.len();
      }
    }
  }
  let long = counts.iter().filter(|&&count| count > 4).count();
  assert_eq!(ends, 4 * long, "past 128 bytes, once of each option");
  // The review's: a title, and frames of 24 bytes into a sink that cannot
  // seek. Of fewer than 128 bytes, and of 152, the last 128 from the tag.
  let mut short = vec![0u8; 24];
  short[..4].copy_from_slice(&[0xFF, 0xF3, 0x14, 0xC0]);
  let title = [TextFrame::new(FrameId::TIT2, "x")];
  let options = Options::new(Layer::III)
    .with_sink(Sink::Unseekable)
    .with_id3v2(Id3v2::new().with_text(&title));
  for count in 1..=5 {
    let frames = vec![short.clone(); count];
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    assert_eq!(stream.len(), 32 + 24 * count);
    assert!(!read(&stream) && !named(&finished), "{count} short frames");
  }
  // Of an ID3v2 tag and no frame, nothing.
  let (_, finished) = write(&Options::new(Layer::III).with_id3v2(tagged), [], |_| {});
  assert!(!named(&finished));
}
