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
  ChannelMode, Chapter, Encoder, FrameHeader, FrameId, FrameRefusal, Gain, Gapless, Id3v1,
  Id3v1Field, Id3v2, Id3v2Refusal, Id3v2Version, Layer, OpenError, Options, Originator, Picture,
  PictureType, Place, ReplayGain, Sink, TextFrame, Uncarried, Version, Writer,
};
use serde_json::Value;
use support::{Corpus, Parsed, SOURCES, header, silent, write};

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

/// The file of 40 libmp3lame frames written with `options` and the replay
/// gain `stated`, as `name`, and its report.
fn gained(
  corpus: &Corpus,
  frames: &[Vec<u8>],
  name: &str,
  options: &Options<'_>,
  stated: ReplayGain,
) -> (std::path::PathBuf, Vec<Uncarried>) {
  let (stream, finished) = write(options, frames[..40].iter().map(Vec::as_slice), |writer| {
    writer.set_replay_gain(stated)
  });
  (
    corpus.put(name, &stream),
    finished.report().uncarried().to_vec(),
  )
}

/// The audio FFmpeg decodes `file` to with the track's replay gain
/// applied — the album's where the file states no track's (the `volume`
/// filter's `replaygain`).
fn ffmpeg_gained(corpus: &Corpus, file: &Path) -> Vec<u8> {
  corpus.ffmpeg(&[
    "-i",
    file.to_str().unwrap(),
    "-af",
    "volume=replaygain=track",
    "-f",
    "s16le",
    "-",
  ])
}

