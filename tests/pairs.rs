//! Every public option beside every other, two at a time.
//!
//! Each option a caller states is a value of the file's own bytes, and no
//! option stated beside it takes it away. A law of one option at a time
//! does not say so: a builder that cleared another's value would pass it.

// Some seven hundred streams, which Miri is too slow for: the writer it
// runs is the other laws'.
#![cfg(not(miri))]

mod support;

use std::collections::{BTreeMap, BTreeSet};

use mpegoat::{
  BitRateKind, ChannelMode, Chapter, Encoder, FrameId, Gain, Gapless, Id3v1, Id3v2, Id3v2Version,
  Layer, Options, Originator, Picture, PictureType, ReplayGain, Sink, TextFrame, Version,
};
use support::{Parsed, Xing, crc16, filled, header, unsafe_size, write};

/// What a file holds, field by field: each by its name, and its bytes.
type Fields = BTreeMap<String, Vec<u8>>;

/// A field and its bytes, written by hand; `None` where the file has no
/// such field.
type Held = (&'static str, Option<&'static [u8]>);

/// Everything a caller can state, as its builders hold it.
struct Stated {
  options: Options<'static>,
  id3v2: Id3v2<'static>,
  id3v1: Id3v1<'static>,
  picture: Picture<'static>,
  gain: Gain,
  replay_gain: ReplayGain,
  gapless: Option<Gapless>,
}

