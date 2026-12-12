//! LAME's own files against this crate's, written from LAME's frames: the
//! Xing/LAME frame field by field, the ID3 tags, and every deliberate
//! difference by name.
//!
//! LAME is the encoder the LAME extension is named for, and its files
//! are what the rules this crate writes by were read from. The files
//! here are made at run time by the `lame` CLI, from a signal made here.
//! The CLI may not be installed, so every law here is `#[ignore]`d: it
//! is counted as ignored where it is not asked for, and where it is asked
//! for (`cargo test -- --include-ignored`) it runs or fails.

#![cfg(not(miri))]

mod support;

use std::{
  num::NonZeroU8,
  path::PathBuf,
  process::{Command, Stdio},
};

use mpegoat::{
  Encoder, FrameHeader, FrameRefusal, Gain, Gapless, Id3v1, Id3v2Version, Layer, Options,
  ReplayGain, Sink, Uncarried, Writer,
};
use support::{ChapterSizes, Corpus, OwnedFrame, OwnedTag, Parsed, crc16, write};

/// The `lame` CLI, and a directory for what it makes.
struct Lame {
  dir: tempfile::TempDir,
}

impl Lame {
  /// The CLI.
  ///
  /// # Panics
  ///
  /// Where it is not installed: a law that asks for it never passes
  /// without running.
  fn new() -> Self {
    let runs = Command::new("lame")
      .arg("--version")
      .stdin(Stdio::null())
      .stdout(Stdio::null())
      .stderr(Stdio::null())
      .status()
      .is_ok_and(|status| status.success());
    assert!(runs, "this law requires the lame CLI, and it does not run");
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("a directory");
    Self { dir }
  }

  /// Writes `bytes` as the file `name`, and answers its path.
  fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
    let path = self.dir.path().join(name);
    std::fs::write(&path, bytes).expect("written");
    path
  }

  /// The MP3 file LAME makes of `wave` under `args`.
  fn encode(&self, name: &str, wave: &[u8], args: &[&str]) -> Vec<u8> {
    let source = self.put(&format!("{name}.wav"), wave);
    let made = self.dir.path().join(format!("{name}.mp3"));
    let output = Command::new("lame")
      .arg("--quiet")
      .args(args)
      .arg(&source)
      .arg(&made)
      .stdin(Stdio::null())
      .output()
      .expect("lame runs");
    assert!(
      output.status.success(),
      "lame {args:?} failed: {}",
      String::from_utf8_lossy(&output.stderr)
    );
    std::fs::read(made).expect("LAME's file")
  }
}

/// A WAV file of `seconds` of 16-bit digital silence.
fn silence(sample_rate: u32, channels: u16, seconds: u32) -> Vec<u8> {
  let mut wave = wave(sample_rate, channels, seconds);
  wave[44..].fill(0);
  wave
}

/// A WAV file of `seconds` of 16-bit sound: a sweep that is loud and
/// quiet by turns, and noise in bursts — so that a variable bit rate
/// varies.
fn wave(sample_rate: u32, channels: u16, seconds: u32) -> Vec<u8> {
  let frames = sample_rate * seconds;
  let data_len = frames * channels as u32 * 2;
  let mut wave = Vec::with_capacity(44 + data_len as usize);
  wave.extend_from_slice(b"RIFF");
  wave.extend_from_slice(&(36 + data_len).to_le_bytes());
  wave.extend_from_slice(b"WAVEfmt ");
  wave.extend_from_slice(&16u32.to_le_bytes());
  wave.extend_from_slice(&1u16.to_le_bytes());
  wave.extend_from_slice(&channels.to_le_bytes());
  wave.extend_from_slice(&sample_rate.to_le_bytes());
  wave.extend_from_slice(&(sample_rate * channels as u32 * 2).to_le_bytes());
  wave.extend_from_slice(&(channels * 2).to_le_bytes());
  wave.extend_from_slice(&16u16.to_le_bytes());
  wave.extend_from_slice(b"data");
  wave.extend_from_slice(&data_len.to_le_bytes());

  let mut state = 0x9E37_79B9_7F4A_7C15u64;
  for n in 0..frames {
    let t = n as f64 / sample_rate as f64;
    let turn = core::f64::consts::TAU * t;
    let sweep = (turn * (200.0 + 90.0 * t)).sin();
    let level = 0.1 + 0.4 * (0.5 + 0.5 * (turn * 0.7).sin());
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    let noise = (state >> 40) as f64 / (1u64 << 23) as f64 - 1.0;
    let burst = if ((t * 2.0) as u64).is_multiple_of(3) {
      0.25
    } else {
      0.0
    };
    for channel in 0..channels {
      let side = if channel == 0 { 1.0 } else { 0.6 };
      let sample = (level * sweep * side + burst * noise).clamp(-1.0, 1.0);
      wave.extend_from_slice(&((sample * 32767.0) as i16).to_le_bytes());
    }
  }
  wave
}

/// One of LAME's codings of the signal.
struct Coding {
  name: &'static str,
  sample_rate: u32,
  channels: u16,
  args: &'static [&'static str],
  /// Whether LAME calls it a variable bit rate: `Xing`, not `Info`.
  vbr: bool,
}

/// Every place a Xing tag lies at — MPEG-1, MPEG-2 and MPEG-2.5, stereo
/// and mono — at a constant, a variable and an average bit rate.
const CODINGS: &[Coding] = &[
  Coding {
    name: "mpeg1-stereo-cbr",
    sample_rate: 44_100,
    channels: 2,
    args: &["-b", "128", "--resample", "44.1"],
    vbr: false,
  },
  Coding {
    name: "mpeg1-stereo-vbr",
    sample_rate: 44_100,
    channels: 2,
    args: &["-V", "4", "--resample", "44.1"],
    vbr: true,
  },
  Coding {
    name: "mpeg1-mono-vbr",
    sample_rate: 48_000,
    channels: 1,
    args: &["-V", "6", "--resample", "48"],
    vbr: true,
  },
  Coding {
    name: "mpeg1-stereo-abr",
    sample_rate: 32_000,
    channels: 2,
    args: &["--abr", "112", "--resample", "32"],
    vbr: true,
  },
  Coding {
    name: "mpeg2-stereo-cbr",
    sample_rate: 22_050,
    channels: 2,
    args: &["-b", "64", "--resample", "22.05"],
    vbr: false,
  },
  Coding {
    name: "mpeg2-mono-vbr",
    sample_rate: 24_000,
    channels: 1,
    args: &["-V", "7", "--resample", "24"],
    vbr: true,
  },
  Coding {
    name: "mpeg25-mono-cbr",
    sample_rate: 8_000,
    channels: 1,
    args: &["-b", "24", "--resample", "8"],
    vbr: false,
  },
  Coding {
    name: "mpeg25-stereo-vbr",
    sample_rate: 11_025,
    channels: 2,
    args: &["-V", "8", "--resample", "11.025"],
    vbr: true,
  },
];