/// **B4 — a replay gain mpg123 will not apply, or applies otherwise than
/// written, is reported, and one it applies as written is not.** The same
/// frames with a gain of −6 dB, the track's or the album's: beside no
/// encoder string — the options' default — mpg123 reads no LAME
/// extension, and decodes the same samples with the gain asked for
/// (`--rva-mix`, `--rva-album`) as without; so with a gain of no
/// originator beside any string — the album's beside a track's that is
/// applied too. Each is reported, by name. Beside a string, with an
/// originator, the gain is applied: the samples differ, and nothing is
/// reported; FFmpeg applies it in every case. An automatic gain beside a
/// string mpg123 takes for a LAME before 3.95 — `LAME3.90.`, `LAME3.94`,
/// `LAME3.9`, `LAME 3.90`, `LAME2.98` — it applies 6 dB louder: −6 dB as
/// none, −12 as −6 beside `LAME3.100`, and it is reported; beside
/// `LAME3.95`, `LAME3.100`, `LAME4.0` or `LAMEx`, or of the user's
/// originator, as written, and not; an album gain the same. Beside an ID3v2 tag's `REPLAYGAIN_TRACK_GAIN` of −12 dB, both
/// readers apply −12 dB, not the Xing frame's −6; beside its
/// `REPLAYGAIN_ALBUM_GAIN`, FFmpeg applies the tag's album gain and
/// mpg123 the Xing frame's track gain — each reported; beside a `TXXX` of
/// another name, the Xing frame's, and not. The tag's gain with none in
/// the Xing frame both apply, and nothing is reported.
#[test]
#[ignore = "requires the ffmpeg, ffprobe and mpg123 CLIs"]
fn b4_a_gain_mpg123_will_not_apply_is_reported() {
  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  let gain = Gain::from_tenths(-60).unwrap();
  let lame = Encoder::new(b"LAME3.100").unwrap();
  let track = |originator| {
    ReplayGain::new()
      .with_peak(1 << 22)
      .with_track(gain.with_originator(originator))
  };
  let album = |originator| ReplayGain::new().with_album(gain.with_originator(originator));
  for (encoder, stated, rva, applied) in [
    (
      Encoder::NONE,
      track(Originator::Automatic),
      "--rva-mix",
      false,
    ),
    (Encoder::NONE, track(Originator::Artist), "--rva-mix", false),
    (Encoder::LAVF, track(Originator::Unset), "--rva-mix", false),
    (
      Encoder::LAVF,
      track(Originator::Automatic),
      "--rva-mix",
      true,
    ),
    (lame, track(Originator::User), "--rva-mix", true),
    (
      Encoder::NONE,
      album(Originator::Automatic),
      "--rva-album",
      false,
    ),
    (
      Encoder::LAVF,
      album(Originator::Unset),
      "--rva-album",
      false,
    ),
    (
      Encoder::LAVF,
      album(Originator::Automatic),
      "--rva-album",
      true,
    ),
    (
      Encoder::LAVF,
      track(Originator::Automatic).with_album(gain.with_originator(Originator::Unset)),
      "--rva-album",
      false,
    ),
  ] {
    let what = format!("{encoder:?}, {stated:?}");
    let options = Options::new(Layer::III).with_encoder(encoder);
    let (file, report) = gained(&corpus, &frames, "gain.mp3", &options, stated);
    let reported = report.contains(&Uncarried::ReplayGainUnheeded);
    assert_eq!(reported, !applied, "{what}: {report:?}");
    let plain = corpus.mpg123(&[], &file);
    let gained = corpus.mpg123(&[rva], &file);
    assert!(!plain.is_empty(), "{what}");
    assert_eq!(plain != gained, applied, "{what}: mpg123");
    // FFmpeg applies the gain where it is asked to, whatever the encoder
    // string and the originator.
    assert!(
      ffmpeg_gained(&corpus, &file) != corpus.decode(&file),
      "{what}: FFmpeg"
    );
  }

  // A LAME before 3.95, to mpg123: 6 dB louder.
  let (reference, _) = gained(
    &corpus,
    &frames,
    "reference.mp3",
    &Options::new(Layer::III).with_encoder(lame),
    track(Originator::Automatic),
  );
  let reference = corpus.mpg123(&["--rva-mix"], &reference);
  for (encoder, originator, raised) in [
    (&b"LAME3.90."[..], Originator::Automatic, true),
    (b"LAME3.94", Originator::Automatic, true),
    (b"LAME3.9", Originator::Automatic, true),
    (b"LAME 3.90", Originator::Automatic, true),
    (b"LAME2.98", Originator::Automatic, true),
    (b"LAME3.90.", Originator::User, false),
    (b"LAME3.95", Originator::Automatic, false),
    (b"LAME3.100", Originator::Automatic, false),
    (b"LAME4.0", Originator::Automatic, false),
    (b"LAMEx", Originator::Automatic, false),
  ] {
    let what = format!("{}, {originator:?}", encoder.escape_ascii());
    let options = Options::new(Layer::III).with_encoder(Encoder::new(encoder).unwrap());
    let (file, report) = gained(&corpus, &frames, "old.mp3", &options, track(originator));
    assert_eq!(
      report,
      raised.then_some(Uncarried::ReplayGainRaised).as_slice(),
      "{what}"
    );
    let plain = corpus.mpg123(&[], &file);
    assert_eq!(
      plain == corpus.mpg123(&["--rva-mix"], &file),
      raised,
      "{what}: mpg123"
    );
    // Twice the gain, raised, is the gain as written.
    let twice =
      ReplayGain::new().with_track(Gain::from_tenths(-120).unwrap().with_originator(originator));
    let (file, _) = gained(&corpus, &frames, "old-twice.mp3", &options, twice);
    assert_eq!(
      corpus.mpg123(&["--rva-mix"], &file) == reference,
      raised,
      "{what}: −12 dB"
    );
  }
  // An album gain the same, to `--rva-album`.
  for (encoder, raised) in [(&b"LAME3.90."[..], true), (b"LAME3.100", false)] {
    let what = encoder.escape_ascii();
    let options = Options::new(Layer::III).with_encoder(Encoder::new(encoder).unwrap());
    let (file, report) = gained(
      &corpus,
      &frames,
      "old-album.mp3",
      &options,
      album(Originator::Automatic),
    );
    assert_eq!(
      report,
      raised.then_some(Uncarried::ReplayGainRaised).as_slice(),
      "{what}"
    );
    let plain = corpus.mpg123(&[], &file);
    assert_eq!(
      plain == corpus.mpg123(&["--rva-album"], &file),
      raised,
      "{what}: mpg123"
    );
  }

  // Beside the ID3v2 tag's own replay gain, the tag's.
  let (twelve, _) = gained(
    &corpus,
    &frames,
    "twelve.mp3",
    &Options::new(Layer::III).with_encoder(lame),
    ReplayGain::new().with_track(Gain::from_tenths(-120).unwrap()),
  );
  let (six, _) = gained(
    &corpus,
    &frames,
    "six.mp3",
    &Options::new(Layer::III).with_encoder(lame),
    track(Originator::Automatic),
  );
  let (twelve_ffmpeg, twelve_mpg123) = (
    ffmpeg_gained(&corpus, &twelve),
    corpus.mpg123(&["--rva-mix"], &twelve),
  );
  let (six_ffmpeg, six_mpg123) = (
    ffmpeg_gained(&corpus, &six),
    corpus.mpg123(&["--rva-mix"], &six),
  );
  assert!(twelve_ffmpeg != six_ffmpeg && twelve_mpg123 != six_mpg123);
  for (description, ffmpeg_takes, mpg123_takes) in [
    ("REPLAYGAIN_TRACK_GAIN", true, true),
    ("replaygain_track_gain", true, true),
    ("REPLAYGAIN_ALBUM_GAIN", true, false),
    ("mood", false, false),
  ] {
    let text = [TextFrame::user(description, "-12.00 dB")];
    let options = Options::new(Layer::III)
      .with_encoder(lame)
      .with_id3v2(Id3v2::new().with_text(&text));
    let (file, report) = gained(
      &corpus,
      &frames,
      "tagged.mp3",
      &options,
      track(Originator::Automatic),
    );
    let taken = ffmpeg_takes || mpg123_takes;
    assert_eq!(
      report,
      taken.then_some(Uncarried::ReplayGainOverridden).as_slice(),
      "{description}"
    );
    let ffmpeg = ffmpeg_gained(&corpus, &file);
    assert!(
      &ffmpeg
        == if ffmpeg_takes {
          &twelve_ffmpeg
        } else {
          &six_ffmpeg
        },
      "{description}: FFmpeg"
    );
    let mpg123 = corpus.mpg123(&["--rva-mix"], &file);
    assert!(
      &mpg123
        == if mpg123_takes {
          &twelve_mpg123
        } else {
          &six_mpg123
        },
      "{description}: mpg123"
    );
  }
  // The tag's gain and none in the Xing frame: nothing in its place, and
  // both readers apply the tag's.
  let text = [TextFrame::user("REPLAYGAIN_TRACK_GAIN", "-12.00 dB")];
  let options = Options::new(Layer::III)
    .with_encoder(lame)
    .with_id3v2(Id3v2::new().with_text(&text));
  let (file, report) = gained(
    &corpus,
    &frames,
    "tag-alone.mp3",
    &options,
    ReplayGain::new(),
  );
  assert!(report.is_empty(), "{report:?}");
  assert!(ffmpeg_gained(&corpus, &file) == twelve_ffmpeg, "FFmpeg");
  assert!(
    corpus.mpg123(&["--rva-mix"], &file) == twelve_mpg123,
    "mpg123"
  );
}

