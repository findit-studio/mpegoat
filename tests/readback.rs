//! The laws of what readers make of a file, against what the caller
//! offered: FFmpeg and mpg123 decode the samples, the duration and the
//! gain the writer was given, and FFmpeg reads the text and the pictures
//! of its tags — or the writer refused it by name, or its report names
//! the difference.
//!
//! Every law here writes real encoder frames — libmp3lame's and FFmpeg's
//! own layer II encoder's, through the `ffmpeg` CLI at run time — and
//! reads the file back with the `ffmpeg`, `ffprobe` and `mpg123` CLIs.
//! The CLIs may not be installed, so every law here is `#[ignore]`d: it
//! is counted as ignored where it is not asked for, and where it is asked
//! for (`cargo test -- --include-ignored`) it runs or fails. The laws were
//! written against FFmpeg 9.0.1 and mpg123 1.34.1, which CI builds
//! (`ci/tools.sh`).

// The CLIs cannot be run under Miri.
#![cfg(not(miri))]

mod support;

use std::path::Path;

use mpegoat::{
  Encoder, FrameHeader, FrameId, FrameRefusal, Gain, Gapless, Id3v1, Id3v1Field, Id3v2,
  Id3v2Refusal, Layer, OpenError, Options, Originator, Picture, PictureType, Place, ReplayGain,
  Sink, TextFrame, Uncarried, Writer,
};
use serde_json::Value;
use support::{Corpus, Parsed, SOURCES, write};

/// The samples of each channel FFmpeg decodes `file` to.
fn ffmpeg_hears(corpus: &Corpus, file: &Path, channels: u8) -> i64 {
  (corpus.decode(file).len() / (2 * channels as usize)) as i64
}

/// The samples of each channel mpg123 decodes `file` to.
fn mpg123_hears(corpus: &Corpus, file: &Path, channels: u8) -> i64 {
  (corpus.mpg123(&[], file).len() / (2 * channels as usize)) as i64
}

/// The libmp3lame frames of the first source: MPEG-1, two channels,
/// 128 kbit/s, 44.1 kHz — the frames FFmpeg's own muxer wrote, its Xing
/// frame left out.
fn lame_frames(corpus: &Corpus) -> Vec<Vec<u8>> {
  let reference = corpus.reference(&SOURCES[0], "frames.mp3", &[]);
  Parsed::read(&reference)
    .audio()
    .iter()
    .map(|frame| frame.to_vec())
    .collect()
}

/// **B1 — FFmpeg's own layer II frames the standard forbids are refused by
/// name, and those it allows read back whole.** FFmpeg's `mp2` encoder
/// codes two channels at 32 kbit/s, a rate ISO/IEC 11172-3 allows MPEG-1
/// layer II in one channel alone (2.4.2.3): each such frame is refused,
/// naming the rate and the mode, and the writer stays empty. One channel
/// at that rate is taken, written as FFmpeg wrote it, and FFmpeg and
/// mpg123 decode it to the samples FFmpeg's own file decodes to.
#[test]
#[ignore = "requires the ffmpeg, ffprobe and mpg123 CLIs"]
fn b1_layer_two_frames_the_standard_forbids_are_refused() {
  let corpus = Corpus::new();
  for (channels, allowed) in [(2u8, false), (1, true)] {
    let name = format!("mp2-{channels}.mp2");
    corpus.ffmpeg(&[
      "-f",
      "lavfi",
      "-i",
      "sine=frequency=440:sample_rate=44100:duration=1",
      "-ac",
      &channels.to_string(),
      "-c:a",
      "mp2",
      "-b:a",
      "32k",
      "-f",
      "mp2",
      &name,
    ]);
    let made = std::fs::read(corpus.path(&name)).expect("FFmpeg's file");
    let parsed = Parsed::read(&made);
    assert!(parsed.frames.len() > 30, "{} frames", parsed.frames.len());
    let (mut writer, _) = Writer::open(&Options::new(Layer::II)).unwrap();
    let mut stream = Vec::new();
    for frame in &parsed.frames {
      let header = FrameHeader::parse(*frame.first_chunk().unwrap()).unwrap();
      assert_eq!(header.bit_rate(), Some(32_000));
      assert_eq!(header.mode_allowed(), allowed);
      match writer.frame(frame) {
        Ok(yielded) => {
          assert!(allowed, "{channels} channels: a frame was taken");
          for slice in yielded.slices() {
            stream.extend_from_slice(slice);
          }
        }
        Err(refusal) => {
          assert!(!allowed, "{channels} channels: {refusal}");
          assert_eq!(
            refusal,
            FrameRefusal::Mode {
              bit_rate: 32_000,
              mode: header.channel_mode()
            }
          );
          assert_eq!((writer.frames(), writer.len()), (0, 0));
        }
      }
    }
    let finished = writer.finish();
    if allowed {
      assert!(stream == made, "the frames as FFmpeg wrote them");
      assert!(finished.report().is_empty(), "{:?}", finished.report());
      let ours = corpus.put("ours.mp2", &stream);
      let theirs = corpus.path(&name);
      let heard = ffmpeg_hears(&corpus, &ours, channels);
      assert_eq!(heard, ffmpeg_hears(&corpus, &theirs, channels));
      assert_eq!(mpg123_hears(&corpus, &ours, channels), heard);
      assert!(heard >= 44_100, "{heard} samples");
    } else {
      assert_eq!(finished.frames(), 0);
    }
  }
}