/// **E1 — LAME's own Xing/LAME frame and the one this crate writes from
/// LAME's frames, field by field.** For each coding, LAME's file is taken
/// apart and its audio frames handed to the writer, told what LAME's tag
/// tells: the encoder's string, its delay and padding, its peak and gain,
/// and the tag frame's bit rate.
///
/// First, LAME's own file keeps every rule this crate writes by: its
/// frame count leaves the tag frame out and its byte count and music
/// length take it in; its music CRC is of the audio frames alone; and
/// its tag CRC is of every byte of the frame before it — the rule FFmpeg's
/// muxer departs from, and this crate does not.
///
/// Then the two frames agree in: the tag's place and identifier (`Info`
/// at a constant bit rate, `Xing` otherwise), the flags, the frames, the
/// bytes, the encoder, the peak, the gain with its originator, the delay
/// and the padding, the music length and the music CRC; and every byte
/// after the tag frame is the same.
///
/// And they differ in what is named here, and nothing else:
///
/// | field | LAME | this crate, as FFmpeg's muxer |
/// |---|---|---|
/// | the frame's header | the stream's mode extension, copyright, original and emphasis bits | zeros; stereo or mono |
/// | the frame's bit rate | its own: 128, 64 or 32 kbit/s by version at a variable rate | the caller's ([`Options::with_bit_rate`]) — LAME's here |
/// | the table of contents | from sums of bit rates, the tag frame left out, the first entry zero | from byte counts, the tag frame taken in |
/// | the quality | its `-V` and `-q` | zero |
/// | the revision and method, the lowpass, the encoding flags, the bit rate byte, the misc byte, the preset | the encoder's own settings | zero: a muxer does not know them |
/// | the tag CRC | — | differs with the bytes it covers; the rule is the same |
/// | a stream whose frames are too short for the tag | no tag frame | a frame of the next bit rate that holds it, signed `Xing` |
#[test]
#[ignore = "requires the lame CLI"]
fn e1_lames_own_xing_frame_field_by_field() {
  let lame = Lame::new();
  let mut halved = false;
  for coding in CODINGS {
    let what = coding.name;
    let made = lame.encode(
      what,
      &wave(coding.sample_rate, coding.channels, 12),
      coding.args,
    );
    let theirs = Parsed::read(&made);
    let tag = theirs
      .xing()
      .unwrap_or_else(|| panic!("{what}: no tag frame"));
    let tag_frame = theirs.frames[0];
    let audio = theirs.audio();
    let music = audio.concat();
    let first = FrameHeader::parse(*audio[0].first_chunk().unwrap()).unwrap();
    assert_eq!(first.sample_rate(), coding.sample_rate, "{what}");
    assert_eq!(first.channels() as u16, coding.channels, "{what}");
    // A bag for every entry of the table; and for some, a bag halved.
    assert!(
      audio.len() > mpegoat::xing::TOC_ENTRIES,
      "{what}: {} frames",
      audio.len()
    );
    halved |= audio.len() > mpegoat::xing::BAGS;

    // LAME's own file, by the rules this crate writes by.
    assert_eq!(
      &tag.id,
      if coding.vbr { b"Xing" } else { b"Info" },
      "{what}"
    );
    assert_eq!(tag.flags, 0x0F, "{what}");
    assert_eq!(
      tag.frames as usize,
      audio.len(),
      "{what}: the tag frame is not counted"
    );
    assert_eq!(
      tag.bytes as usize,
      tag_frame.len() + music.len(),
      "{what}: its bytes are"
    );
    assert_eq!(tag.music_len, tag.bytes, "{what}");
    assert_eq!(
      tag.music_crc,
      crc16(&music),
      "{what}: the CRC of the audio frames alone"
    );
    assert_eq!(
      tag.tag_crc,
      crc16(&tag_frame[..tag.at + 154]),
      "{what}: the CRC of every byte before it"
    );
    assert!(
      tag.encoder.starts_with(b"LAME"),
      "{what}: {:?}",
      tag.encoder
    );
    assert!(tag.delay > 0 && tag.padding > 0, "{what}");

    // This crate's, from LAME's frames and what LAME's tag tells.
    let tag_header = FrameHeader::parse(*tag_frame.first_chunk().unwrap()).unwrap();
    let options = Options::new(Layer::III)
      .with_encoder(Encoder::new(&tag.encoder).unwrap())
      .with_bit_rate(tag_header.bit_rate().unwrap());
    let size = (tag.track_gain & 0x1FF) as i32;
    let gain = Gain::from_tenths(if tag.track_gain & 0x200 != 0 {
      -size
    } else {
      size
    })
    .unwrap();
    let mut replay_gain = ReplayGain::new().with_peak(tag.peak);
    if tag.track_gain != 0 {
      // The radio gain, set automatically.
      assert_eq!(tag.track_gain >> 10, (1 << 3) | 3, "{what}");
      replay_gain = replay_gain.with_track(gain);
    }
    // LAME's own tag frame is no audio, and refused as such.
    let (mut writer, _) = Writer::open(&options).unwrap();
    assert_eq!(
      writer.frame(tag_frame).map(|_| ()),
      Err(FrameRefusal::XingFrame { signature: tag.id }),
      "{what}"
    );
    let (written, finished) = write(&options, audio.iter().copied(), |writer| {
      writer.set_gapless(Gapless::new(tag.delay, tag.padding).unwrap());
      writer.set_replay_gain(replay_gain);
    });
    assert!(
      finished.report().is_empty(),
      "{what}: {:?}",
      finished.report()
    );
    let ours = Parsed::read(&written);
    let own = ours
      .xing()
      .unwrap_or_else(|| panic!("{what}: no Xing frame"));
    let own_frame = ours.frames[0];

    // What agrees.
    assert_eq!(own_frame.len(), tag_frame.len(), "{what}");
    assert_eq!(
      (own.at, own.id, own.flags, own.frames, own.bytes),
      (tag.at, tag.id, tag.flags, tag.frames, tag.bytes),
      "{what}"
    );
    assert_eq!(
      (own.encoder, own.peak, own.delay, own.padding),
      (tag.encoder, tag.peak, tag.delay, tag.padding),
      "{what}"
    );
    assert_eq!(
      (own.music_len, own.music_crc, own.album_gain),
      (tag.music_len, tag.music_crc, tag.album_gain),
      "{what}"
    );
    assert!(
      written[own_frame.len()..] == made[tag_frame.len()..],
      "{what}: the audio"
    );
    // Bytes of the frame that are no field of the tag: zeros in both.
    assert!(own_frame[4..own.at].iter().all(|&byte| byte == 0), "{what}");
    assert!(tag_frame[4..tag.at].iter().all(|&byte| byte == 0), "{what}");
    assert!(
      own_frame[own.at + 156..] == tag_frame[tag.at + 156..],
      "{what}"
    );

    // What differs, by name.
    // The header: LAME's keeps the stream's low bits.
    let mono = if coding.channels == 1 { 0xC0 } else { 0 };
    assert_eq!(
      u32::from_be_bytes(own_frame[..4].try_into().unwrap()),
      (tag_header.bits() & 0xFFFF_FC00) | mono,
      "{what}"
    );
    // The table: within the tag frame's share of the stream, and a step.
    let share = (256 * tag_frame.len()).div_ceil(tag.bytes as usize) as i32;
    for (entry, (&own, &theirs)) in own.toc.iter().zip(&tag.toc).enumerate() {
      let apart = (own as i32 - theirs as i32).abs();
      assert!(
        apart <= share + 1,
        "{what}: entry {entry} is {own}, LAME's {theirs}, and the tag frame's share {share}"
      );
    }
    assert_eq!(tag.toc[0], 0, "{what}");
    assert!(own.toc.is_sorted() && tag.toc.is_sorted(), "{what}");
    // The encoder's own settings: zero here.
    assert_eq!(
      (
        own.quality,
        own.revision,
        own.lowpass,
        own.encoding_flags,
        own.bit_rate
      ),
      (0, 0, 0, 0, 0),
      "{what}"
    );
    assert_eq!((own.misc, own.mp3_gain, own.preset), (0, 0, 0), "{what}");
    assert!(
      tag.quality != 0 && tag.lowpass != 0 && tag.misc != 0,
      "{what}: {tag:?}"
    );
    // The gain: LAME's, its originator with it.
    assert_eq!(own.track_gain, tag.track_gain, "{what}");
    // The tag CRC: the same rule, over bytes that differ.
    assert_eq!(own.tag_crc, crc16(&own_frame[..own.at + 154]), "{what}");
  }
  assert!(halved, "no coding fills the bag");

  // A stream whose frames are too short for the tag: 144 bytes each, at
  // 16 kbit/s and 8 kHz, and the tag wants 169. LAME writes no tag frame;
  // this crate, as FFmpeg's muxer, one of the next bit rate that holds it
  // — signed `Xing`, as the frames are not of its rate.
  let made = lame.encode(
    "short-frames",
    &wave(8_000, 1, 12),
    &["-b", "16", "--resample", "8"],
  );
  let theirs = Parsed::read(&made);
  assert!(theirs.xing().is_none(), "LAME writes a tag frame after all");
  assert!(theirs.frames.iter().all(|frame| frame.len() == 144));
  let (written, finished) = write(
    &Options::new(Layer::III),
    theirs.frames.iter().copied(),
    |_| {},
  );
  let ours = Parsed::read(&written);
  let own = ours.xing().expect("a Xing frame");
  assert_eq!((ours.frames[0].len(), &own.id), (216, b"Xing"));
  assert_eq!(own.frames as usize, theirs.frames.len());
  assert_eq!(own.music_crc, crc16(&made));
  assert!(written[216..] == made[..] && finished.report().is_empty());

  // LAME's `-p`, a CRC after every header: its tag frame holds the tag
  // where it is without one, and is refused as LAME's own; its audio
  // frames are taken.
  for (what, sample_rate, channels, args) in [
    (
      "crc-stereo",
      44_100,
      2,
      &["-p", "-b", "128", "--resample", "44.1"][..],
    ),
    (
      "crc-mono",
      44_100,
      1,
      &["-p", "-m", "m", "-b", "64", "--resample", "44.1"],
    ),
    (
      "crc-lsf",
      22_050,
      2,
      &["-p", "-b", "64", "--resample", "22.05"],
    ),
  ] {
    let made = lame.encode(what, &wave(sample_rate, channels, 2), args);
    let theirs = Parsed::read(&made);
    let first = FrameHeader::parse(*theirs.frames[0].first_chunk().unwrap()).unwrap();
    assert!(first.is_protected(), "{what}");
    let (mut writer, _) = Writer::open(&Options::new(Layer::III)).unwrap();
    assert_eq!(
      writer.frame(theirs.frames[0]).map(|_| ()),
      Err(FrameRefusal::XingFrame {
        signature: *b"Info"
      }),
      "{what}"
    );
    for frame in &theirs.frames[1..] {
      writer
        .frame(frame)
        .unwrap_or_else(|refusal| panic!("{what}: {refusal}"));
    }
  }
}