/// **B5 — a file FFmpeg will not open, or opens past its first frames,
/// is reported.** One genuine frame and two, into a sink that seeks and
/// one that does not: FFprobe opens the file exactly where it holds two
/// frames or more, and `finish` reports the stream as short exactly where
/// it does not; mpg123 decodes the one frame where a Xing frame is before
/// it. FFmpeg opens a stream at the first two consecutive frames alike in
/// the header bits it compares — copyright, original, emphasis, the
/// channel mode among them: a first frame unlike the second in any one
/// of the four, of two frames, FFprobe opens no stream of, and the
/// report names the stream short; of twenty, FFmpeg decodes one frame
/// fewer than of the stream unchanged, mpg123 as many, and the report
/// names the one frame skipped. Frames each unlike the next FFmpeg opens
/// none of within its 64 KiB search, and the report names them short;
/// past it FFmpeg opens them at the first, decodes every frame, and the
/// report is empty — at the edge, no stream of 65,538 bytes, and the
/// stream of 65,539, though its last frame starts within the search,
/// an ID3v2 tag before them or none, as FFmpeg searches after it. A
/// pair alike that starts at the search's last place FFmpeg opens at,
/// skipping the frames before it, which the report names; one a byte
/// later it does not, and opens at the first, which the report leaves
/// unnamed. Of a free format stream FFmpeg reads no header: fifty
/// frames of 1306 bytes it opens beside their Xing frame, which takes the
/// file past the search, and not without — the report names the stream
/// short exactly there. A file of a tag and no frame FFprobe does not
/// open either, and reported; a file of no byte reports nothing.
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

  // A first frame unlike the second in a bit FFmpeg compares.
  let hears = |frames: &[Vec<u8>], name: &str| {
    let (stream, finished) = write(
      &Options::new(Layer::III),
      frames.iter().map(Vec::as_slice),
      |_| {},
    );
    let file = corpus.put(name, &stream);
    (
      ffmpeg_hears(&corpus, &file, 2),
      mpg123_hears(&corpus, &file, 2),
      finished.report().uncarried().to_vec(),
    )
  };
  let (ffmpeg, mpg123, report) = hears(&frames[..20], "twenty.mp3");
  assert!(report.is_empty(), "{report:?}");
  for (bit, flip) in [
    ("copyright", 0x08u8),
    ("original", 0x04),
    ("emphasis", 0x01),
    ("channel mode", 0x40),
  ] {
    let mut flipped = frames[..20].to_vec();
    flipped[0][3] ^= flip;
    for sink in [Sink::Seekable, Sink::Unseekable] {
      let options = Options::new(Layer::III).with_sink(sink);
      let (stream, finished) = write(&options, flipped[..2].iter().map(Vec::as_slice), |_| {});
      let file = corpus.put("unlike.mp3", &stream);
      assert!(corpus.opens(&file).is_err(), "{bit}, {sink:?}");
      assert!(
        finished
          .report()
          .uncarried()
          .ends_with(&[Uncarried::ShortStream { frames: 2 }]),
        "{bit}, {sink:?}: {:?}",
        finished.report()
      );
      assert!(mpg123_hears(&corpus, &file, 2) > 0, "{bit}, {sink:?}");
    }
    let (skipping, all, report) = hears(&flipped, "skipped.mp3");
    assert_eq!(skipping, ffmpeg - 1152, "{bit}: FFmpeg");
    assert_eq!(all, mpg123, "{bit}: mpg123");
    assert_eq!(report, [Uncarried::FramesSkipped { frames: 1 }], "{bit}");
  }

  // Frames each unlike the next: within the search, no stream; past it,
  // all of them.
  let doubled: Vec<Vec<u8>> = frames.iter().chain(&frames).cloned().collect();
  let alternating = |count: usize| -> Vec<Vec<u8>> {
    doubled[..count]
      .iter()
      .enumerate()
      .map(|(index, frame)| {
        let mut frame = frame.clone();
        frame[3] ^= (index % 2) as u8 * 0x08;
        frame
      })
      .collect()
  };
  let short = alternating(40);
  let (stream, finished) = write(
    &Options::new(Layer::III),
    short.iter().map(Vec::as_slice),
    |_| {},
  );
  assert!(
    corpus
      .opens(&corpus.put("alternating.mp3", &stream))
      .is_err()
  );
  assert_eq!(
    finished.report().uncarried(),
    [Uncarried::ShortStream { frames: 40 }]
  );
  assert!(doubled.iter().map(Vec::len).sum::<usize>() > 65_539);
  let (all, _, report) = hears(&alternating(doubled.len()), "alternating-long.mp3");
  assert!(report.is_empty(), "{report:?}");
  assert_eq!(all, hears(&doubled, "doubled.mp3").0);
  // At the search's edge, silent frames each unlike the next: 157 of 417
  // bytes, the first `padded` of them a byte longer. Of 65,538 bytes, no
  // stream; of 65,539, the stream, though its last frame starts within
  // the search.
  let silence = |index: usize, padding: bool| {
    let plain = header(
      Version::Mpeg1,
      Layer::III,
      9,
      0,
      padding,
      ChannelMode::Stereo,
    );
    silent(FrameHeader::from_bits(plain.bits() ^ ((index % 2) as u32) << 3).unwrap())
  };
  // An ID3v2 tag before them FFmpeg reads first, and searches after.
  let title = [TextFrame::new(FrameId::TIT2, "B5")];
  let tagged = Options::new(Layer::III).with_id3v2(Id3v2::new().with_text(&title));
  for (padded, opens, options) in [
    (69, false, Options::new(Layer::III)),
    (70, true, Options::new(Layer::III)),
    (69, false, tagged),
    (70, true, tagged),
  ] {
    let frames: Vec<Vec<u8>> = (0..157)
      .map(|index| silence(index, index < padded))
      .collect();
    assert_eq!(frames.iter().map(Vec::len).sum::<usize>(), 65_469 + padded);
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let file = corpus.put("edge.mp3", &stream);
    assert_eq!(corpus.opens(&file).is_ok(), opens, "{padded}");
    let short = [Uncarried::ShortStream { frames: 157 }];
    assert_eq!(
      finished.report().uncarried(),
      &short[..usize::from(!opens)],
      "{padded}"
    );
  }
  // Three frames alike after them, the first at the search's last place
  // or a byte past it: FFmpeg skips the 157 before it, or opens at the
  // first and skips none.
  let edge = |padded: usize| {
    let mut frames: Vec<Vec<u8>> = (0..157)
      .map(|index| silence(index, index < padded))
      .collect();
    frames.extend((0..3).map(|_| silence(157, false)));
    hears(&frames, "pair.mp3")
  };
  let (within, all_within, report_within) = edge(66);
  let (past, all_past, report_past) = edge(67);
  assert_eq!(report_within, [Uncarried::FramesSkipped { frames: 157 }]);
  assert!(report_past.is_empty(), "{report_past:?}");
  assert_eq!(past - within, 157 * 1152);
  assert_eq!(all_within, all_past);

  // Free format: fifty frames of 1306 bytes, 65,300 in all.
  let free: Vec<Vec<u8>> = (0..50)
    .map(|index| {
      let padded = index % 3 == 1;
      let mut frame = vec![0u8; 1306 + padded as usize];
      frame[..4].copy_from_slice(&[0xFF, 0xFB, (padded as u8) << 1, 0x44]);
      frame
    })
    .collect();
  let unpadded = free.iter().filter(|frame| frame.len() == 1306).count();
  assert_eq!(
    free.iter().map(Vec::len).sum::<usize>(),
    65_300 + 50 - unpadded
  );
  for (sink, opens) in [(Sink::Seekable, true), (Sink::Unseekable, false)] {
    let options = Options::new(Layer::III).with_sink(sink);
    let (stream, finished) = write(&options, free.iter().map(Vec::as_slice), |_| {});
    let file = corpus.put("free.mp3", &stream);
    assert_eq!(corpus.opens(&file).is_ok(), opens, "{sink:?}");
    let short = finished
      .report()
      .uncarried()
      .contains(&Uncarried::ShortStream { frames: 50 });
    assert_eq!(short, !opens, "{sink:?}: {:?}", finished.report());
    assert!(
      finished
        .report()
        .uncarried()
        .contains(&Uncarried::FreeFormat)
    );
  }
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
/// reads the ID3v1 tag, and each field is named as when alone — a
/// chapter's text its own, not the tag's. Beside a version 2.3 tag it
/// misreads, it reads the ID3v1 tag exactly where the frames it does
/// read give it no text: a title before the zero gives some, a UTF-16
/// title of one character cut short none, and of a picture whose last
/// bytes it reads as frames, a header of no size passed and a title
/// some, a header taken for the padding before the title none. A version
/// 2.3 tag written with unsynchronisation mpg123 skips whole: of a title
/// before a picture the scheme puts a zero into, FFprobe reads the title
/// and mpg123 none, and the report names the tag skipped; written
/// without, mpg123 reads the title, and nothing is named.
#[test]
#[ignore = "requires the ffmpeg, ffprobe and mpg123 CLIs"]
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
  // Nor does a chapter's text, which FFmpeg reads into the chapter.
  let overture = [TextFrame::new(FrameId::TIT2, "Overture")];
  let chapters = [Chapter::new(0, 26, &overture)];
  let options = Options::new(Layer::III)
    .with_id3v2(Id3v2::new().with_text(&dropped).with_chapters(&chapters))
    .with_id3v1(v1);
  let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  let file = corpus.put("chaptered.mp3", &stream);
  let read = tags(&corpus, &file);
  assert_eq!(read["comment"], "two words");
  let probed = corpus.probe(&["-show_chapters"], &file);
  assert_eq!(probed["chapters"][0]["tags"]["title"], "Overture");
  let report = finished.report().uncarried();
  assert_eq!(report[0], Uncarried::Id3v2EmptyText { at: Place::Text(0) });
  misread(&read, &report[1..]);
  assert_eq!(report.len(), 5);

  // ID3v1's genres past FFmpeg's list it reads as none: named. 255 is
  // none, as written.
  for (genre, as_read) in [
    (191u8, Some("Psybient")),
    (192, None),
    (200, None),
    (254, None),
    (255, None),
  ] {
    let (stream, finished) = write(
      &Options::new(Layer::III).with_id3v1(Id3v1::new().with_title("B6").with_genre(genre)),
      frames.iter().map(Vec::as_slice),
      |_| {},
    );
    let read = tags(&corpus, &corpus.put("v1-genre.mp3", &stream));
    assert_eq!(read["genre"].as_str(), as_read, "{genre}");
    let named = finished.report().uncarried()
      == [Uncarried::Id3v1Misread {
        field: Id3v1Field::Genre,
      }];
    assert_eq!(
      named,
      (192..=254).contains(&genre),
      "{genre}: {:?}",
      finished.report()
    );
    assert!(named || finished.report().is_empty(), "{genre}");
  }

  // Pairs alone, of which FFmpeg reads the first value: named.
  let pairs = [TextFrame::list(FrameId::new(*b"TMCL"), &musicians[..2])];
  let options = Options::new(Layer::III).with_id3v2(Id3v2::new().with_text(&pairs));
  let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  let read = tags(&corpus, &corpus.put("pairs.mp3", &stream));
  assert_eq!(read["TMCL"], "piano");
  assert_eq!(
    finished.report().uncarried(),
    [Uncarried::Id3v2ValuesUnread { at: Place::Text(0) }]
  );

  // Frames FFmpeg reads under one key — two `TXXX` alike but for case, a
  // `TXXX` of the key FFmpeg gives a frame, `TDRC` beside `TDRL`, a date
  // `merge_date` writes over: the one key printed once, or twice, and
  // named, the later frame and the earlier. A year, day and time merged
  // into one date, and keys apart, read as given.
  let user = TextFrame::user;
  let new = |id: &[u8; 4], text: &'static str| TextFrame::new(FrameId::new(*id), text);
  let (v3, v4) = (Id3v2Version::V3, Id3v2Version::V4);
  for (version, text, read, shared) in [
    (
      v4,
      &[user("Mood", "calm"), user("mood", "angry")][..],
      &[("Mood", "calm")][..],
      true,
    ),
    (
      v3,
      &[user("Mood", "calm"), user("mood", "angry")],
      &[("Mood", "calm")],
      true,
    ),
    (
      v4,
      &[new(b"TPE1", "Alice"), user("artist", "Bob")],
      &[("artist", "Alice"), ("artist", "Bob")],
      true,
    ),
    (
      v4,
      &[new(b"TDRC", "2020"), new(b"TDRL", "2021")],
      &[("date", "2020"), ("date", "2021")],
      true,
    ),
    (
      v4,
      &[new(b"TDRC", "2020"), new(b"TDRL", "2020")],
      &[("date", "2020")],
      true,
    ),
    (
      v4,
      &[new(b"TIT2", "Real title"), user("TIT2", "Other")],
      &[("title", "Real title")],
      true,
    ),
    (
      v4,
      &[new(b"TIT2", "a"), user("TT2", "b")],
      &[("title", "a"), ("title", "b")],
      true,
    ),
    (
      v3,
      &[new(b"TDRC", "2020-05-01"), new(b"TYER", "2020")],
      &[("date", "2020")],
      true,
    ),
    (
      v3,
      &[
        new(b"TYER", "2020"),
        new(b"TDAT", "0105"),
        new(b"TIME", "1230"),
      ],
      &[("date", "2020-05-01 12:30")],
      false,
    ),
    (
      v3,
      &[new(b"TYER", "20201"), new(b"TDRC", "2020")],
      &[("TYER", "20201"), ("date", "2020")],
      false,
    ),
    (
      v4,
      &[
        new(b"TPE1", "Alice"),
        user("mood", "calm"),
        user("Mood ", "angry"),
      ],
      &[("artist", "Alice"), ("mood", "calm"), ("Mood ", "angry")],
      false,
    ),
  ] {
    let what = format!("{version:?} {text:?}");
    let options =
      Options::new(Layer::III).with_id3v2(Id3v2::new().with_version(version).with_text(text));
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let mut lines = corpus.tag_lines(&["-show_format"], &corpus.put("keys.mp3", &stream));
    lines.sort();
    let mut expected: Vec<(String, String)> = read
      .iter()
      .map(|(key, value)| (key.to_string(), value.to_string()))
      .collect();
    expected.sort();
    assert_eq!(lines, expected, "{what}");
    let named = shared.then_some(Uncarried::Id3v2KeyShared {
      at: Place::Text(text.len() - 1),
      first: Place::Text(0),
    });
    assert_eq!(finished.report().uncarried(), named.as_slice(), "{what}");
  }
  // In a chapter, as in the tag, but for version 2.2's names — and of
  // one key, the last value kept.
  for (text, read, shared) in [
    (
      &[new(b"TIT2", "a"), user("Title", "b")][..],
      &[("Title", "b")][..],
      true,
    ),
    (
      &[new(b"TIT2", "a"), user("TT2", "b")],
      &[("title", "a"), ("TT2", "b")],
      false,
    ),
  ] {
    let chapters = [Chapter::new(0, 1000, text)];
    let options = Options::new(Layer::III).with_id3v2(Id3v2::new().with_chapters(&chapters));
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let lines = corpus.tag_lines(
      &["-show_chapters"],
      &corpus.put("chapter-keys.mp3", &stream),
    );
    let expected: Vec<(String, String)> = read
      .iter()
      .map(|(key, value)| (key.to_string(), value.to_string()))
      .collect();
    assert_eq!(lines, expected, "{text:?}");
    let named = shared.then_some(Uncarried::Id3v2KeyShared {
      at: Place::ChapterText {
        chapter: 0,
        frame: 1,
      },
      first: Place::ChapterText {
        chapter: 0,
        frame: 0,
      },
    });
    assert_eq!(finished.report().uncarried(), named.as_slice(), "{text:?}");
  }

  // A version 2.4 chapter's frame of 128 bytes or more, whose synchsafe
  // size FFmpeg reads as plain: the chapter gone, and named. Of 127
  // bytes, or in version 2.3, every chapter reads back.
  let long = [
    "x".repeat(126),
    "x".repeat(127),
    "章".repeat(42),
    "章".repeat(43),
  ];
  for version in [v3, v4] {
    for title in &long {
      let first = [TextFrame::new(FrameId::TIT2, "one")];
      let middle = [TextFrame::new(FrameId::TIT2, title)];
      let last = [TextFrame::new(FrameId::TIT2, "three")];
      let chapters = [
        Chapter::new(0, 1000, &first),
        Chapter::new(1000, 2000, &middle),
        Chapter::new(2000, 3000, &last),
      ];
      let options = Options::new(Layer::III)
        .with_id3v2(Id3v2::new().with_version(version).with_chapters(&chapters));
      let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
      let probed = corpus.probe(&["-show_chapters"], &corpus.put("chapters.mp3", &stream));
      let titles: Vec<&str> = probed["chapters"]
        .as_array()
        .expect("chapters")
        .iter()
        .map(|chapter| chapter["tags"]["title"].as_str().unwrap_or_default())
        .collect();
      let what = format!("{version:?}, {} bytes", title.len());
      let misread = version == v4 && title.len() + 1 >= 128;
      assert_eq!(
        titles == ["one", title.as_str(), "three"],
        !misread,
        "{what}: {titles:?}"
      );
      let named = misread.then_some(Uncarried::Id3v2ChapterMisread {
        at: Place::ChapterText {
          chapter: 1,
          frame: 0,
        },
      });
      assert_eq!(finished.report().uncarried(), named.as_slice(), "{what}");
    }
  }

  // Beside a version 2.3 tag FFmpeg misreads, it reads the ID3v1 tag
  // where its reading of the ID3v2 tag finds no text: a title before an
  // altered picture it reads, a UTF-16 title of one character cut short
  // it does not, of two it does, a `TXXX` cut short it does.
  let marked = Id3v1::new().with_title("Déjà vu").with_comment("v1");
  let picture = [Picture::new("image/png", &[0xFF, 0xE0, 1, 2])];
  let before = [TextFrame::new(FrameId::TIT2, "before")];
  let one = [TextFrame::new(FrameId::TIT2, "é")];
  let two = [TextFrame::new(FrameId::TIT2, "éa")];
  let described = [TextFrame::user("é", "x")];
  let unsynchronised = Id3v2::new().with_version(v3).with_unsynchronisation(true);
  for (tag, gives) in [
    (
      unsynchronised.with_text(&before).with_pictures(&picture),
      true,
    ),
    (unsynchronised.with_pictures(&picture), false),
    (unsynchronised.with_text(&one), false),
    (unsynchronised.with_text(&two), true),
    (unsynchronised.with_text(&described), true),
  ] {
    let options = Options::new(Layer::III).with_id3v2(tag).with_id3v1(marked);
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let read = tags(&corpus, &corpus.put("misread-v1.mp3", &stream));
    let report = finished.report().uncarried();
    assert_eq!(read["comment"] == "v1", !gives, "{tag:?}: {read}");
    assert_eq!(report[0], Uncarried::Id3v2Unsynchronised, "{tag:?}");
    let named = report.contains(&Uncarried::Id3v1Misread {
      field: Id3v1Field::Title,
    });
    assert_eq!(named, !gives, "{tag:?}: {report:?}");
  }
  // A picture of as many `FF E0` pairs as its tail has bytes, which
  // FFmpeg reads that many bytes short, and reads its tail as frames —
  // the law I12's: a header of no size, which it passes, and a title,
  // `hello`, which it takes; a header that opens with a zero, which it
  // takes for the padding and stops at, and the title, which it does not
  // reach, reading the ID3v1 tag instead.
  for (tail, gives) in [
    (&b"ZZZZ\0\0\0\0\0\0TIT2\0\0\0\x06\0\0\0hello"[..], true),
    (b"\0PAD\0\0\0\x04\0\0xxxxTIT2\0\0\0\x06\0\0\0hello", false),
  ] {
    let mut landing: Vec<u8> = [0xFF, 0xE0].repeat(tail.len());
    landing.extend_from_slice(tail);
    let landed = [Picture::new("image/png", &landing)];
    let options = Options::new(Layer::III)
      .with_id3v2(unsynchronised.with_pictures(&landed))
      .with_id3v1(marked);
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let read = tags(&corpus, &corpus.put("landing.mp3", &stream));
    assert_eq!(read["title"] == "hello", gives, "{read}");
    assert_eq!(read["comment"] == "v1", !gives, "{read}");
    let report = finished.report().uncarried();
    assert_eq!(report[0], Uncarried::Id3v2Unsynchronised);
    let named = report.contains(&Uncarried::Id3v1Misread {
      field: Id3v1Field::Title,
    });
    assert_eq!(named, !gives, "{report:?}");
  }

  // mpg123 skips a version 2.3 tag written with unsynchronisation whole,
  // whatever FFmpeg makes of it: named.
  let title = [TextFrame::new(FrameId::TIT2, "B6 skipped")];
  let tag = Id3v2::new()
    .with_version(v3)
    .with_text(&title)
    .with_pictures(&picture);
  for on in [false, true] {
    let options = Options::new(Layer::III).with_id3v2(tag.with_unsynchronisation(on));
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let file = corpus.put("skipped.mp3", &stream);
    assert_eq!(tags(&corpus, &file)["title"], "B6 skipped", "{on}");
    assert_eq!(corpus.mpg123_title(&file) == "B6 skipped", !on, "{on}");
    let report = finished.report().uncarried();
    assert_eq!(report.contains(&Uncarried::Id3v2Skipped), on, "{report:?}");
  }
}