/// **B2 — the trim FFmpeg and mpg123 make is the one stated, or the report
/// names why not.** On libmp3lame's own frames, beside an encoder string
/// both readers take the trim under, for each delay and padding — at the
/// edges of the stream's length and of the decoder's delay — the samples
/// both readers decode are the frames' samples less the delay and the
/// padding; but where `finish` reports the delay and padding as past the
/// stream (written as zeros: the decoder's delay alone is trimmed), or a
/// padding below the decoder's delay (the 529 − padding samples still in
/// the decoder are not heard), and where the padding is zero, which
/// states no end: the decoder's own 529 samples are then trimmed from the
/// start, and nothing from the end.
#[test]
#[ignore = "requires the ffmpeg, ffprobe and mpg123 CLIs"]
fn b2_the_trim_readers_make_is_the_one_stated_or_reported() {
  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  let options = Options::new(Layer::III).with_encoder(Encoder::LAVF);
  for (count, delay, padding) in [
    (20usize, 576u32, 1105u32),
    (20, 4095, 4095),
    (20, 0, 529),
    (20, 0, 528),
    (20, 0, 1),
    (20, 100, 0),
    (2, 1000, 1000),
    (2, 1152, 1152),
    (2, 1153, 1152),
    (2, 4095, 4095),
  ] {
    let what = format!("{count} frames, a delay of {delay} and a padding of {padding}");
    let gapless = Gapless::new(delay, padding).unwrap();
    let (stream, finished) = write(
      &options,
      frames[..count].iter().map(Vec::as_slice),
      |writer| writer.set_gapless(gapless),
    );
    let total = count as i64 * 1152;
    let stated = total - delay as i64 - padding as i64;
    let past = Uncarried::GaplessPastStream {
      delay: delay as u16,
      padding: padding as u16,
      samples: total as u64,
    };
    let short = Uncarried::PaddingBelowDecoderDelay {
      padding: padding as u16,
    };
    let expected = match finished.report().uncarried() {
      [] if padding == 0 => total - delay as i64 - 529,
      [] => stated,
      [line] if *line == past => {
        assert!(stated < 0, "{what}");
        total - 529
      }
      [line] if *line == short => {
        assert!((1..529).contains(&padding), "{what}");
        stated - (529 - padding as i64)
      }
      other => panic!("{what}: {other:?}"),
    };
    let file = corpus.put("trim.mp3", &stream);
    assert_eq!(ffmpeg_hears(&corpus, &file, 2), expected, "{what}: FFmpeg");
    assert_eq!(mpg123_hears(&corpus, &file, 2), expected, "{what}: mpg123");
  }
}

/// The value FFprobe printed for `key` of a packet's skip samples.
fn skip_samples(packet: &Value, key: &str) -> u32 {
  packet["side_data_list"]
    .as_array()
    .expect("side data")
    .iter()
    .find(|data| data["side_data_type"] == "Skip Samples")
    .and_then(|data| data[key].as_u64())
    .unwrap_or_else(|| panic!("no {key}: {packet}")) as u32
}