/// The text the tag starts with, and the text and the chapter stated.
static BASE: [TextFrame<'_>; 1] = [TextFrame::new(FrameId::TIT2, "Base")];
static TEXT: [TextFrame<'_>; 2] = [
  TextFrame::new(FrameId::TIT2, "Title"),
  TextFrame::new(FrameId::TPE1, "Artist"),
];
static NAME: [TextFrame<'_>; 1] = [TextFrame::new(FrameId::TIT2, "One")];
static CHAPTERS: [Chapter<'_>; 1] = [Chapter::new(1, 1000, &NAME)];

/// A JPEG's signature, with one byte pair unsynchronisation parts.
const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0picture";

/// Every picture the settings come to, each a tag's one.
static PICTURES: [[Picture<'_>; 1]; 4] = [
  [Picture::new(JPEG)],
  [Picture::new(JPEG).with_kind(PictureType::FrontCover)],
  [Picture::new(JPEG).with_description("front")],
  [Picture::new(JPEG)
    .with_kind(PictureType::FrontCover)
    .with_description("front")],
];

impl Stated {
  fn new() -> Self {
    Self {
      options: Options::new(Layer::III),
      id3v2: Id3v2::new().with_text(&BASE),
      id3v1: Id3v1::new(),
      picture: Picture::new(JPEG),
      gain: Gain::from_tenths(-65).expect("in range"),
      replay_gain: ReplayGain::new(),
      gapless: None,
    }
  }

  /// Hands the ID3v2 tag on, as `build` makes it.
  fn id3v2(&mut self, build: impl FnOnce(Id3v2<'static>) -> Id3v2<'static>) {
    self.id3v2 = build(self.id3v2);
    self.options = self.options.with_id3v2(self.id3v2);
  }

  /// Hands the ID3v1 tag on, as `build` makes it.
  fn id3v1(&mut self, build: impl FnOnce(Id3v1<'static>) -> Id3v1<'static>) {
    self.id3v1 = build(self.id3v1);
    self.options = self.options.with_id3v1(self.id3v1);
  }

  /// Hands the picture on, as `build` makes it.
  fn picture(&mut self, build: impl FnOnce(Picture<'static>) -> Picture<'static>) {
    self.picture = build(self.picture);
    let made = |pictures: &&[Picture<'_>; 1]| pictures[0] == self.picture;
    let pictures = PICTURES.iter().find(made).expect("one of the four");
    self.id3v2(|tag| tag.with_pictures(pictures));
  }

  /// Hands the track's gain on, as `build` makes it.
  fn track(&mut self, build: impl FnOnce(Gain) -> Gain) {
    self.gain = build(self.gain);
    self.replay_gain = self.replay_gain.with_track(self.gain);
  }
}

/// One option, as a caller states it, and what the file then holds.
struct Setting {
  /// The builder, behind its type's name; and the value stated.
  name: (&'static str, &'static str),
  apply: fn(&mut Stated),
  /// What the file holds that it did not, or otherwise.
  held: &'static [Held],
  /// What the value is a part of: the fields of what the builders beside
  /// it start from.
  part: &'static [&'static [Held]],
}

/// The ID3v2 tag the settings start from: version 2.4, ten bytes of
/// padding, and a title of `Base`.
const ID3V2: &[Held] = &[
  ("ID3v2 version", Some(&[4])),
  ("ID3v2 flags", Some(&[0])),
  ("ID3v2 padding", Some(&[0, 0, 0, 10])),
  ("TIT2", Some(b"\x03Base")),
];

/// The picture they start from: of no description and the type 0.
const APIC: &[Held] = &[
  ("APIC encoding", Some(&[3])),
  ("APIC MIME type", Some(b"image/jpeg")),
  ("APIC type", Some(&[0])),
  ("APIC description", Some(b"")),
  ("APIC data", Some(JPEG)),
];

/// The ID3v1 tag they start from: no field, and the genre of none.
const ID3V1: &[Held] = &[
  ("ID3v1 title", Some(&[0; 30])),
  ("ID3v1 artist", Some(&[0; 30])),
  ("ID3v1 album", Some(&[0; 30])),
  ("ID3v1 year", Some(&[0; 4])),
  ("ID3v1 comment", Some(&[0; 28])),
  ("ID3v1 track", Some(&[0, 0])),
  ("ID3v1 genre", Some(&[255])),
];

/// The track's gain they start from: 6.5 dB down, determined
/// automatically. The radio gain's name 001, the originator 011, the sign
/// 1, and 65.
const TRACK: &[Held] = &[("track gain", Some(&[0b0010_1110, 65]))];

/// The stream of nothing stated: three frames of 128 kbit/s and 417 bytes
/// behind a Xing frame of the same.
const PLAIN: &[Held] = &[
  ("Xing header", Some(&[0xFF, 0xFB, 0x90, 0x00])),
  ("Xing length", Some(&[0x01, 0xA1])),
  ("Xing letters", Some(b"Info")),
  ("Xing fields", Some(&[0, 0, 0, 0x0F])),
  ("Xing frames", Some(&[0, 0, 0, 3])),
  // 4 × 417.
  ("Xing bytes", Some(&[0, 0, 0x06, 0x84])),
  ("encoder", Some(&[0; 9])),
  ("method", Some(&[1])),
  ("lowpass", Some(&[0])),
  ("peak", Some(&[0; 4])),
  ("track gain", Some(&[0, 0])),
  ("album gain", Some(&[0, 0])),
  ("encoding flags", Some(&[0])),
  ("bit rate", Some(&[0])),
  ("delay and padding", Some(&[0; 3])),
  ("after them", Some(&[0; 4])),
  // The Xing frame's bytes among them, as LAME counts them.
  ("music length", Some(&[0, 0, 0x06, 0x84])),
];

/// Every option, and the bytes it is.
const SETTINGS: &[Setting] = &[
  Setting {
    name: ("Options::with_sink", "one that cannot seek"),
    apply: |stated| stated.options = stated.options.with_sink(Sink::Unseekable),
    held: NO_XING,
    part: &[],
  },
  Setting {
    name: ("Options::with_id3v2", "a title"),
    apply: |stated| stated.id3v2(|tag| tag),
    held: &[],
    part: &[ID3V2],
  },
  Setting {
    name: ("Options::with_id3v1", "a tag of no field"),
    apply: |stated| stated.id3v1(|tag| tag),
    held: &[],
    part: &[ID3V1],
  },
  Setting {
    name: ("Options::with_encoder", "LAME3.100"),
    apply: |stated| {
      let encoder = Encoder::new(b"LAME3.100").expect("nine bytes");
      stated.options = stated.options.with_encoder(encoder);
    },
    held: &[("encoder", Some(b"LAME3.100"))],
    part: &[],
  },
  Setting {
    name: ("Options::with_bit_rate", "320 kbit/s"),
    apply: |stated| stated.options = stated.options.with_bit_rate(320_000),
    held: &[
      ("Xing header", Some(&[0xFF, 0xFB, 0xE0, 0x00])),
      // 1044, and not the frames' rate.
      ("Xing length", Some(&[0x04, 0x14])),
      ("Xing letters", Some(b"Xing")),
      ("Xing bytes", Some(&[0, 0, 0x08, 0xF7])),
      ("music length", Some(&[0, 0, 0x08, 0xF7])),
    ],
    part: &[],
  },
  Setting {
    name: ("Options::with_bit_rate_kind", "constant"),
    apply: |stated| {
      stated.options = stated.options.with_bit_rate_kind(BitRateKind::Constant);
    },
    held: &[("method", Some(&[1]))],
    part: &[],
  },
  Setting {
    name: ("Options::with_bit_rate_kind", "average"),
    apply: |stated| {
      stated.options = stated.options.with_bit_rate_kind(BitRateKind::Average);
    },
    held: &[("method", Some(&[2])), ("Xing letters", Some(b"Xing"))],
    part: &[],
  },
  Setting {
    name: ("Options::with_bit_rate_kind", "variable"),
    apply: |stated| {
      stated.options = stated.options.with_bit_rate_kind(BitRateKind::Variable);
    },
    held: &[("method", Some(&[0])), ("Xing letters", Some(b"Xing"))],
    part: &[],
  },
  Setting {
    name: ("Writer::set_gapless", "576 and 1000"),
    apply: |stated| stated.gapless = Some(Gapless::new(576, 1000).expect("twelve bits")),
    // 0x240 and 0x3E8.
    held: &[("delay and padding", Some(&[0x24, 0x03, 0xE8]))],
    part: &[],
  },
  Setting {
    name: ("Writer::set_replay_gain", "a track's"),
    apply: |stated| stated.track(|gain| gain),
    held: &[],
    part: &[TRACK],
  },
  Setting {
    name: ("ReplayGain::with_track", "-6.5 dB"),
    apply: |stated| stated.track(|gain| gain),
    held: &[],
    part: &[TRACK],
  },
  Setting {
    name: ("ReplayGain::with_album", "+1.2 dB"),
    apply: |stated| {
      let gain = Gain::from_tenths(12).expect("in range");
      stated.replay_gain = stated.replay_gain.with_album(gain);
    },
    // The audiophile gain's name 010, the originator 011, the sign 0.
    held: &[("album gain", Some(&[0b0100_1100, 12]))],
    part: &[],
  },
  Setting {
    name: ("ReplayGain::with_peak", "full scale"),
    apply: |stated| stated.replay_gain = stated.replay_gain.with_peak(1 << 23),
    held: &[("peak", Some(&[0x00, 0x80, 0x00, 0x00]))],
    part: &[],
  },
  Setting {
    name: ("Gain::with_originator", "the user"),
    apply: |stated| stated.track(|gain| gain.with_originator(Originator::User)),
    // The originator 010.
    held: &[("track gain", Some(&[0b0010_1010, 65]))],
    part: &[TRACK],
  },
  Setting {
    name: ("Id3v2::with_version", "2.3"),
    apply: |stated| stated.id3v2(|tag| tag.with_version(Id3v2Version::V3)),
    held: &[("ID3v2 version", Some(&[3])), ("TIT2", Some(b"\x00Base"))],
    part: &[ID3V2],
  },
  Setting {
    name: ("Id3v2::with_unsynchronisation", "on"),
    apply: |stated| stated.id3v2(|tag| tag.with_unsynchronisation(true)),
    // No byte of 0xFF to part from another.
    held: &[],
    part: &[ID3V2],
  },
  Setting {
    name: ("Id3v2::with_padding", "300 bytes"),
    apply: |stated| stated.id3v2(|tag| tag.with_padding(300)),
    held: &[("ID3v2 padding", Some(&[0, 0, 0x01, 0x2C]))],
    part: &[ID3V2],
  },
  Setting {
    name: ("Id3v2::with_text", "a title and an artist"),
    apply: |stated| {
      stated.id3v2(|tag| tag.with_text(&TEXT));
    },
    held: &[("TIT2", Some(b"\x03Title")), ("TPE1", Some(b"\x03Artist"))],
    part: &[ID3V2],
  },
  Setting {
    name: ("Id3v2::with_pictures", "one"),
    apply: |stated| stated.picture(|picture| picture),
    held: &[],
    part: &[ID3V2, APIC],
  },
  Setting {
    name: ("Id3v2::with_chapters", "one"),
    apply: |stated| {
      stated.id3v2(|tag| tag.with_chapters(&CHAPTERS));
    },
    held: &[
      ("CTOC", Some(b"toc\0\x03\x01ch0\0")),
      (
        "CHAP",
        Some(
          b"ch0\0\0\0\0\x01\0\0\x03\xE8\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\
            TIT2\0\0\0\x04\0\0\x03One",
        ),
      ),
    ],
    part: &[ID3V2],
  },
  Setting {
    name: ("Picture::with_kind", "a front cover"),
    apply: |stated| stated.picture(|picture| picture.with_kind(PictureType::FrontCover)),
    held: &[("APIC type", Some(&[3]))],
    part: &[ID3V2, APIC],
  },
  Setting {
    name: ("Picture::with_description", "front"),
    apply: |stated| stated.picture(|picture| picture.with_description("front")),
    held: &[("APIC description", Some(b"front"))],
    part: &[ID3V2, APIC],
  },
  Setting {
    name: ("Id3v1::with_title", "T"),
    apply: |stated| stated.id3v1(|tag| tag.with_title("T")),
    held: &[(
      "ID3v1 title",
      Some(b"T\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"),
    )],
    part: &[ID3V1],
  },
  Setting {
    name: ("Id3v1::with_artist", "A"),
    apply: |stated| stated.id3v1(|tag| tag.with_artist("A")),
    held: &[(
      "ID3v1 artist",
      Some(b"A\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"),
    )],
    part: &[ID3V1],
  },
  Setting {
    name: ("Id3v1::with_album", "L"),
    apply: |stated| stated.id3v1(|tag| tag.with_album("L")),
    held: &[(
      "ID3v1 album",
      Some(b"L\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"),
    )],
    part: &[ID3V1],
  },
  Setting {
    name: ("Id3v1::with_year", "2026"),
    apply: |stated| stated.id3v1(|tag| tag.with_year("2026")),
    held: &[("ID3v1 year", Some(b"2026"))],
    part: &[ID3V1],
  },
  Setting {
    name: ("Id3v1::with_comment", "C"),
    apply: |stated| stated.id3v1(|tag| tag.with_comment("C")),
    held: &[(
      "ID3v1 comment",
      Some(b"C\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"),
    )],
    part: &[ID3V1],
  },
  Setting {
    name: ("Id3v1::with_track", "7"),
    apply: |stated| {
      stated.id3v1(|tag| tag.with_track(core::num::NonZeroU8::new(7).expect("a track")));
    },
    held: &[("ID3v1 track", Some(&[0, 7]))],
    part: &[ID3V1],
  },
  Setting {
    name: ("Id3v1::with_genre", "Rock"),
    apply: |stated| stated.id3v1(|tag| tag.with_genre(17)),
    held: &[("ID3v1 genre", Some(&[17]))],
    part: &[ID3V1],
  },
];

/// No Xing frame, and nothing it would hold.
const NO_XING: &[Held] = &[
  ("Xing header", None),
  ("Xing length", None),
  ("Xing letters", None),
  ("Xing fields", None),
  ("Xing frames", None),
  ("Xing bytes", None),
  ("encoder", None),
  ("method", None),
  ("lowpass", None),
  ("peak", None),
  ("track gain", None),
  ("album gain", None),
  ("encoding flags", None),
  ("bit rate", None),
  ("delay and padding", None),
  ("after them", None),
  ("music length", None),
];

/// What two options make together that neither makes alone, in either
/// order: the builders, by their names and the first's value.
const TOGETHER: &[(&str, &str, &str, &[Held])] = &[
  // The average the encoder was set to, at most 255 kbit/s.
  (
    "Options::with_bit_rate_kind",
    "average",
    "Options::with_bit_rate",
    &[("bit rate", Some(&[255]))],
  ),
  // Version 2.3 writes ASCII as ISO-8859-1, encoding 0.
  (
    "Id3v2::with_version",
    "2.3",
    "Id3v2::with_text",
    &[("TIT2", Some(b"\x00Title")), ("TPE1", Some(b"\x00Artist"))],
  ),
  (
    "Id3v2::with_version",
    "2.3",
    "Id3v2::with_pictures",
    &[("APIC encoding", Some(&[0]))],
  ),
  (
    "Id3v2::with_version",
    "2.3",
    "Picture::with_kind",
    &[("APIC encoding", Some(&[0]))],
  ),
  (
    "Id3v2::with_version",
    "2.3",
    "Picture::with_description",
    &[("APIC encoding", Some(&[0]))],
  ),
  (
    "Id3v2::with_version",
    "2.3",
    "Id3v2::with_chapters",
    &[(
      "CHAP",
      Some(
        b"ch0\0\0\0\0\x01\0\0\x03\xE8\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\
          TIT2\0\0\0\x04\0\0\x00One",
      ),
    )],
  ),
  // The zeros unsynchronisation puts in: one into the JPEG's `FF E0`, and
  // seven between a chapter's eight bytes of `FF`.
  (
    "Id3v2::with_unsynchronisation",
    "on",
    "Id3v2::with_pictures",
    &[("APIC zeros", Some(&[1]))],
  ),
  (
    "Id3v2::with_unsynchronisation",
    "on",
    "Picture::with_kind",
    &[("APIC zeros", Some(&[1]))],
  ),
  (
    "Id3v2::with_unsynchronisation",
    "on",
    "Picture::with_description",
    &[("APIC zeros", Some(&[1]))],
  ),
  (
    "Id3v2::with_unsynchronisation",
    "on",
    "Id3v2::with_chapters",
    &[("CHAP zeros", Some(&[7]))],
  ),
];

/// Takes out of `bytes` the zeros unsynchronisation put in, and counts
/// them.
fn synchronised(bytes: &[u8]) -> (Vec<u8>, u8) {
  let (mut out, mut zeros) = (Vec::new(), 0);
  let mut rest = bytes.iter().peekable();
  while let Some(&byte) = rest.next() {
    out.push(byte);
    if byte == 0xFF && rest.next_if(|&&next| next == 0).is_some() {
      zeros += 1;
    }
  }
  (out, zeros)
}

/// The fields of `stream`, whose frames are `frames`.
fn read(stream: &[u8], frames: &[Vec<u8>]) -> Fields {
  let parsed = Parsed::read(stream);
  let mut fields = Fields::new();
  let mut hold = |name: &str, bytes: &[u8]| {
    assert!(fields.insert(name.to_owned(), bytes.to_vec()).is_none());
  };
  if !parsed.id3v2.is_empty() {
    let (tag, body) = parsed.id3v2.split_at(10);
    hold("ID3v2 version", &tag[3..4]);
    hold("ID3v2 flags", &tag[5..6]);
    let mut at = 0;
    while at < body.len() && body[at] != 0 {
      let id = std::str::from_utf8(&body[at..at + 4]).expect("an identifier");
      let (size, flags) = (unsafe_size(&body[at + 4..at + 8]), &body[at + 8..at + 10]);
      let mut content = body[at + 10..at + 10 + size].to_vec();
      at += 10 + size;
      if flags != [0, 0] {
        // Unsynchronised, with the length its content had before it.
        assert_eq!(flags, [0, 0x03], "{id}");
        let (whole, zeros) = synchronised(&content[4..]);
        assert_eq!(whole.len(), unsafe_size(&content[..4]), "{id}");
        hold(&format!("{id} zeros"), &[zeros]);
        content = whole;
      }
      if id != "APIC" {
        hold(id, &content);
        continue;
      }
      let mut parts = content[1..].splitn(2, |&byte| byte == 0);
      hold("APIC encoding", &content[..1]);
      hold("APIC MIME type", parts.next().expect("a MIME type"));
      let rest = parts.next().expect("a type");
      hold("APIC type", &rest[..1]);
      let mut parts = rest[1..].splitn(2, |&byte| byte == 0);
      hold("APIC description", parts.next().expect("a description"));
      hold("APIC data", parts.next().expect("the data"));
    }
    assert!(body[at..].iter().all(|&byte| byte == 0));
    hold("ID3v2 padding", &((body.len() - at) as u32).to_be_bytes());
  }
  if let Some(xing) = parsed.xing() {
    let frame = parsed.frames[0];
    let tag = &frame[xing.at..];
    for (name, range) in [
      ("Xing letters", 0..4),
      ("Xing fields", 4..8),
      ("Xing frames", 8..12),
      ("Xing bytes", 12..16),
      ("encoder", 120..129),
      ("method", 129..130),
      ("lowpass", 130..131),
      ("peak", 131..135),
      ("track gain", 135..137),
      ("album gain", 137..139),
      ("encoding flags", 139..140),
      ("bit rate", 140..141),
      ("delay and padding", 141..144),
      ("after them", 144..148),
      ("music length", 148..152),
    ] {
      hold(name, &tag[range]);
    }
    hold("Xing header", &frame[..4]);
    hold("Xing length", &(frame.len() as u16).to_be_bytes());
    assert_eq!(xing.music_crc, crc16(&frames.concat()));
    assert_eq!(xing.tag_crc, crc16(&frame[..xing.at + 154]));
    assert_eq!(Xing::read(frame), Some(xing));
  }
  if let Some(tag) = parsed.id3v1 {
    for (name, range) in [
      ("ID3v1 title", 3..33),
      ("ID3v1 artist", 33..63),
      ("ID3v1 album", 63..93),
      ("ID3v1 year", 93..97),
      ("ID3v1 comment", 97..125),
      ("ID3v1 track", 125..127),
      ("ID3v1 genre", 127..128),
    ] {
      hold(name, &tag[range]);
    }
  }
  assert!(parsed.audio() == frames, "the frames as given");
  fields
}

/// **P1 — every public option is in the file beside every other, stated in
/// either order.** Each builder of the crate, of one value — the kind of
/// bit rate of each of its three — alone and with each other one, before
/// it and after: the file, taken apart field by field by a reader that
/// shares none of the writer's code, is the one written out by hand here.
/// What one option makes alone it makes beside the other ([`SETTINGS`]);
/// what two make together alone is written out beside them
/// ([`TOGETHER`]): the average rate an average kind is written with,
/// version 2.3's encodings, and the zeros of unsynchronisation; and of two
/// values of one builder the later stands. Without a Xing frame, nothing
/// it holds.
///
/// And the options are the crate's, every one: each public function named
/// `with_` or `set_` in its source is in the list, and no other.
#[test]
fn p1_every_option_is_written_beside_every_other() {
  let first = header(Version::Mpeg1, Layer::III, 9, 0, false, ChannelMode::Stereo);
  let frames: Vec<Vec<u8>> = (0..3).map(|index| filled(first, index)).collect();
  let made = |settings: &[&Setting]| {
    let mut stated = Stated::new();
    for setting in settings {
      (setting.apply)(&mut stated);
    }
    let (stream, _) = write(
      &stated.options,
      frames.iter().map(Vec::as_slice),
      |writer| {
        if let Some(gapless) = stated.gapless {
          writer.set_gapless(gapless);
        }
        writer.set_replay_gain(stated.replay_gain);
      },
    );
    read(&stream, &frames)
  };
  let expected = |settings: &[&Setting]| {
    let mut fields = Fields::new();
    let mut hold = |held: &[Held]| {
      for (name, bytes) in held {
        match bytes {
          Some(bytes) => fields.insert((*name).to_owned(), bytes.to_vec()),
          None => fields.remove(*name),
        };
      }
    };
    hold(PLAIN);
    for setting in settings {
      setting.part.iter().for_each(|part| hold(part));
    }
    // Of one builder stated twice, the later value.
    let stands: Vec<_> = settings
      .iter()
      .enumerate()
      .filter(|(index, setting)| {
        settings[index + 1..]
          .iter()
          .all(|later| later.name.0 != setting.name.0)
      })
      .map(|(_, setting)| setting)
      .collect();
    stands.iter().for_each(|setting| hold(setting.held));
    for (one, value, other, held) in TOGETHER {
      let is = |name: &str| stands.iter().any(|setting| setting.name.0 == name);
      if stands.iter().any(|setting| setting.name == (one, value)) && is(other) {
        hold(held);
      }
    }
    if stands
      .iter()
      .any(|setting| setting.name.0 == "Options::with_sink")
    {
      hold(NO_XING);
    }
    fields
  };

  let plain = made(&[]);
  assert_eq!(plain, expected(&[]), "nothing stated");
  let (mut judged, mut unseen) = (0, Vec::new());
  for one in SETTINGS {
    let alone = made(&[one]);
    assert_eq!(alone, expected(&[one]), "{:?}", one.name);
    if alone == plain {
      unseen.push(one.name);
    }
    for other in SETTINGS {
      let both = [one, other];
      assert_eq!(
        made(&both),
        expected(&both),
        "{:?}, then {:?}",
        one.name,
        other.name
      );
      judged += 1;
    }
  }
  assert_eq!(judged, 29 * 29);
  // A constant kind is what these frames are: stated, it changes no byte.
  assert_eq!(unseen, [("Options::with_bit_rate_kind", "constant")]);

  // Every builder of the source, behind its type's name.
  let mut builders = BTreeSet::new();
  for source in [
    include_str!("../src/id3v1.rs"),
    include_str!("../src/id3v2.rs"),
    include_str!("../src/io.rs"),
    include_str!("../src/writer.rs"),
    include_str!("../src/xing.rs"),
  ] {
    let mut of = "";
    for line in source.lines() {
      if line.starts_with("mod tests") {
        break;
      }
      if let Some(rest) = line.strip_prefix("impl") {
        // Past the parameters, where it has any.
        let mut open = 0;
        let name = rest.trim_start_matches(|char| {
          open += i32::from(char == '<') - i32::from(char == '>');
          open > 0 || matches!(char, '>' | ' ')
        });
        of = name.split(['<', ' ']).next().expect("a type");
      }
      let function = line
        .strip_prefix("  pub const fn ")
        .or_else(|| line.strip_prefix("  pub fn "));
      if let Some((name, _)) = function.and_then(|rest| rest.split_once('('))
        && (name.starts_with("with_") || name.starts_with("set_"))
      {
        builders.insert(format!("{of}::{name}"));
      }
    }
  }
  // The adapter's two hand their value to the writer's (A1).
  let handed_on = ["SinkWriter::set_gapless", "SinkWriter::set_replay_gain"];
  let listed: BTreeSet<String> = SETTINGS
    .iter()
    .map(|setting| setting.name.0)
    .chain(handed_on)
    .map(str::to_owned)
    .collect();
  assert_eq!(builders, listed);
}