/// **E2 — LAME's ID3v1 tag and this crate's, byte for byte.** The same
/// fields given to `lame --id3v1-only` and to [`Id3v1`]: a tag with a
/// track, which takes the comment's last two bytes; one without, whose
/// comment has all thirty; fields past thirty bytes, cut at thirty; and a
/// tag of no field but a title — its genre 255, its year zeros.
#[test]
#[ignore = "requires the lame CLI"]
fn e2_lames_own_id3v1_tag_byte_for_byte() {
  let lame = Lame::new();
  let sound = wave(44_100, 2, 1);
  let long = "A title that is longer than the thirty bytes a field holds";
  let thirty = "A comment of thirty bytes, yes";
  assert_eq!(thirty.len(), 30);
  let cases: [(&str, &[&str], Id3v1<'_>); 4] = [
    (
      "every-field",
      &[
        "--tt", "Title", "--ta", "Artist", "--tl", "Album", "--ty", "2026", "--tc", "Comment",
        "--tn", "7", "--tg", "17",
      ],
      Id3v1::new()
        .with_title("Title")
        .with_artist("Artist")
        .with_album("Album")
        .with_year("2026")
        .with_comment("Comment")
        .with_track(NonZeroU8::new(7).unwrap())
        .with_genre(17),
    ),
    (
      "no-track",
      &["--tt", "Title", "--tc", thirty, "--tg", "0"],
      Id3v1::new()
        .with_title("Title")
        .with_comment(thirty)
        .with_genre(0),
    ),
    (
      "cut",
      &[
        "--tt", long, "--ta", long, "--tl", long, "--tc", long, "--tn", "255",
      ],
      Id3v1::new()
        .with_title(long)
        .with_artist(long)
        .with_album(long)
        .with_comment(long)
        .with_track(NonZeroU8::new(255).unwrap()),
    ),
    ("a-title", &["--tt", "T"], Id3v1::new().with_title("T")),
  ];
  for (what, fields, tag) in cases {
    let mut args = vec!["-b", "128", "--id3v1-only"];
    args.extend_from_slice(fields);
    let made = lame.encode(what, &sound, &args);
    let theirs = Parsed::read(&made);
    let tail = theirs
      .id3v1
      .unwrap_or_else(|| panic!("{what}: no ID3v1 tag"));
    assert!(theirs.id3v2.is_empty(), "{what}");

    let options = Options::new(Layer::III).with_id3v1(tag);
    let (written, finished) = write(&options, theirs.audio().iter().copied(), |_| {});
    assert_eq!(finished.tail(), tail, "{what}");
    assert_eq!(&written[written.len() - 128..], tail, "{what}");
    assert_eq!(
      finished.report().is_empty(),
      what != "cut",
      "{what}: {:?}",
      finished.report()
    );
  }
}

/// The frames of a version 2.3 tag as they lie: each one's identifier and
/// its content.
fn lying(tag: &[u8]) -> Vec<(&[u8], &[u8])> {
  let mut frames = Vec::new();
  let mut at = 10;
  while at + 10 <= tag.len() && tag[at] != 0 {
    let len = u32::from_be_bytes(tag[at + 4..at + 8].try_into().unwrap()) as usize;
    assert_eq!(tag[at + 8..at + 10], [0, 0], "no frame flags");
    frames.push((&tag[at..at + 4], &tag[at + 10..at + 10 + len]));
    at += 10 + len;
  }
  frames
}

/// **E3 — LAME's ID3v2 tag and this crate's of the same frames.** LAME
/// writes version 2.3: its own `TSSE` and `TLEN`, the text given it, a
/// `TXXX` frame, and the picture. Its tag is read, and the frames it
/// holds handed to [`Id3v2`](mpegoat::Id3v2) as they are, in their order.
/// What this crate then writes reads back as the same tag — every frame,
/// the description and the value of `TXXX`, the picture's type, its MIME
/// type and its bytes — and neither tag ends a text frame's last string
/// with a terminator: FFmpeg's does, LAME's and this crate's do not.
///
/// Frame by frame the bytes are the same too, where the two choose the
/// same encoding: every frame LAME writes in ISO-8859-1, the picture
/// among them. The one difference, by name: **LAME's CLI writes the text
/// given on its command line in UTF-16 whatever it holds; this crate
/// writes a frame whose strings are all ASCII in ISO-8859-1**, as FFmpeg's
/// muxer does — so those frames hold the same text in one byte a
/// character, not two and a byte order mark.
#[test]
#[ignore = "requires the lame CLI"]
fn e3_lames_own_id3v2_tag_frame_by_frame() {
  let lame = Lame::new();
  let art = [
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 1, 2, 3, 4, 5, 6, 7, 8, 9,
    0xFF, 0x00, 0xFF, 0xE0, 0x80,
  ];
  let art_at = lame.put("art.jpg", &art);
  let made = lame.encode(
    "tagged",
    &wave(44_100, 2, 1),
    &[
      "-b",
      "128",
      "--id3v2-only",
      "--tt",
      "Title",
      "--ta",
      "Artist",
      "--tl",
      "Album",
      "--ty",
      "2026",
      "--tn",
      "7",
      "--tg",
      "17",
      "--tv",
      "TXXX=mood=calm",
      "--tv",
      "TCOM=Composer",
      "--ti",
      art_at.to_str().unwrap(),
    ],
  );
  let theirs = Parsed::read(&made);
  assert!(theirs.id3v1.is_none());
  let tag = OwnedTag::read(theirs.id3v2, ChapterSizes::Synchsafe);
  assert_eq!(tag.version, 3);
  assert_eq!(tag.terminators, 0, "LAME ends no text frame's last string");
  let named = |id: &[u8; 4]| {
    tag.frames.iter().find_map(|frame| match frame {
      OwnedFrame::Text {
        id: found,
        description,
        text,
      } if found == id => Some((description.as_deref(), text.as_str())),
      _ => None,
    })
  };
  assert_eq!(named(b"TIT2"), Some((None, "Title")));
  assert_eq!(named(b"TRCK"), Some((None, "7")));
  assert_eq!(named(b"TCON"), Some((None, "Rock")));
  assert_eq!(named(b"TXXX"), Some((Some("mood"), "calm")));
  assert!(named(b"TSSE").is_some() && named(b"TLEN").is_some());
  assert!(tag.frames.iter().any(|frame| matches!(
    frame,
    OwnedFrame::Picture { mime_type, kind: 0, description, data }
      if mime_type == "image/jpeg" && description.is_empty() && data == &art
  )));

  let written = tag.with(|id3v2| {
    assert_eq!(id3v2.version(), Id3v2Version::V3);
    let options = Options::new(Layer::III).with_id3v2(id3v2);
    write(&options, theirs.audio().iter().copied(), |_| {}).0
  });
  let ours = Parsed::read(&written);
  let own = OwnedTag::read(ours.id3v2, ChapterSizes::Synchsafe);
  assert_eq!(own, tag, "the same tag, and no terminator in either");

  let (theirs, ours) = (lying(theirs.id3v2), lying(ours.id3v2));
  assert_eq!(theirs.len(), ours.len());
  let mut respelled = 0;
  for (&(id, theirs), &(own_id, ours)) in theirs.iter().zip(&ours) {
    let what = String::from_utf8_lossy(id);
    assert_eq!(id, own_id);
    if theirs[0] == 0 {
      assert_eq!(ours, theirs, "{what}: ISO-8859-1 in both");
      continue;
    }
    // LAME's UTF-16, little-endian after its mark; this crate's
    // ISO-8859-1: the same characters, a byte each.
    assert_eq!((theirs[0], ours[0]), (1, 0), "{what}");
    let wide: Vec<u16> = theirs[1..]
      .as_chunks::<2>()
      .0
      .iter()
      .map(|&pair| u16::from_le_bytes(pair))
      .filter(|&unit| unit != 0xFEFF)
      .collect();
    let narrow: Vec<u16> = ours[1..].iter().map(|&byte| byte as u16).collect();
    assert_eq!(wide, narrow, "{what}");
    respelled += 1;
  }
  assert!(
    respelled >= 6,
    "{respelled} frames of the command line's text"
  );
}

/// **E4 — LAME's free format frames are carried, and mpg123 decodes them as
/// it decodes LAME's own file.** `lame --freeformat -b 400` opens its file
/// with a free format `Info` frame of its frames' own length and channel
/// mode. Its audio frames, its encoder string and its delay and padding
/// are handed to the writer, which takes them all; writes a Xing frame
/// of the same length, whose header mpg123 finds the next frame by, and
/// the frames as LAME wrote them; and reports the free format. mpg123
/// decodes this crate's file to the very samples it decodes LAME's to,
/// the source's and no more. Into a sink that cannot seek the frames are
/// written alone, the fields of the Xing frame reported, and mpg123
/// decodes every frame. FFmpeg decodes no sample of any of the three
/// files, and its probe chains no frame of them, whose headers it reads
/// none of — taken for MPEG audio by the name alone, and of no name or
/// over a pipe for nothing: the lines the report names.
#[test]
#[ignore = "requires the lame, ffmpeg and mpg123 CLIs"]
fn e4_lames_free_format_frames_are_carried() {
  let lame = Lame::new();
  let corpus = Corpus::new();
  let made = lame.encode(
    "free",
    &wave(44_100, 2, 4),
    &["--freeformat", "-b", "400", "--resample", "44.1"],
  );
  let theirs = Parsed::read(&made);
  let tag = theirs.xing().expect("LAME's free format Info frame");
  let tag_frame = theirs.frames[0];
  let tag_header = FrameHeader::parse(*tag_frame.first_chunk().unwrap()).unwrap();
  assert_eq!((tag_header.bit_rate_index(), &tag.id), (0, b"Info"));
  let audio = theirs.audio();
  assert_eq!(tag.frames as usize, audio.len());
  let options = Options::new(Layer::III).with_encoder(Encoder::new(&tag.encoder).unwrap());
  let gapless = Gapless::new(tag.delay, tag.padding).unwrap();
  let (written, finished) = write(&options, audio.iter().copied(), |writer| {
    writer.set_gapless(gapless)
  });
  let unprobed = Uncarried::LowProbeScore { chained: 0 };
  assert_eq!(
    finished.report().uncarried(),
    [Uncarried::FreeFormat, unprobed]
  );
  let ours = Parsed::read(&written);
  let own = ours.xing().expect("a Xing frame");
  let own_frame = ours.frames[0];
  assert_eq!(own_frame.len(), tag_frame.len());
  let own_header = FrameHeader::parse(*own_frame.first_chunk().unwrap()).unwrap();
  // mpg123's mask: the sync word, the version, the layer, the bit rate,
  // the sample rate and the channel mode.
  assert_eq!(
    own_header.bits() & 0xFFFE_FCC0,
    tag_header.bits() & 0xFFFE_FCC0
  );
  assert_eq!(
    (own.id, own.frames, own.bytes, own.delay, own.padding),
    (tag.id, tag.frames, tag.bytes, tag.delay, tag.padding)
  );
  assert!(written[own_frame.len()..] == made[tag_frame.len()..]);

  let ours_path = corpus.put("ours-free.mp3", &written);
  let theirs_path = corpus.put("lame-free.mp3", &made);
  let decoded = corpus.mpg123(&[], &ours_path);
  assert_eq!(decoded.len(), 4 * 44_100 * 2 * 2, "the source's samples");
  assert!(decoded == corpus.mpg123(&[], &theirs_path));

  let unseekable = options.with_sink(Sink::Unseekable);
  let (raw, finished) = write(&unseekable, audio.iter().copied(), |writer| {
    writer.set_gapless(gapless)
  });
  assert!(raw == audio.concat());
  assert_eq!(
    finished.report().uncarried(),
    [
      Uncarried::FrameCount,
      Uncarried::SeekTable,
      Uncarried::AudioChecksum,
      Uncarried::Encoder,
      Uncarried::FreeFormat,
      Uncarried::Gapless {
        delay: gapless.delay(),
        padding: gapless.padding()
      },
      unprobed,
    ]
  );
  let raw_path = corpus.put("raw-free.mp3", &raw);
  assert_eq!(
    corpus.mpg123(&[], &raw_path).len(),
    audio.len() * 1152 * 2 * 2,
    "every frame"
  );

  // FFmpeg: no sample of any.
  for path in [&ours_path, &theirs_path, &raw_path] {
    let output = Command::new("ffmpeg")
      .args(["-hide_banner", "-loglevel", "quiet", "-i"])
      .arg(path)
      .args(["-f", "s16le", "-"])
      .stdin(Stdio::null())
      .output()
      .expect("ffmpeg runs");
    assert!(output.stdout.is_empty(), "{path:?}: FFmpeg decoded some");
  }
}

/// **E5 — the Xing frame is signed `Xing` where any frame is of another
/// rate than it, or where the caller states a variable bit rate; LAME's
/// own files agree.** LAME's `-V 2` of digital silence is every frame of
/// 32 kbit/s, and its tag frame of 128, signed `Xing` by LAME's mode.
/// Written from those frames at LAME's tag frame rate, or at the first
/// frame's own raised until the tag fits, this crate's Xing frame is of
/// another rate than every audio frame, and signed `Xing` as LAME's: a
/// reader that takes an `Info` stream's rate from its first frame —
/// ExifTool stated such a file 0.53 s long, not 2.04 — takes the counts
/// instead. LAME's `-b 128` is every frame of the tag frame's own rate,
/// signed `Info` by both; and `Xing` where the caller says the encoder
/// coded at a variable bit rate ([`Options::with_vbr`]).
#[test]
#[ignore = "requires the lame CLI"]
fn e5_the_signature_is_by_the_rates_or_the_callers_word() {
  let lame = Lame::new();
  let made = lame.encode(
    "silence",
    &silence(44_100, 2, 2),
    &["-V", "2", "--resample", "44.1"],
  );
  let theirs = Parsed::read(&made);
  let tag = theirs.xing().expect("LAME's tag frame");
  let tag_header = FrameHeader::parse(*theirs.frames[0].first_chunk().unwrap()).unwrap();
  assert_eq!((&tag.id, tag_header.bit_rate()), (b"Xing", Some(128_000)));
  let audio = theirs.audio();
  assert!(
    audio.iter().all(|frame| frame[2] >> 4 == 1),
    "32 kbit/s, every one"
  );
  for options in [
    Options::new(Layer::III).with_bit_rate(128_000),
    Options::new(Layer::III),
  ] {
    let (written, _) = write(&options, audio.iter().copied(), |_| {});
    let ours = Parsed::read(&written);
    assert_ne!(ours.frames[0][2] >> 4, 1, "the Xing frame holds the tag");
    assert_eq!(&ours.xing().unwrap().id, b"Xing");
  }

  let made = lame.encode(
    "constant",
    &wave(44_100, 2, 2),
    &["-b", "128", "--resample", "44.1"],
  );
  let theirs = Parsed::read(&made);
  assert_eq!(&theirs.xing().unwrap().id, b"Info");
  let audio = theirs.audio();
  for (options, signature) in [
    (Options::new(Layer::III), b"Info"),
    (Options::new(Layer::III).with_vbr(), b"Xing"),
  ] {
    let (written, _) = write(&options, audio.iter().copied(), |_| {});
    let ours = Parsed::read(&written);
    assert_eq!(ours.frames[0].len(), theirs.frames[0].len());
    assert_eq!(&ours.xing().unwrap().id, signature);
  }
}

/// **E6 — libmpg123 decodes every frame, or the report names the stream
/// as one it finds no spacing of.** libmpg123 looks for the next frame
/// from the first it reads before it decodes, and of a free format
/// stream takes the frames' length from where it finds the first's
/// header alike (`HDR_SAMEMASK`: the channel mode among it), to 3460
/// bytes. Written into either sink, from LAME's own frames — of free
/// format at 400 kbit/s, and of 128 — and from frames of silence of
/// free format at 1440 and at 4000 bytes: libmpg123's API decodes every
/// sample the frames code, less the 529 of its decoder's delay where a
/// Xing frame states the trim (law B2) — or the report names
/// [`Uncarried::Unsynced`], and it decodes fewer. So the review's own: a
/// single frame without a Xing frame decodes to nothing, of either bit
/// rate; a stream of stereo then joint stereo, or of the two by turns,
/// decodes short of its frames without one, and whole with one; and one
/// of a mode throughout decodes whole. And a stream whose Xing frame
/// holds four bytes that read as the header — of its encoder string —
/// decodes short with it, and whole without.
#[test]
#[ignore = "requires the lame CLI and mpg123-tags"]
fn e6_libmpg123_finds_the_spacing_or_the_report_says_it_does_not() {
  let lame = Lame::new();
  let corpus = Corpus::new();
  let audio = |made: &[u8]| -> Vec<Vec<u8>> {
    Parsed::read(made)
      .audio()
      .iter()
      .map(|frame| frame.to_vec())
      .collect()
  };
  let free = audio(&lame.encode(
    "free",
    &wave(44_100, 2, 4),
    &["--freeformat", "-b", "400", "--resample", "44.1"],
  ));
  assert_eq!(free[0][2] >> 4, 0, "free format");
  let stated = audio(&lame.encode(
    "stated",
    &wave(44_100, 2, 2),
    &["-b", "128", "--resample", "44.1"],
  ));
  // The review's channel modes: stereo (0) and joint stereo (1), each
  // frame's header's two bits.
  let moded = |mode: fn(usize) -> u8| -> Vec<Vec<u8>> {
    free[..32]
      .iter()
      .enumerate()
      .map(|(index, frame)| {
        let mut frame = frame.clone();
        frame[3] = (frame[3] & 0x3F) | mode(index) << 6;
        frame
      })
      .collect()
  };
  // Free format frames of silence: MPEG-1 layer III, one channel, at
  // 44.1 kHz (`FF FB 00 C0`) or at 48 (`FF FB 04 C0`).
  let silent = |header: [u8; 4], len: usize| -> Vec<Vec<u8>> {
    let mut frame = vec![0; len];
    frame[..4].copy_from_slice(&header);
    vec![frame; 64]
  };
  let at_44 = [0xFF, 0xFB, 0x00, 0xC0];
  let at_48 = [0xFF, 0xFB, 0x04, 0xC0];
  // An encoder string the Xing frame holds that reads as the header.
  let named = Encoder::new(&at_48).unwrap();
  let cases: [(&str, Vec<Vec<u8>>, Encoder); 11] = [
    ("one free format frame", free[..1].to_vec(), Encoder::NONE),
    ("two free format frames", free[..2].to_vec(), Encoder::NONE),
    (
      "eight free format frames",
      free[..8].to_vec(),
      Encoder::NONE,
    ),
    (
      "one frame of 128 kbit/s",
      stated[..1].to_vec(),
      Encoder::NONE,
    ),
    (
      "two frames of 128 kbit/s",
      stated[..2].to_vec(),
      Encoder::NONE,
    ),
    ("32 frames of stereo", moded(|_| 0), Encoder::NONE),
    (
      "32 frames, stereo then joint",
      moded(|index| (index > 0) as u8),
      Encoder::NONE,
    ),
    (
      "32 frames, stereo and joint by turns",
      moded(|index| (index % 2) as u8),
      Encoder::NONE,
    ),
    (
      "64 free format frames of 1440 bytes",
      silent(at_44, 1440),
      Encoder::NONE,
    ),
    (
      "64 free format frames of 4000 bytes",
      silent(at_44, 4000),
      Encoder::NONE,
    ),
    (
      "64 free format frames, the header in the encoder string",
      silent(at_48, 1440),
      named,
    ),
  ];
  let mut decoded_of = Vec::new();
  for (name, frames, encoder) in &cases {
    for sink in [Sink::Seekable, Sink::Unseekable] {
      let what = format!("{name}, {sink:?}");
      let options = Options::new(Layer::III)
        .with_sink(sink)
        .with_encoder(*encoder);
      let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
      let channels = if frames[0][3] >> 6 == 3 { 1 } else { 2 };
      let trim = if finished.patch().is_some() { 529 } else { 0 };
      let whole = (frames.len() * 1152 - trim) * channels * 2;
      let decoded = corpus.mpg123_decoded(&corpus.put("e6.mp3", &stream));
      let unsynced = finished.report().uncarried().contains(&Uncarried::Unsynced);
      if unsynced {
        assert!(decoded.pcm < whole, "{what}: {decoded:?} of {whole}");
      } else {
        assert_eq!(
          (decoded.end, decoded.pcm),
          (support::MPG123_DONE, whole),
          "{what}: {:?}",
          finished.report()
        );
      }
      decoded_of.push((what, unsynced, decoded.pcm));
    }
  }
  let held = |what: &str| {
    decoded_of
      .iter()
      .find(|(name, ..)| name == what)
      .map(|(_, unsynced, pcm)| (*unsynced, *pcm))
      .unwrap()
  };
  // The review's: a single frame without a Xing frame, of either bit
  // rate, decodes to nothing; a stream of one mode decodes whole; one
  // that changes it does not — how much it loses is of the frames' bytes
  // — and frames past libmpg123's hold decode to nothing.
  assert_eq!(held("one free format frame, Unseekable"), (true, 0));
  assert_eq!(held("one frame of 128 kbit/s, Unseekable"), (true, 0));
  assert_eq!(held("two free format frames, Unseekable"), (false, 9_216));
  assert_eq!(held("32 frames of stereo, Unseekable"), (false, 147_456));
  assert!(held("32 frames, stereo then joint, Unseekable").0);
  assert!(held("32 frames, stereo and joint by turns, Unseekable").0);
  assert_eq!(
    held("64 free format frames of 4000 bytes, Seekable"),
    (true, 0)
  );
  // A Xing frame of the first frame's mode gives libmpg123 the spacing.
  for name in [
    "one free format frame",
    "32 frames, stereo then joint",
    "32 frames, stereo and joint by turns",
  ] {
    assert!(!held(&format!("{name}, Seekable")).0, "{name}");
  }
  // Four bytes alike the header within the Xing frame, where it searches
  // from that.
  let name = "64 free format frames, the header in the encoder string";
  assert!(held(&format!("{name}, Seekable")).0);
  assert!(!held(&format!("{name}, Unseekable")).0);
}

/// **E7 — four bytes alike the header across the first two frames are
/// reported where libmpg123 searches from the first.** Of LAME's own free
/// format frames of one channel, the first's last three bytes made the
/// header's first three: with the next frame's first, they read as the
/// header to libmpg123 (`HDR_SAMEMASK`), which takes the frames' length
/// three bytes short. Written into a sink that cannot seek, where it
/// searches from the first frame, the report names the stream
/// ([`Uncarried::Unsynced`]) and libmpg123 decodes other samples than of
/// the same frames with a Xing frame — from which it finds the spacing,
/// and which is not reported. The frames as LAME made them decode alike
/// either way. Each judged by libmpg123's API: of the Xing frame's file,
/// the samples an application gets, its decoder's 529 samples of delay
/// trimmed; and of each file, every frame's audio, gapless decoding off.
#[test]
#[ignore = "requires the lame CLI and mpg123-tags"]
fn e7_a_header_across_the_first_two_frames_is_reported() {
  let lame = Lame::new();
  let corpus = Corpus::new();
  let made = lame.encode(
    "mono",
    &wave(44_100, 1, 2),
    &["--freeformat", "-b", "320", "-m", "m", "--resample", "44.1"],
  );
  let frames: Vec<Vec<u8>> = Parsed::read(&made)
    .audio()
    .iter()
    .map(|frame| frame.to_vec())
    .collect();
  assert_eq!(
    (frames[0][2] >> 4, frames[0][3] >> 6),
    (0, 3),
    "free format, one channel"
  );
  let mut across = frames.clone();
  let len = across[0].len();
  let opening = [across[0][0], across[0][1], across[0][2]];
  across[0][len - 3..].copy_from_slice(&opening);
  let heard = |frames: &[Vec<u8>], sink: Sink| {
    let options = Options::new(Layer::III).with_sink(sink);
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let unsynced = finished.report().uncarried().contains(&Uncarried::Unsynced);
    let file = corpus.put("e7.mp3", &stream);
    let audio = support::mpg123_audio(&corpus.mpg123_frames(&file));
    (unsynced, corpus.mpg123_decoded(&file), audio)
  };
  for (name, frames, reported) in [
    ("as LAME made them", &frames, false),
    ("the first ending as the header opens", &across, true),
  ] {
    let (unsynced, decoded, with_xing) = heard(frames, Sink::Seekable);
    assert!(!unsynced, "{name}: with the Xing frame");
    assert_eq!(
      (decoded.end, decoded.pcm),
      (support::MPG123_DONE, (frames.len() * 1152 - 529) * 2),
      "{name}"
    );
    assert_eq!(with_xing.len(), frames.len(), "{name}");
    let (unsynced, _, without) = heard(frames, Sink::Unseekable);
    assert_eq!(unsynced, reported, "{name}: without");
    assert_eq!(
      without == with_xing,
      !reported,
      "{name}: {} and {} frames",
      without.len(),
      with_xing.len()
    );
  }
}

/// **E8 — at each edge of libmpg123's search for a free format stream's
/// spacing, it reads every frame where the report names nothing, and not
/// where it names the stream.** libmpg123 takes the frames' length from
/// the first frame it reads — the Xing frame, where there is one — to the
/// first four bytes alike its header in `HDR_SAMEMASK`, which holds
/// neither the CRC bit nor the padding, at an offset from 5 to 3460 in
/// the frame (`guess_freeformat_framesize`, `parse.c` 737–766: it reads
/// the four bytes at offset 4, and shifts a byte in before it compares).
/// Judged by libmpg123's API a frame at a time
/// ([`Corpus::mpg123_frames`]): read right is each frame at the offset it
/// was written at, of the first frame's decoder, to the track's end; the
/// report names [`Uncarried::Unsynced`] exactly where it is not. Each of
/// the three is the first to show a stream read wrong: the offsets, a
/// decoder made fresh after the first frame, or decoding ending short of
/// the track's end. The review's streams, written byte for byte as its
/// generators wrote them:
///
/// - frames of silence of 3460 bytes, the most it takes, read right into
///   either sink; of 3461, read not at all, and named;
/// - four frames of 400 bytes, the first holding its header again at
///   offset 4, which libmpg123 does not compare: read right; at offset 5,
///   or at 100, as written or of the CRC bit flipped: read wrong, and
///   named — into a sink that cannot seek, where libmpg123 searches from
///   that frame; into one that can it searches from the Xing frame, and
///   reads each right, and nothing is named;
/// - a layer II stream of one channel whose first frame, of eight bytes,
///   padded, ends in the header's first three bytes, which with the next
///   frame's first read as the header at offset 5: read wrong, and named;
///   the same of zeros there read right;
/// - layer I frames of 216 bytes, and 220 padded: the first unpadded and
///   the rest padded, or padded by turns, which libmpg123 reads each at
///   its offset — it counts the padding a byte, takes a padded frame
///   three bytes short, and finds the next frame anew three bytes on, of
///   a fresh decoder: read wrong, and named; unpadded every one, or padded
///   every one, read right.
///
/// And two built here. A stream of 177-byte frames of one channel, the
/// least a Xing frame of one channel is, whose Xing frame ends in its
/// music CRC's low byte and its own CRC, which with the first frame's
/// first byte read as the header — of the encoder string `E80001466`, and
/// the last frame's last byte `0x07`, found by search: read wrong, and
/// named; of no encoder string, read right. Without the Xing frame, into
/// a sink that cannot seek, the same frames read right. And a lone frame
/// of 1000 bytes, holding its header again at 600, before an ID3v1 tag:
/// libmpg123 takes the frame to those bytes, and the bytes from them for
/// a frame that runs past the file's end — its one frame at its offset,
/// of the first decoder, and decoding ends in an error, its file position
/// past the stream's length, which leaves the tag out (`MPG123_ERR`, not
/// `MPG123_DONE`: `get_next_frame`, `libmpg123.c` 866–875; `get_fileinfo`,
/// `readers.c` 410–443): named. Without the tag it decodes to the track's
/// end the frame it took short (law E9).
#[test]
#[ignore = "requires mpg123-tags"]
fn e8_libmpg123s_free_format_search_is_reported_at_each_edge() {
  /// `HDR_SAMEMASK` (`mpeghead.h` 81).
  const SAMEMASK: u32 = 0xFFFE_FCC0;
  /// The first of the judge's three to show libmpg123 reading a stream
  /// wrong, or none.
  #[derive(Debug, Clone, Copy, PartialEq, Eq)]
  enum Read {
    /// Each frame at its offset, of the first frame's decoder, to the
    /// track's end.
    Right,
    /// A frame read elsewhere, or none, or one more.
    Offsets,
    /// Each frame at its offset, and one after the first of a fresh
    /// decoder.
    Fresh,
    /// Each frame at its offset, of the first frame's decoder, and
    /// decoding ending short of the track's end.
    End,
  }
  let corpus = Corpus::new();
  let alike = |window: &[u8], header: [u8; 4]| {
    let window: [u8; 4] = window.try_into().unwrap();
    u32::from_be_bytes(window) & SAMEMASK == u32::from_be_bytes(header) & SAMEMASK
  };
  // The first offset, from the fifth byte on, of four bytes alike
  // `header`: where libmpg123 takes a frame to end.
  let first_alike = |bytes: &[u8], header: [u8; 4]| {
    (5..bytes.len().saturating_sub(3)).find(|&at| alike(&bytes[at..at + 4], header))
  };
  // Frames of silence, each of the header `header` and `len` bytes.
  let silent = |header: [u8; 4], len: usize, count: usize| -> Vec<Vec<u8>> {
    let mut frame = vec![0; len];
    frame[..4].copy_from_slice(&header);
    vec![frame; count]
  };
  // MPEG-1 layer III, free format, 44.1 kHz: of one channel, of two.
  let mono = [0xFF, 0xFB, 0x00, 0xC0];
  let stereo = [0xFF, 0xFB, 0x00, 0x00];
  // The review's four frames of 400 bytes, the first holding `planted`
  // at `at`.
  let planted = |at: usize, planted: [u8; 4]| -> Vec<Vec<u8>> {
    let mut frames = silent(stereo, 400, 4);
    frames[0][at..at + 4].copy_from_slice(&planted);
    frames
  };
  let crc_flipped = (u32::from_be_bytes(stereo) ^ 1 << 16).to_be_bytes();
  // The review's layer II stream: a first frame of eight bytes, padded,
  // then seven of seven.
  let tiny = |tail: [u8; 3]| -> Vec<Vec<u8>> {
    let mut frames = vec![vec![0xFF, 0xFD, 0x02, 0xC0, 0x00]];
    frames[0].extend_from_slice(&tail);
    frames.extend(vec![vec![0xFF, 0xFD, 0x00, 0xC0, 0, 0, 0]; 7]);
    frames
  };
  // The review's layer I streams: frames of silence of two channels, 216
  // bytes, or 220 padded.
  let layer_one = |padded: [bool; 8]| -> Vec<Vec<u8>> {
    padded
      .iter()
      .map(|&padded| {
        let mut frame = vec![0; 216 + 4 * padded as usize];
        frame[..4].copy_from_slice(&[0xFF, 0xFF, (padded as u8) << 1, 0x00]);
        frame
      })
      .collect()
  };
  let (unpadded, padded) = (false, true);
  // The 177-byte frames whose Xing frame ends as the header opens.
  let mut least = silent(mono, 177, 8);
  least[7][176] = 0x07;
  let named = Encoder::new(b"E80001466").unwrap();
  // The lone frame of 1000 bytes, its header again at 600.
  let mut lone = silent(stereo, 1000, 1);
  lone[0][600..604].copy_from_slice(&stereo);

  // Where the streams read as the header, as the cases take them — before
  // any case is judged, so that a stream that reads otherwise fails here,
  // and no case tests a window other than its name's.
  assert!(alike(&crc_flipped, stereo));
  let across = tiny([0xFF, 0xFC, 0x00]).concat();
  assert_eq!(first_alike(&across, [0xFF, 0xFD, 0x02, 0xC0]), Some(5));
  assert_eq!(first_alike(&lone[0], stereo), Some(600));
  // The Xing frame is of the frames' 177 bytes, and the first four bytes
  // libmpg123 finds alike its header, which is the frames', are its last
  // three and the first frame's first.
  let options = Options::new(Layer::III).with_encoder(named);
  let (stream, _) = write(&options, least.iter().map(Vec::as_slice), |_| {});
  assert_eq!(stream.len(), 177 * 9);
  assert_eq!(stream[..4], mono);
  assert_eq!(first_alike(&stream, mono), Some(174));

  let (seekable, unseekable) = (Sink::Seekable, Sink::Unseekable);
  let (tagged, untagged) = (true, false);
  #[rustfmt::skip]
  let cases = [
    ("3460 bytes", Layer::III, silent(mono, 3460, 8), unseekable, Encoder::NONE, untagged, Read::Right),
    ("3460 bytes", Layer::III, silent(mono, 3460, 8), seekable, Encoder::NONE, untagged, Read::Right),
    ("3461 bytes", Layer::III, silent(mono, 3461, 8), unseekable, Encoder::NONE, untagged, Read::Offsets),
    ("3461 bytes", Layer::III, silent(mono, 3461, 8), seekable, Encoder::NONE, untagged, Read::Offsets),
    ("no header within", Layer::III, silent(stereo, 400, 4), unseekable, Encoder::NONE, untagged, Read::Right),
    ("the header at 4", Layer::III, planted(4, stereo), unseekable, Encoder::NONE, untagged, Read::Right),
    ("the header at 5", Layer::III, planted(5, stereo), unseekable, Encoder::NONE, untagged, Read::Offsets),
    ("the header at 100", Layer::III, planted(100, stereo), unseekable, Encoder::NONE, untagged, Read::Offsets),
    ("the header at 100, its CRC bit flipped", Layer::III, planted(100, crc_flipped), unseekable, Encoder::NONE, untagged, Read::Offsets),
    ("the header at 4", Layer::III, planted(4, stereo), seekable, Encoder::NONE, untagged, Read::Right),
    ("the header at 5", Layer::III, planted(5, stereo), seekable, Encoder::NONE, untagged, Read::Right),
    ("the header at 100", Layer::III, planted(100, stereo), seekable, Encoder::NONE, untagged, Read::Right),
    ("the header at 100, its CRC bit flipped", Layer::III, planted(100, crc_flipped), seekable, Encoder::NONE, untagged, Read::Right),
    ("layer II, the header across", Layer::II, tiny([0xFF, 0xFC, 0x00]), unseekable, Encoder::NONE, untagged, Read::Offsets),
    ("layer II, zeros across", Layer::II, tiny([0; 3]), unseekable, Encoder::NONE, untagged, Read::Right),
    ("layer I, the first unpadded, the rest padded", Layer::I, layer_one([unpadded, padded, padded, padded, padded, padded, padded, padded]), unseekable, Encoder::NONE, untagged, Read::Fresh),
    ("layer I, padded by turns", Layer::I, layer_one([unpadded, padded, unpadded, padded, unpadded, padded, unpadded, padded]), unseekable, Encoder::NONE, untagged, Read::Fresh),
    ("layer I, unpadded", Layer::I, layer_one([unpadded; 8]), unseekable, Encoder::NONE, untagged, Read::Right),
    ("layer I, padded", Layer::I, layer_one([padded; 8]), unseekable, Encoder::NONE, untagged, Read::Right),
    ("177 bytes, the header across the Xing frame", Layer::III, least.clone(), seekable, named, untagged, Read::Offsets),
    ("177 bytes, no encoder string", Layer::III, least.clone(), seekable, Encoder::NONE, untagged, Read::Right),
    ("177 bytes, no Xing frame", Layer::III, least.clone(), unseekable, named, untagged, Read::Right),
    ("a lone frame, its header at 600, an ID3v1 tag after", Layer::III, lone.clone(), unseekable, Encoder::NONE, tagged, Read::End),
  ];
  for (name, layer, frames, sink, encoder, tag, shown) in &cases {
    let what = format!("{name}, {sink:?}");
    let reported = *shown != Read::Right;
    let mut options = Options::new(*layer).with_sink(*sink).with_encoder(*encoder);
    if *tag {
      options = options.with_id3v1(Id3v1::new().with_title("Title"));
    }
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    // The frames as given, after the Xing frame where there is one, and
    // before the ID3v1 tag where there is one.
    let audio: Vec<u8> = frames.concat();
    let tag_len = if *tag { 128 } else { 0 };
    let before_tag = &stream[..stream.len() - tag_len];
    assert!(before_tag.ends_with(&audio), "{what}");
    let xing = before_tag.len() - audio.len();
    let offsets: Vec<u64> = frames
      .iter()
      .scan(xing, |at, frame| {
        let offset = *at;
        *at += frame.len();
        Some(offset as u64)
      })
      .collect();
    assert_eq!(
      finished.report().uncarried().contains(&Uncarried::Unsynced),
      reported,
      "{what}: {:?}",
      finished.report()
    );
    let file = corpus.put("e8.mp3", &stream);
    let read = corpus.mpg123_frames(&file);
    let decoded = corpus.mpg123_decoded(&file);
    // Read right by all three: each frame at its offset, of the first
    // frame's decoder (`mpg123_read_right`), and decoding to the track's
    // end — which alone shows the lone frame before the ID3v1 tag read
    // wrong, as the fresh decoder alone shows the layer I streams.
    let right = support::mpg123_read_right(&read, &offsets) && decoded.end == support::MPG123_DONE;
    assert_eq!(right, !reported, "{what}: {read:?}, {decoded:?}");
    // The first of the three to show it, each the only one of a case.
    let first_shown = if !read
      .iter()
      .map(|frame| frame.at)
      .eq(offsets.iter().copied())
    {
      Read::Offsets
    } else if read.iter().skip(1).any(|frame| frame.fresh) {
      Read::Fresh
    } else if decoded.end != support::MPG123_DONE {
      Read::End
    } else {
      Read::Right
    };
    assert_eq!(first_shown, *shown, "{what}: {read:?}, {decoded:?}");
  }
}

/// A free format layer I frame of one channel, MPEG-1 at 44.1 kHz: 104
/// four-byte slots, and a slot more where `padded`. Its first subband
/// alone coded, of four-bit samples; or, `full`, 31 of them — three of
/// nine-bit samples and 28 of eight — whose audio runs to 3326 of the
/// 3328 bits after a padded frame's header (4 × 32 for the allocation,
/// 6 × 31 for the scalefactors, 12 × (3 × 9 + 28 × 8) for the samples).
/// The samples told apart by `seed`, and none all ones.
fn layer_one(seed: u32, padded: bool, full: bool) -> Vec<u8> {
  let mut frame = vec![0u8; 416 + 4 * padded as usize];
  frame[..4].copy_from_slice(&[0xFF, 0xFF, (padded as u8) << 1, 0xC0]);
  let widths: [u32; 32] = core::array::from_fn(|subband| match (full, subband) {
    (true, 0..3) => 9,
    (true, 3..31) => 8,
    (false, 0) => 4,
    _ => 0,
  });
  let mut at = 32;
  let mut put = |value: u32, width: u32| {
    for bit in (0..width).rev() {
      if value >> bit & 1 == 1 {
        frame[at / 8] |= 0x80 >> (at % 8);
      }
      at += 1;
    }
  };
  for &width in &widths {
    put(width.saturating_sub(1), 4);
  }
  for &width in &widths {
    if width != 0 {
      put(10, 6);
    }
  }
  for period in 0..12u32 {
    for (subband, &width) in (0u32..).zip(&widths) {
      if width != 0 {
        put(
          (seed * 7 + period * 5 + subband * 3) % ((1 << width) - 1),
          width,
        );
      }
    }
  }
  frame
}

/// **E9 — where libmpg123 takes a free format stream's last frame short,
/// it reads every frame where it was written, of the first's decoder, to
/// the track's end, and the report names the stream all the same.** It
/// takes a frame short where it counts a layer I frame's padding a byte
/// and not the slot's four — a padded last frame after an unpadded
/// first, three bytes short (`parse.c` 847, 864) — and where a lone
/// frame, of no Xing frame before it, holds four bytes alike its header:
/// to those bytes, which it then finds no frame at before the stream
/// ends. It decodes the frame of the bytes it took (`mpg123_info2`'s
/// frame size, [`support::Mpg123Frame::len`]): where the frame's audio
/// runs into the rest, it runs out of bits, and fills the frame's last
/// samples with zeros (`NEED_BITS`, `layer1.c` 37–43; `decode_the_frame`,
/// `libmpg123.c`), so they are other samples than the frame's. Of a frame
/// whose audio ends before the bytes it leaves, as a frame of silence's
/// does, they are the frame's own, and the length after `mpg123_scan` and
/// after decoding is the samples written: there the report names more
/// than the samples and the scanned length need. Before any scan,
/// libmpg123 states a length it guesses by the file's size and the bytes
/// it took (`mpg123_length64`), which of a lone layer I or II frame — no
/// Info frame, and no [`Uncarried::FrameCount`] — only this report names:
/// of the lone layer II frame below, 1974 samples, of 1152 written, as
/// [`Uncarried::Unsynced`] quotes it. Each judged by libmpg123's API — a
/// frame at a time, gapless decoding off, and the length at open, after
/// a scan and after decoding — beside the same last frame taken whole:
/// after a padded first, after a Xing frame, or after a frame of its own
/// length.
///
/// - layer I, frames of silence, the last padded: three bytes short, the
///   samples the same;
/// - layer I, a last frame whose audio runs to its last two bits: three
///   bytes short, its last samples zeros, and the first frame's samples
///   the same;
/// - a lone layer III frame of silence, its header again at 600: 600
///   bytes, the samples the same;
/// - a lone layer II frame of silence of 1200 bytes, its header again at
///   700: 700 bytes, the samples the same, and a length at open of 1974
///   samples.
#[test]
#[ignore = "requires mpg123-tags"]
fn e9_a_last_frame_libmpg123_takes_short_is_reported() {
  let corpus = Corpus::new();
  let silent = |header: [u8; 4], len: usize| {
    let mut frame = vec![0; len];
    frame[..4].copy_from_slice(&header);
    frame
  };
  let silent_one = |padded: bool| {
    silent(
      [0xFF, 0xFF, (padded as u8) << 1, 0xC0],
      216 + 4 * padded as usize,
    )
  };
  let stereo = [0xFF, 0xFB, 0x00, 0x00];
  let mut lone = silent(stereo, 1000);
  lone[600..604].copy_from_slice(&stereo);
  let two = [0xFF, 0xFD, 0x00, 0x00];
  let mut lone_two = silent(two, 1200);
  lone_two[700..704].copy_from_slice(&two);
  // The length libmpg123 states of the lone layer II frame at open: the
  // file's 1200 bytes by the 700 it took, of 1152 samples a frame.
  let guessed = 1200 * 1152 / 700;
  assert_eq!(guessed, 1974);
  // As the docs quote it: the report's, a line of comment broken
  // anywhere, and the README's.
  for docs in [
    include_str!("../src/report.rs"),
    include_str!("../README.md"),
  ] {
    let words: Vec<&str> = docs
      .split_whitespace()
      .filter(|word| *word != "///")
      .collect();
    assert!(words.join(" ").contains("1974 samples, of 1152 written"));
  }
  // Each case: its last frame taken short, and taken whole; the bytes
  // libmpg123 takes the last; whether the samples of the two are the
  // same; and the length it states at open of the one taken short, where
  // it is the report's alone to name.
  let (unseekable, seekable) = (Sink::Unseekable, Sink::Seekable);
  #[rustfmt::skip]
  let cases = [
    (
      "layer I of silence, the last padded",
      Layer::I, (vec![silent_one(false), silent_one(true)], unseekable),
      (vec![silent_one(true), silent_one(true)], unseekable), 217, true, None,
    ),
    (
      "layer I, the last padded, its audio to its last bits",
      Layer::I, (vec![layer_one(1, false, false), layer_one(2, true, true)], unseekable),
      (vec![layer_one(1, true, false), layer_one(2, true, true)], unseekable), 417, false, None,
    ),
    (
      "a lone frame of silence, its header at 600",
      Layer::III, (vec![lone.clone()], unseekable),
      (vec![lone.clone()], seekable), 600, true, None,
    ),
    (
      "a lone layer II frame of silence, its header at 700",
      Layer::II, (vec![lone_two.clone()], seekable),
      (vec![silent(two, 1200), lone_two.clone()], seekable), 700, true, Some(guessed),
    ),
  ];
  for (name, layer, short, whole, taken, same, opened) in &cases {
    let mut heard = Vec::new();
    for ((frames, sink), cut) in [(short, true), (whole, false)] {
      let what = format!("{name}, {}", if cut { "short" } else { "whole" });
      let options = Options::new(*layer).with_sink(*sink);
      let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
      let audio: Vec<u8> = frames.concat();
      assert!(stream.ends_with(&audio), "{what}");
      assert_eq!(
        finished.report().uncarried().contains(&Uncarried::Unsynced),
        cut,
        "{what}: {:?}",
        finished.report()
      );
      let lens: Vec<u64> = frames.iter().map(|frame| frame.len() as u64).collect();
      let offsets: Vec<u64> = lens
        .iter()
        .scan((stream.len() - audio.len()) as u64, |at, len| {
          let offset = *at;
          *at += len;
          Some(offset)
        })
        .collect();
      let file = corpus.put("e9.mp3", &stream);
      let read = corpus.mpg123_frames(&file);
      let decoded = corpus.mpg123_decoded(&file);
      // Read right, as law E8 judges it: either way.
      assert!(
        support::mpg123_read_right(&read, &offsets) && decoded.end == support::MPG123_DONE,
        "{what}: {read:?}, {decoded:?}"
      );
      // Each frame taken whole, but the last taken short.
      let mut want = lens.clone();
      if cut {
        *want.last_mut().unwrap() = *taken;
      }
      let took: Vec<u64> = read.iter().map(|frame| frame.len).collect();
      assert_eq!(took, want, "{what}");
      // The length after a scan and after decoding: the samples decoded
      // — of the one taken short, the samples written, of no Xing frame
      // to trim a decoder's delay by.
      let channels = if frames[0][3] >> 6 == 3 { 1 } else { 2 };
      let samples = (decoded.pcm / (2 * channels)) as i64;
      let length = decoded.length;
      assert_eq!(
        (length.scanned, length.decoded),
        (Some(samples), samples),
        "{what}: {length:?}"
      );
      if cut {
        let spf = if *layer == Layer::I { 384 } else { 1152 };
        assert_eq!(samples, (frames.len() * spf) as i64, "{what}");
        if let Some(opened) = opened {
          assert_eq!(length.opened, *opened, "{what}: {length:?}");
        }
      }
      heard.push(support::mpg123_audio(&read));
    }
    // The last frame's samples, of the same count either way, the same
    // or not; and those of the frames before it the same.
    let (short, whole) = (&heard[0], &heard[1]);
    let (last, whole_last) = (short.last().unwrap(), whole.last().unwrap());
    assert_eq!(last.bytes, whole_last.bytes, "{name}");
    assert_eq!(last == whole_last, *same, "{name}");
    let before_last = short.len() - 1;
    assert!(short[..before_last] == whole[..before_last], "{name}");
  }
}