/// **B3 — the last packet's discard, stated after the first packet's skip,
/// is the trim both readers make.** libmp3lame codes 22 204 samples into
/// packets whose first states the samples to skip and whose last the
/// samples to discard, as Matroska keeps them. Handed in as a muxer is
/// handed them — the first packet's skip stated as soon as it is known,
/// with no discard yet, and the delay and padding stated again with the
/// last packet's discard before `finish` — the frames decode in FFmpeg
/// and in mpg123 to the 22 204 samples, no more and no fewer. A writer
/// that kept the first statement would trim 883 samples too few.
#[test]
#[ignore = "requires the ffmpeg, ffprobe and mpg123 CLIs"]
fn b3_the_last_packets_discard_is_the_trim_readers_make() {
  let corpus = Corpus::new();
  corpus.ffmpeg(&[
    "-f",
    "lavfi",
    "-i",
    "sine=frequency=440:sample_rate=44100:duration=0.5035",
    "-c:a",
    "libmp3lame",
    "-ac",
    "2",
    "-b:a",
    "128k",
    "packets.mka",
  ]);
  let probed = corpus.probe(
    &[
      "-select_streams",
      "a:0",
      "-show_packets",
      "-show_entries",
      "packet=pts:packet_side_data",
    ],
    &corpus.path("packets.mka"),
  );
  let packets = probed["packets"].as_array().expect("packets");
  let skip = skip_samples(&packets[0], "skip_samples");
  let discard = skip_samples(packets.last().unwrap(), "discard_padding");
  assert_eq!((skip, discard), (1105, 883));
  // The packets' frames, as FFmpeg's raw MP3 holds them: no tag, no Xing
  // frame.
  corpus.ffmpeg(&[
    "-i",
    "packets.mka",
    "-c:a",
    "copy",
    "-write_xing",
    "0",
    "-id3v2_version",
    "0",
    "-f",
    "mp3",
    "packets.mp3",
  ]);
  let raw = std::fs::read(corpus.path("packets.mp3")).expect("the frames");
  let parsed = Parsed::read(&raw);
  assert_eq!(parsed.frames.len(), packets.len());
  assert!(parsed.id3v2.is_empty() && parsed.xing().is_none());

  let options = Options::new(Layer::III).with_encoder(Encoder::LAVF);
  let (mut writer, head) = Writer::open(&options).unwrap();
  assert!(head.is_empty());
  let mut stream = Vec::new();
  for (index, frame) in parsed.frames.iter().enumerate() {
    for slice in writer.frame(frame).expect("a frame").slices() {
      stream.extend_from_slice(slice);
    }
    if index == 0 {
      writer.set_gapless(Gapless::from_skip_samples(skip, 0).unwrap());
    }
  }
  writer.set_gapless(Gapless::from_skip_samples(skip, discard).unwrap());
  let finished = writer.finish();
  assert!(finished.report().is_empty(), "{:?}", finished.report());
  let patch = finished.patch().expect("a patch");
  let at = patch.offset() as usize;
  stream[at..at + patch.bytes().len()].copy_from_slice(patch.bytes());

  let file = corpus.put("trimmed.mp3", &stream);
  let samples = packets.len() as i64 * 1152 - skip as i64 - discard as i64;
  assert_eq!(samples, 22_204);
  assert_eq!(ffmpeg_hears(&corpus, &file, 2), samples, "FFmpeg");
  assert_eq!(mpg123_hears(&corpus, &file, 2), samples, "mpg123");
}