/// **B8 — beside a version 2.3 tag FFmpeg misreads, the ID3v1 tag is
/// read where the report says.** Tags of every part — UTF-16 text rich in
/// the characters whose bytes unsynchronisation turns on, `TXXX`,
/// chapters, pictures rich in `0xFF` — written as version 2.3 asks with
/// the scheme applied to the whole tag, each beside an ID3v1 tag: FFmpeg
/// reads the ID3v1 tag exactly where the report names its title, which
/// FFmpeg reads otherwise, and the writer's account of what FFmpeg finds
/// in the misread tag is FFmpeg's, of each tag the scheme altered.
#[test]
#[ignore = "requires the ffmpeg and ffprobe CLIs"]
fn b8_beside_a_misread_tag_the_id3v1_tag_is_read_where_reported() {
  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  let mut state = 0x9E37_79B9_7F4A_7C15u64;
  let mut next = move |below: u64| {
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    state % below
  };
  let alphabet = [
    'a', 'T', 'X', '0', ' ', 'é', 'ÿ', '\u{FF0C}', '\u{E0FF}', '\u{FFE0}', '章', '吀', '\u{1FF}',
  ];
  let ids = [*b"TIT2", *b"TPE1", *b"TALB", *b"TCON", *b"TXXX"];
  let marked = Id3v1::new().with_title("Déjà vu").with_comment("v1");
  let (mut misread, mut read_v1) = (0, 0);
  for case in 0..600 {
    let string = |next: &mut dyn FnMut(u64) -> u64| -> String {
      (0..next(6))
        .map(|_| alphabet[next(alphabet.len() as u64) as usize])
        .collect()
    };
    let mut strings: Vec<String> = Vec::new();
    let mut picked: Vec<[u8; 4]> = Vec::new();
    for _ in 0..next(4) {
      let id = ids[next(ids.len() as u64) as usize];
      if !picked.contains(&id) {
        picked.push(id);
      }
    }
    for _ in 0..2 * picked.len() + 3 {
      strings.push(string(&mut next));
    }
    let data: Vec<Vec<u8>> = (0..next(3))
      .map(|_| {
        (0..next(200))
          .map(|_| match next(6) {
            0 | 1 => 0xFF,
            2 => 0,
            3 => 0xE0 + next(32) as u8,
            4 => b'T',
            _ => next(256) as u8,
          })
          .collect()
      })
      .collect();
    let text: Vec<TextFrame<'_>> = picked
      .iter()
      .enumerate()
      .map(|(index, id)| match id {
        b"TXXX" => TextFrame::user(&strings[2 * index], &strings[2 * index + 1]),
        _ => TextFrame::new(FrameId::new(*id), &strings[2 * index + 1]),
      })
      .collect();
    let chapter_text = [TextFrame::new(FrameId::TIT2, &strings[2 * picked.len()])];
    let chapters: Vec<Chapter<'_>> = (0..next(3))
      .map(|index| {
        Chapter::new(
          index as u32 * 1000,
          index as u32 * 1000 + next(1000) as u32,
          &chapter_text,
        )
      })
      .collect();
    let descriptions = [
      strings[2 * picked.len() + 1].as_str(),
      strings[2 * picked.len() + 2].as_str(),
    ];
    let pictures: Vec<Picture<'_>> = data
      .iter()
      .enumerate()
      .map(|(index, data)| {
        Picture::new("image/png", data)
          .with_kind(PictureType::FrontCover)
          .with_description(descriptions[index.min(1)])
      })
      .collect();
    if text.is_empty() && chapters.is_empty() && pictures.is_empty() {
      continue;
    }
    // Two pictures of one description are refused: one, then.
    let pictures = if descriptions[0] == descriptions[1] {
      &pictures[..pictures.len().min(1)]
    } else {
      &pictures[..]
    };
    let tag = Id3v2::new()
      .with_version(Id3v2Version::V3)
      .with_unsynchronisation(true)
      .with_padding(next(30) as u32)
      .with_text(&text)
      .with_chapters(&chapters)
      .with_pictures(pictures);
    let options = Options::new(Layer::III).with_id3v2(tag).with_id3v1(marked);
    let (stream, finished) = write(&options, frames[..4].iter().map(Vec::as_slice), |_| {});
    let report = finished.report().uncarried();
    if report.first() != Some(&Uncarried::Id3v2Unsynchronised) {
      continue;
    }
    misread += 1;
    let read = tags(&corpus, &corpus.put("b8.mp3", &stream));
    let v1 = read["comment"] == "v1";
    read_v1 += v1 as u32;
    let named = report.contains(&Uncarried::Id3v1Misread {
      field: Id3v1Field::Title,
    });
    assert_eq!(
      named, v1,
      "case {case}: {tag:?}: FFmpeg reads {read}; {report:?}"
    );
  }
  // Both ways, often.
  assert!(
    misread >= 400 && read_v1 >= 100 && misread - read_v1 >= 100,
    "{misread} misread, {read_v1} beside the ID3v1 tag read"
  );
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
