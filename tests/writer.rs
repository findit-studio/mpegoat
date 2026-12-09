//! The laws of the writer itself: what a stream's bytes are, what a
//! refusal leaves behind, and what the Xing frame states — held against
//! models written out here, with no reader and no CLI.

mod support;

use mpegoat::{
  ChannelMode, Encoder, FrameHeader, FrameId, FrameRefusal, Gain, Gapless, Head, HeaderRefusal,
  Id3v1, Id3v2, Layer, Options, Picture, ReplayGain, Sink, TextFrame, Uncarried, Version, Writer,
};
use proptest::prelude::*;
use support::{Parsed, crc16, filled, header, silent, write};

/// **W1 — a stream is the head, the reserved frame, the frames and the
/// tail, in that order; and the patch is the reserved frame's bytes, at
/// its place.** With both tags: the head's runs are the ID3v2 tag; the
/// first frame's turn yields the reserved frame — a frame of silence, of
/// the stream — and then the frame, every other turn the frame alone;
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
      // sample rate, stereo, and zeros.
      assert_eq!(reserved.len(), 417);
      assert_eq!(reserved[..4], [0xFF, 0xFB, 0x90, 0x00]);
      assert!(reserved[4..].iter().all(|&byte| byte == 0));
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
  assert!(finished.report().is_empty());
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
  assert_eq!(patch.bytes()[..4], reserved[..4]);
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
  /// A free format frame.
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
        (bits.to_be_bytes().to_vec(), Some(FrameRefusal::FreeFormat))
      }
      Self::OtherLength(seed, long) => {
        let mut frame = kind.frame(seed);
        let expected = frame.len() as u32;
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

/// Holds a stream's Xing frame to the frames it was written from.
fn check_xing(stream: &[u8], frames: &[Vec<u8>], gapless: Gapless) -> Result<(), TestCaseError> {
  let parsed = Parsed::read(stream);
  let xing = parsed.xing().expect("a Xing frame");
  let reserved = parsed.frames[0];
  prop_assert_eq!(parsed.audio().len(), frames.len());
  let rates: std::collections::BTreeSet<u8> = frames.iter().map(|frame| frame[2] >> 4).collect();
  prop_assert_eq!(&xing.id, if rates.len() > 1 { b"Xing" } else { b"Info" });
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
    match finished.patch() {
      Some(patch) => {
        prop_assert!(!taken.is_empty());
        prop_assert_eq!(patch.offset(), 0);
        stream[..patch.bytes().len()].copy_from_slice(patch.bytes());
        prop_assert!(finished.report().is_empty());
      }
      // A stream of no frame: nothing reserved, so nothing to patch.
      None => prop_assert!(taken.is_empty() && stream.is_empty()),
    }
    prop_assert_eq!(finished.len(), stream.len() as u64);

    // The same stream as the taken frames alone make.
    let (alone, _) = write(&options, taken.iter().map(Vec::as_slice), |writer| {
      writer.set_gapless(gapless)
    });
    prop_assert!(stream == alone, "the refusals left a mark");
    if !taken.is_empty() {
      check_xing(&stream, &taken, gapless)?;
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
    prop_assert!(finished.report().is_empty());
    check_xing(&stream, &frames, gapless)?;
    let spf = if kind.version == Version::Mpeg1 { 1152 } else { 576 };
    prop_assert_eq!(finished.samples(), frames.len() as u64 * spf);
  }
}

/// **W4 — a stream of a hundred thousand frames is written in the memory
/// of one.** The writer and the head are of a fixed size, under 8 KiB
/// together, whatever the stream's length; and a long stream's table of
/// contents is still FFmpeg's, the bag halved eight times over.
#[test]
fn w4_a_long_stream_is_written_in_constant_memory() {
  assert!(size_of::<Writer>() <= 6 * 1024, "{}", size_of::<Writer>());
  assert!(size_of::<Head<'_>>() <= 1024, "{}", size_of::<Head<'_>>());
  assert!(
    size_of::<mpegoat::Finished>() <= 2 * 1024,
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
/// where the stream does.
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
  let options = Options::new(Layer::III).with_encoder(lame).with_id3v2(tag);
  let (writer, _) = Writer::open(&options).unwrap();
  assert!(writer.report().is_empty());
  let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), settle);
  assert!(finished.report().is_empty());
  let xing = Parsed::read(&stream).xing().unwrap();
  assert_eq!(&xing.encoder, b"LAME3.100");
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
  ];
  assert_eq!(writer.report().uncarried(), at_open);
  let (stream, finished) = write(&unseekable, frames.iter().map(Vec::as_slice), settle);
  assert_eq!(finished.report().uncarried()[..4], at_open);
  assert_eq!(
    finished.report().uncarried()[4..],
    [lost, Uncarried::ReplayGain]
  );
  assert!(finished.patch().is_none());
  let parsed = Parsed::read(&stream);
  assert!(parsed.xing().is_none());
  assert_eq!(parsed.frames.len(), 10);
  assert_eq!(finished.len(), (parsed.id3v2.len() + 10 * 417) as u64);

  // A stream of no frame: the tags, and no Xing frame to hold the rest.
  let with_tail = options.with_id3v1(Id3v1::new().with_title("W5"));
  let (stream, finished) = write(&with_tail, [], settle);
  assert_eq!(
    finished.report().uncarried(),
    [Uncarried::Encoder, lost, Uncarried::ReplayGain]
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
      .with_id3v2(tag)
      .with_id3v1(Id3v1::new().with_title("W5"));
    let (writer, mut head) = Writer::open(&options).unwrap();
    assert!(head.is_empty() && head.next().is_none());
    let at_open = [Uncarried::Id3v2, Uncarried::Id3v1, Uncarried::Encoder];
    assert_eq!(writer.report().uncarried(), at_open);
    let first = header(Version::Mpeg1, layer, 9, 0, false, ChannelMode::Stereo);
    let frames: Vec<Vec<u8>> = (0..10).map(|index| filled(first, index)).collect();
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), settle);
    assert!(stream == frames.concat(), "{layer:?}: frames alone");
    assert_eq!(
      finished.report().uncarried()[3..],
      [lost, Uncarried::ReplayGain]
    );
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
  // whose frame — 182 bytes — holds the 169 the tag ends at.
  assert_eq!(reserved[..4], [0xFF, 0xF3, 0x70, 0xC0]);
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
/// three, or not stated, there is nothing to say.
///
/// Whatever is stated is reported as stated: a padding with no delay,
/// as `from_skip_samples` makes of a first packet that skips no more
/// than the decoder's own delay; and a delay and padding of zero, which
/// the tag cannot tell from none stated, but the writer can.
#[test]
fn w7_a_delay_readers_will_not_heed_is_reported() {
  let first = header(Version::Mpeg1, Layer::III, 9, 0, false, ChannelMode::Stereo);
  let frames: Vec<Vec<u8>> = (0..10).map(|index| filled(first, index)).collect();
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
    *finished.report()
  };

  // The default: no encoder named.
  let report = finish(&Options::new(Layer::III), Some(gapless));
  assert_eq!(report.uncarried(), [unheeded]);
  assert_eq!(
    unheeded.to_string(),
    "the encoder delay of 576 samples and padding of 1000, to FFmpeg and symphonia: written, \
     and taken only beside an encoder string that opens with LAME, Lavf or Lavc"
  );

  for (name, heeded) in [
    (&b"LAME3.100"[..], true),
    (b"LAME", true),
    (b"Lavf", true),
    (b"Lavf lame", true),
    (b"Lavc62.11", true),
    (b"", false),
    (b"lame3.100", false),
    (b"LAM", false),
    (b"Lav", false),
    (b"mpegoat", false),
    (b"XLAME", false),
  ] {
    let encoder = Encoder::new(name).unwrap();
    assert_eq!(encoder.is_heeded(), heeded, "{name:?}");
    let options = Options::new(Layer::III).with_encoder(encoder);
    for gapless in stated {
      let what = format!("{name:?}, {gapless:?}");
      let report = finish(&options, Some(gapless));
      if heeded {
        assert!(report.is_empty(), "{what}: {report:?}");
      } else {
        assert_eq!(
          report.uncarried(),
          [Uncarried::GaplessUnheeded {
            delay: gapless.delay(),
            padding: gapless.padding()
          }],
          "{what}"
        );
      }
    }
    // Nothing stated: nothing a reader could fail to heed.
    assert!(finish(&options, None).is_empty(), "{name:?}");
  }
  assert!(Encoder::LAVF.is_heeded() && Encoder::LAVF_LAME.is_heeded());
  assert!(!Encoder::NONE.is_heeded());

  // No Xing frame at all: not carried, which is the other name, and not
  // both — zeros stated too; and nothing where nothing was stated.
  let unseekable = Options::new(Layer::III).with_sink(Sink::Unseekable);
  for gapless in stated {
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
/// frame of is reported at open, for FFmpeg misreads it.** The scheme
/// puts a zero after a `0xFF` that would read as a sync word, and version
/// 2.3 counts a frame's size before the zeros went in — which FFmpeg's
/// reader does not (F4 holds FFmpeg to that). So a version 2.3 tag the
/// scheme put a zero into a frame of is written as the format has it,
/// and named in the report before a byte of it is yielded. A zero after
/// the last frame's last byte, where that is `0xFF` — before the padding,
/// or at the tag's end — FFmpeg reads as padding (F4 again): written, and
/// not named. A tag the scheme left as it was — no two of its bytes read
/// as a sync word — is written without it, the same bytes as a tag that
/// never asked for it, its flag unset; nor is it named. Nor is a version
/// 2.4 tag, whose unsynchronisation FFmpeg reads right, nor a layer that
/// carries no tag at all, which has its own name.
#[test]
fn w8_a_tag_ffmpeg_misreads_is_reported_at_open() {
  use mpegoat::Id3v2Version::{V3, V4};

  let bytes = |options: &Options<'_>| write(options, [], |_| {}).0;
  // UTF-16 with its byte order mark, `FF FE`: a zero goes in.
  let marked = [TextFrame::new(FrameId::TIT2, "Zwischenspiel — entr’acte")];
  // ISO-8859-1, and no `0xFF` in the tag: none does.
  let plain = [TextFrame::new(FrameId::TIT2, "W8")];
  // And a last frame that ends on `0xFF`: a zero goes in after it.
  let data = [0x89, b'P', b'N', b'G', 0xFF];
  let ending = [Picture::new("image/png", &data)];
  for (text, pictures, version, on, padding, named, changed) in [
    (&marked, &[][..], V3, true, 0, true, true),
    (&marked, &[], V3, false, 0, false, false),
    (&plain, &[], V3, true, 0, false, false),
    (&plain, &ending, V3, true, 0, false, true),
    (&plain, &ending, V3, true, 10, false, true),
    (&marked, &[], V4, true, 0, false, true),
    // Version 2.4 marks every frame, a zero in it or none.
    (&plain, &[], V4, true, 0, false, true),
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
    if named {
      assert_eq!(
        writer.report().uncarried(),
        [Uncarried::Id3v2Unsynchronised],
        "{what}"
      );
    } else {
      assert!(writer.report().is_empty(), "{what}");
    }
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
    }
  }
  assert_eq!(
    Uncarried::Id3v2Unsynchronised.to_string(),
    "the ID3v2 tag, to FFmpeg: written as version 2.3 has it, with the zeros of \
     unsynchronisation in it, which FFmpeg's reader misreads"
  );

  // A layer that carries no tag: not carried, and nothing to misread.
  let tag = Id3v2::new()
    .with_version(V3)
    .with_unsynchronisation(true)
    .with_text(&marked);
  let (writer, _) = Writer::open(&Options::new(Layer::II).with_id3v2(tag)).unwrap();
  assert_eq!(writer.report().uncarried(), [Uncarried::Id3v2]);
}