/// **B4 — a replay gain mpg123 will not apply is reported, and one it will
/// is applied.** The same frames with a track gain of −6 dB: beside no
/// encoder string — the options' default — mpg123 reads no LAME
/// extension, and decodes the same samples with the gain asked for
/// (`--rva-mix`) as without; so with a gain of no originator beside any
/// string. Each is reported, by name. Beside a string, with an
/// originator, the gain is applied: the samples differ, and nothing is
/// reported. FFmpeg reads and applies the gain in every case.
#[test]
#[ignore = "requires the ffmpeg, ffprobe and mpg123 CLIs"]
fn b4_a_gain_mpg123_will_not_apply_is_reported() {
  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  let gain = Gain::from_tenths(-60).unwrap();
  let lame = Encoder::new(b"LAME3.100").unwrap();
  for (encoder, originator, applied) in [
    (Encoder::NONE, Originator::Automatic, false),
    (Encoder::NONE, Originator::Artist, false),
    (Encoder::LAVF, Originator::Unset, false),
    (Encoder::LAVF, Originator::Automatic, true),
    (lame, Originator::User, true),
  ] {
    let what = format!("{encoder:?}, {originator:?}");
    let options = Options::new(Layer::III).with_encoder(encoder);
    let stated = ReplayGain::new()
      .with_peak(1 << 22)
      .with_track(gain.with_originator(originator));
    let (stream, finished) = write(&options, frames[..40].iter().map(Vec::as_slice), |writer| {
      writer.set_replay_gain(stated)
    });
    let reported = finished
      .report()
      .uncarried()
      .contains(&Uncarried::ReplayGainUnheeded);
    assert_eq!(reported, !applied, "{what}: {:?}", finished.report());
    let file = corpus.put("gain.mp3", &stream);
    let plain = corpus.mpg123(&[], &file);
    let mixed = corpus.mpg123(&["--rva-mix"], &file);
    assert!(!plain.is_empty(), "{what}");
    assert_eq!(plain != mixed, applied, "{what}: mpg123");

    // FFmpeg applies the gain where it is asked to (the `volume` filter's
    // `replaygain`), whatever the encoder string and the originator.
    let path = file.to_str().unwrap();
    let applied_by_ffmpeg = corpus.ffmpeg(&[
      "-i",
      path,
      "-af",
      "volume=replaygain=track",
      "-f",
      "s16le",
      "-",
    ]);
    assert!(applied_by_ffmpeg != corpus.decode(&file), "{what}: FFmpeg");
  }
}

/// **B5 — a file FFmpeg will not open is reported.** One genuine frame and
/// two, into a sink that seeks and one that does not: FFprobe opens the
/// file exactly where it holds two frames or more, and `finish` reports
/// the stream as short exactly where it does not; mpg123 decodes the one
/// frame behind a Xing frame and nothing of it without, and both frames
/// either way. A tag and no frame is a file FFprobe opens no more than
/// one frame, and is reported the same; no tag and no frame is no byte,
/// and nothing to report.
#[test]
#[ignore = "requires the ffmpeg, ffprobe and mpg123 CLIs"]
fn b5_a_file_ffmpeg_will_not_open_is_reported() {
  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  for sink in [Sink::Seekable, Sink::Unseekable] {
    for count in [1usize, 2] {
      let what = format!("{count} frames, {sink:?}");
      let options = Options::new(Layer::III).with_sink(sink);
      let (stream, finished) = write(&options, frames[..count].iter().map(Vec::as_slice), |_| {});
      let short = finished
        .report()
        .uncarried()
        .contains(&Uncarried::ShortStream {
          frames: count as u64,
        });
      let file = corpus.put("short.mp3", &stream);
      let opens = corpus.opens(&file);
      assert_eq!(opens.is_ok(), count >= 2, "{what}: {opens:?}");
      assert_eq!(short, count < 2, "{what}: {:?}", finished.report());
      let heard = mpg123_hears(&corpus, &file, 2);
      let decoded = count >= 2 || sink == Sink::Seekable;
      assert_eq!(heard > 0, decoded, "{what}: mpg123 decodes {heard}");
    }
  }
  let text = [TextFrame::new(FrameId::TIT2, "B5")];
  let tagged = Options::new(Layer::III).with_id3v2(Id3v2::new().with_text(&text));
  let (stream, finished) = write(&tagged, [], |_| {});
  assert_eq!(
    finished.report().uncarried(),
    [Uncarried::ShortStream { frames: 0 }]
  );
  assert!(corpus.opens(&corpus.put("tag.mp3", &stream)).is_err());
  let (stream, finished) = write(&Options::new(Layer::III), [], |_| {});
  assert!(stream.is_empty() && finished.report().is_empty());
}

/// The tags FFprobe reads of `file`.
fn tags(corpus: &Corpus, file: &Path) -> Value {
  corpus.probe(&["-show_format"], file)["format"]["tags"].clone()
}

/// **B6 — the text FFmpeg reads of the tags is the text given, or the
/// report names it.** Over libmp3lame's frames, a version 2.4 tag of a
/// title of no character, a list of two artists, a genre that opens with
/// a number and two musicians' pairs: FFprobe reads no title, the first
/// artist, ID3v1's genre 80 for `80s Pop` and the first value of the
/// pairs — and the report names the first of each kind, while an album,
/// a `TXXX` of an empty value and the genres `17` and `Electronic` read
/// as given, and are not named. An ID3v1 tag alone, of `Déjà vu`, a
/// field that ends in spaces, `ÿ` and a year of spaces: FFprobe reads
/// each otherwise, and the report names each by its field, the ASCII
/// comment read as given and not named. Beside an ID3v2 tag that gives
/// FFmpeg text, FFmpeg reads no ID3v1 field, and none is named; beside
/// one that gives it none — a title of no character, which it drops — it
/// reads the ID3v1 tag, and each field is named as when alone.
#[test]
#[ignore = "requires the ffmpeg and ffprobe CLIs"]
fn b6_the_text_ffmpeg_reads_is_the_text_given_or_reported() {
  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  let artists = ["Alice", "Bob"];
  let musicians = ["piano", "Alice", "drums", "Bob"];
  let text = [
    TextFrame::new(FrameId::TIT2, ""),
    TextFrame::list(FrameId::TPE1, &artists),
    TextFrame::new(FrameId::TCON, "80s Pop"),
    TextFrame::new(FrameId::TALB, "Laws"),
    TextFrame::user("mood", ""),
    TextFrame::list(FrameId::new(*b"TMCL"), &musicians),
  ];
  let options = Options::new(Layer::III).with_id3v2(Id3v2::new().with_text(&text));
  let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  let read = tags(&corpus, &corpus.put("v2.mp3", &stream));
  assert_eq!(read["title"], Value::Null);
  assert_eq!(read["artist"], "Alice");
  assert_eq!(read["genre"], "Folk");
  assert_eq!(read["TMCL"], "piano");
  assert_eq!(read["album"], "Laws");
  assert_eq!(read["mood"], "");
  assert_eq!(
    finished.report().uncarried(),
    [
      Uncarried::Id3v2EmptyText { at: Place::Text(0) },
      Uncarried::Id3v2ValuesUnread { at: Place::Text(1) },
      Uncarried::Id3v2GenreRenamed { at: Place::Text(2) },
    ]
  );
  // A number alone is the format's way to name ID3v1's genre, and read
  // so; a name, as it is.
  for (genre, as_read) in [
    ("17", "Rock"),
    ("(17)", "Rock"),
    ("Electronic", "Electronic"),
  ] {
    let text = [TextFrame::new(FrameId::TCON, genre)];
    let options = Options::new(Layer::III).with_id3v2(Id3v2::new().with_text(&text));
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let read = tags(&corpus, &corpus.put("genre.mp3", &stream));
    assert_eq!(read["genre"], as_read, "{genre}");
    assert!(
      finished.report().is_empty(),
      "{genre}: {:?}",
      finished.report()
    );
  }

  // ID3v1 alone: each field read as given, or named.
  let v1 = Id3v1::new()
    .with_title("Déjà vu")
    .with_artist("hello  ")
    .with_album("ÿ")
    .with_year("    ")
    .with_comment("two words");
  let (stream, finished) = write(
    &Options::new(Layer::III).with_id3v1(v1),
    frames.iter().map(Vec::as_slice),
    |_| {},
  );
  let read = tags(&corpus, &corpus.put("v1.mp3", &stream));
  let misread = |read: &Value, report: &[Uncarried]| {
    for (field, key, given) in [
      (Id3v1Field::Title, "title", "Déjà vu"),
      (Id3v1Field::Artist, "artist", "hello  "),
      (Id3v1Field::Album, "album", "ÿ"),
      (Id3v1Field::Year, "date", "    "),
      (Id3v1Field::Comment, "comment", "two words"),
    ] {
      let named = report.contains(&Uncarried::Id3v1Misread { field });
      assert_eq!(
        read[key].as_str() != Some(given),
        named,
        "{key}: FFmpeg reads {}",
        read[key]
      );
    }
  };
  misread(&read, finished.report().uncarried());
  assert_eq!(finished.report().uncarried().len(), 4);

  // Beside an ID3v2 tag of text, FFmpeg reads no ID3v1 field: none named.
  let title = [TextFrame::new(FrameId::TIT2, "B6")];
  let options = Options::new(Layer::III)
    .with_id3v2(Id3v2::new().with_text(&title))
    .with_id3v1(v1);
  let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  let read = tags(&corpus, &corpus.put("both.mp3", &stream));
  assert_eq!(read["title"], "B6");
  assert_eq!(read["artist"], Value::Null);
  assert!(finished.report().is_empty(), "{:?}", finished.report());

  // Beside an ID3v2 tag that gives FFmpeg no text, it reads the ID3v1
  // tag: each field named as when alone.
  let dropped = [TextFrame::new(FrameId::TIT2, "")];
  let options = Options::new(Layer::III)
    .with_id3v2(Id3v2::new().with_text(&dropped))
    .with_id3v1(v1);
  let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  let read = tags(&corpus, &corpus.put("dropped.mp3", &stream));
  assert_eq!(read["comment"], "two words");
  let report = finished.report().uncarried();
  assert_eq!(report[0], Uncarried::Id3v2EmptyText { at: Place::Text(0) });
  misread(&read, &report[1..]);
  assert_eq!(report.len(), 5);
}