/// **W9 — a stream so short that FFmpeg takes the ID3v1 tag after it for
/// more stream is reported at `finish`.** FFmpeg measures the file from
/// after the Xing frame's header, and where that is more than the frame
/// counts by over a sixteenth of the count, it drops the count of frames
/// as a concatenated file's (F10 holds FFmpeg to that). Before an ID3v1
/// tag, the measure is the count and 124 bytes more: a count of 1983
/// bytes is named, and one of 1984 is not; nor is either without the
/// tag, nor a stream of no Xing frame, which has no count to drop.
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
  let options = Options::new(Layer::III).with_encoder(lame);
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
      if named && tag {
        assert_eq!(
          finished.report().uncarried(),
          [Uncarried::FrameCountUnheeded { bytes }],
          "{bytes} bytes"
        );
      } else {
        assert!(finished.report().is_empty(), "{bytes} bytes, tag: {tag}");
      }
    }
  }
  assert_eq!(
    Uncarried::FrameCountUnheeded { bytes: 1983 }.to_string(),
    "the count of frames, and the padding with it, to FFmpeg: written, and dropped, as the \
     ID3v1 tag after a stream of 1983 bytes makes the file a concatenated one to FFmpeg"
  );

  // No Xing frame: no count to drop, but what a sink that cannot seek
  // leaves out.
  let unseekable = tagged.with_sink(Sink::Unseekable);
  let (_, finished) = write(&unseekable, short.iter().map(Vec::as_slice), |_| {});
  assert_eq!(
    finished.report().uncarried(),
    [
      Uncarried::FrameCount,
      Uncarried::SeekTable,
      Uncarried::AudioChecksum,
      Uncarried::Encoder,
    ]
  );
}