/// **B7 — every picture the format allows reads back, and the ones it
/// does not are refused by name.** Two front covers of their own
/// descriptions and the two file icons, once each: FFprobe reads four
/// attached pictures, each with its description and its type, and the
/// report is empty. (The `id3` crate keeps one picture of a type, so it
/// cannot read the two covers back: FFmpeg's reader can.) Two pictures of
/// one description, or two icons of one type, are refused at open.
#[test]
#[ignore = "requires the ffmpeg and ffprobe CLIs"]
fn b7_every_picture_the_format_allows_reads_back() {
  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  corpus.ffmpeg(&[
    "-f",
    "lavfi",
    "-i",
    "testsrc2=size=32x32:rate=1",
    "-frames:v",
    "1",
    "-c:v",
    "png",
    "icon.png",
  ]);
  let png = std::fs::read(corpus.path("icon.png")).expect("the PNG");
  let picture = |kind, description| {
    Picture::new("image/png", &png)
      .with_kind(kind)
      .with_description(description)
  };
  let pictures = [
    picture(PictureType::FrontCover, "front"),
    picture(PictureType::FrontCover, "front, inside"),
    picture(PictureType::FileIcon, "icon"),
    picture(PictureType::OtherFileIcon, "other icon"),
  ];
  let options = Options::new(Layer::III).with_id3v2(Id3v2::new().with_pictures(&pictures));
  let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  assert!(finished.report().is_empty(), "{:?}", finished.report());
  let probed = corpus.probe(&["-show_streams"], &corpus.put("pictures.mp3", &stream));
  let read: Vec<(String, String)> = probed["streams"]
    .as_array()
    .expect("streams")
    .iter()
    .filter(|stream| stream["disposition"]["attached_pic"] == 1)
    .map(|stream| {
      (
        stream["tags"]["title"]
          .as_str()
          .unwrap_or_default()
          .to_owned(),
        stream["tags"]["comment"]
          .as_str()
          .unwrap_or_default()
          .to_owned(),
      )
    })
    .collect();
  assert_eq!(
    read,
    [
      ("front", "Cover (front)"),
      ("front, inside", "Cover (front)"),
      ("icon", "32x32 pixels 'file icon'"),
      ("other icon", "Other file icon"),
    ]
    .map(|(title, kind)| (title.to_owned(), kind.to_owned()))
  );

  for (pictures, refusal) in [
    (
      [
        picture(PictureType::FrontCover, "front"),
        picture(PictureType::BackCover, "front"),
      ],
      Id3v2Refusal::Repeated {
        at: Place::Picture(1),
        first: Place::Picture(0),
      },
    ),
    (
      [
        picture(PictureType::FileIcon, "one"),
        picture(PictureType::FileIcon, "two"),
      ],
      Id3v2Refusal::Repeated {
        at: Place::Picture(1),
        first: Place::Picture(0),
      },
    ),
  ] {
    let options = Options::new(Layer::III).with_id3v2(Id3v2::new().with_pictures(&pictures));
    assert_eq!(
      Writer::open(&options).map(|_| ()).unwrap_err(),
      OpenError::Id3v2(refusal)
    );
  }
}