/// **W10 — the fullest report a stream can have holds every line of it.**
/// No stream has all the report's lines: a Xing frame's absence, which
/// leaves out five things, is what the two lines of what a Xing frame
/// holds and readers drop cannot be beside; and a layer I or II stream,
/// which leaves out both tags, judges neither. The most is 17 — a sink
/// that cannot seek under a named encoder, a delay and a replay gain, an
/// unsynchronised version 2.3 tag, and every ID3v1 field both cut and
/// respelled — and the report holds every one of them, in the order they
/// were found, none dropped.
#[test]
fn w10_the_fullest_report_holds_every_line() {
  use mpegoat::{Id3v1Field, Id3v2Version};

  let first = header(Version::Mpeg1, Layer::III, 9, 0, false, ChannelMode::Stereo);
  let frames: Vec<Vec<u8>> = (0..3).map(|index| filled(first, index)).collect();
  // UTF-16 with its byte order mark, `FF FE`: unsynchronisation puts a
  // zero in.
  let text = [TextFrame::new(FrameId::TIT2, "Zwischenspiel — entr’acte")];
  // 31 characters, none of them ISO-8859-1's; and five for the year.
  let long = "—".repeat(31);
  let options = Options::new(Layer::III)
    .with_sink(Sink::Unseekable)
    .with_encoder(Encoder::new(b"LAME3.100").unwrap())
    .with_id3v2(
      Id3v2::new()
        .with_version(Id3v2Version::V3)
        .with_unsynchronisation(true)
        .with_text(&text),
    )
    .with_id3v1(
      Id3v1::new()
        .with_title(&long)
        .with_artist(&long)
        .with_album(&long)
        .with_year("二〇二六年")
        .with_comment(&long),
    );
  let (_, finished) = write(&options, frames.iter().map(Vec::as_slice), |writer| {
    writer.set_gapless(Gapless::new(576, 1000).unwrap());
    writer.set_replay_gain(ReplayGain::new().with_track(Gain::from_tenths(-65).unwrap()));
  });
  let mut every = vec![Uncarried::Id3v2Unsynchronised];
  for field in [
    Id3v1Field::Title,
    Id3v1Field::Artist,
    Id3v1Field::Album,
    Id3v1Field::Year,
    Id3v1Field::Comment,
  ] {
    every.push(Uncarried::Id3v1Cut { field });
    every.push(Uncarried::Id3v1Respelled { field });
  }
  every.extend([
    Uncarried::FrameCount,
    Uncarried::SeekTable,
    Uncarried::AudioChecksum,
    Uncarried::Encoder,
    Uncarried::Gapless {
      delay: 576,
      padding: 1000,
    },
    Uncarried::ReplayGain,
  ]);
  assert_eq!(every.len(), 17);
  assert_eq!(finished.report().uncarried(), every);
}
