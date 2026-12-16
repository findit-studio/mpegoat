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
  BitRateKind, ChannelMode, Chapter, Encoder, FrameHeader, FrameId, FrameRefusal, Gain, Gapless,
  Id3v1, Id3v1Field, Id3v2, Id3v2Refusal, Id3v2Version, Layer, OpenError, Options, Originator,
  Picture, PictureType, Place, Reader, ReplayGain, Sink, TextFrame, Uncarried, Version, Writer,
};
use serde_json::Value;
use support::{
  ChapterSizes, Corpus, Lame, Mpg123Length, Mpg123Tags, OwnedFrame, OwnedTag, Parsed, SOURCES,
  TaggedEnd, beside_delay, header, probe_report, silent, wave, write,
};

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
      assert_eq!(beside_delay(&finished), [Uncarried::FrameCount]);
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
/// padding below the decoder's delay, zero among them (the 529 − padding
/// samples still in the decoder are not heard). And the duration FFmpeg
/// states of the file it opens is the samples it then decodes, but where
/// the report names such a padding, or the decoder's delay dropped
/// ([`Uncarried::DecoderDelayTrimmed`]): it counts them.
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
    (20, 0, 0),
    (12, 576, 0),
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
    // Two frames and the Xing frame are too few for FFmpeg's probe to be
    // sure of (B22), which reads them by the name.
    // And the decoder's delay each drops is named of zeros nobody stated.
    let dropped =
      [Reader::Ffmpeg, Reader::Mpg123].map(|reader| Uncarried::DecoderDelayTrimmed { reader });
    let (delayed, lines): (Vec<Uncarried>, Vec<Uncarried>) = finished
      .report()
      .uncarried()
      .iter()
      .partition(|line| dropped.contains(line));
    assert_eq!(
      delayed,
      &dropped[..if stated < 0 { 2 } else { 0 }],
      "{what}"
    );
    let (report, unsure) = match lines.split_last() {
      Some((Uncarried::LowProbeScore { chained: 3 }, rest)) => (rest, true),
      _ => (&lines[..], false),
    };
    assert_eq!(unsure, count < 6, "{what}");
    let expected = match report {
      [] => stated,
      [line] if *line == past => {
        assert!(stated < 0, "{what}");
        total - 529
      }
      [line] if *line == short => {
        assert!(padding < 529, "{what}");
        stated - (529 - padding as i64)
      }
      other => panic!("{what}: {other:?}"),
    };
    let file = corpus.put("trim.mp3", &stream);
    assert_eq!(ffmpeg_hears(&corpus, &file, 2), expected, "{what}: FFmpeg");
    assert_eq!(mpg123_hears(&corpus, &file, 2), expected, "{what}: mpg123");
    let counted = match report {
      [line] if *line == past => total,
      _ => stated,
    };
    let duration = corpus.avformat_read(&[file])[0].duration;
    assert_eq!(duration, counted, "{what}: the duration FFmpeg states");
    let off = lines.contains(&short) || !delayed.is_empty();
    assert_eq!(duration != expected, off, "{what}: {:?}", finished.report());
    // As the docs quote it.
    if (count, delay, padding) == (12, 576, 0) {
      assert_eq!((duration, expected), (13_248, 12_719));
    }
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
  assert!(
    beside_delay(&finished).is_empty(),
    "{:?}",
    finished.report()
  );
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
  (corpus.put(name, &stream), beside_delay(&finished))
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
/// `LAME3.9`, `LAME 3.90`, `LAME+3.9`, `LAME-0.0`, `LAME2.98`, as
/// `strtoul` reads them — it applies 6 dB louder: −6 dB as none, −12 as
/// −6 beside `LAME3.100`, and it is reported; beside `LAME-3.9`, which
/// wraps past every version, `LAME3.95`, `LAME3.100`, `LAME4.0` or
/// `LAMEx`, or of the user's originator, as written, and not; an album
/// gain the same. Beside an ID3v2 tag's `TXXX` of a replay gain, each
/// reader takes the tag's by its rule, as its samples show, and the report
/// names exactly the readers that take it in place of the Xing frame's:
/// `REPLAYGAIN_TRACK_GAIN` of −12 dB, case aside, both; its album's,
/// FFmpeg alone; a track's peak alone, mpg123 alone, at 0 dB, and an
/// album's peak alone, to `--rva-album`, the same; an empty value FFmpeg
/// alone, at 0 dB; −21474.83648 dB mpg123 alone, −21474.83647 dB and
/// −4294967308 dB — −12 to FFmpeg, which keeps an `int`'s low 32 bits —
/// both; a `TXXX` of another name, or of one that only opens with a
/// key's, neither; beside a gain mpg123 does not apply, of no encoder
/// string or of no originator, FFmpeg alone; beside `LAME3.90.`, a
/// track's gain both, and nothing raised, an album's FFmpeg, and the
/// Xing frame's track gain raised. Of an unsynchronised version 2.3 tag
/// mpg123 takes none, as it skips the tag, and FFmpeg the one before the
/// first zero, not after; of version 2.4, both. FFmpeg's, of a misread
/// tag, past a first of one kind of a value it reads none of, the other
/// kind's; of a list, the first value, not the last; of a UTF-16 `TXXX`
/// it lands on at a picture's tail, none of a value it cannot decode.
/// mpg123's, of a version 2.3 string that opens with U+FEFF or U+FFFE,
/// without the character, which it takes for a byte order mark: a key
/// of U+FEFF first, and one written byte-swapped behind U+FFFE, it
/// takes, and FFmpeg not; a peak of U+FEFF alone neither; a value of
/// U+FEFF first both, FFmpeg at 0 dB. The
/// tag's gain with none in the Xing frame both apply, and nothing is
/// reported. The peak beside
/// a gain FFmpeg reads, and keeps +10 dB to +6 by a peak of one half, and
/// mpg123 does not: reported to mpg123. Of a peak beside no gain FFmpeg
/// reads no replay gain at all — its filter's 10 dB more not applied, as
/// beside a gain of 0 dB they are — reported to both.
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

  // A LAME before 3.95, to mpg123: 6 dB louder. The peak beside the
  // track's gain mpg123 does not read.
  let peak_unread = Uncarried::ReplayGainPeakUnread {
    reader: Reader::Mpg123,
  };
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
    (b"LAME+3.9", Originator::Automatic, true),
    (b"LAME-0.0", Originator::Automatic, true),
    (b"LAME2.98", Originator::Automatic, true),
    (b"LAME3.90.", Originator::User, false),
    (b"LAME-3.9", Originator::Automatic, false),
    (b"LAME3.95", Originator::Automatic, false),
    (b"LAME3.100", Originator::Automatic, false),
    (b"LAME4.0", Originator::Automatic, false),
    (b"LAMEx", Originator::Automatic, false),
  ] {
    let what = format!("{}, {originator:?}", encoder.escape_ascii());
    let options = Options::new(Layer::III).with_encoder(Encoder::new(encoder).unwrap());
    let (file, report) = gained(&corpus, &frames, "old.mp3", &options, track(originator));
    let mut expected: Vec<Uncarried> = raised
      .then_some(Uncarried::ReplayGainRaised)
      .into_iter()
      .collect();
    expected.push(peak_unread);
    assert_eq!(report, expected, "{what}");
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

  // Beside the ID3v2 tag's own replay gain, the tag's, as each reader
  // takes it.
  let lamed = Options::new(Layer::III).with_encoder(lame);
  let (twelve, _) = gained(
    &corpus,
    &frames,
    "twelve.mp3",
    &lamed,
    ReplayGain::new().with_track(Gain::from_tenths(-120).unwrap()),
  );
  let (six, _) = gained(
    &corpus,
    &frames,
    "six.mp3",
    &lamed,
    track(Originator::Automatic),
  );
  let (zero, _) = gained(
    &corpus,
    &frames,
    "zero.mp3",
    &lamed,
    ReplayGain::new().with_track(Gain::from_tenths(0).unwrap()),
  );
  let (six_album, _) = gained(
    &corpus,
    &frames,
    "six-album.mp3",
    &lamed,
    album(Originator::Automatic),
  );
  let twelve = (
    ffmpeg_gained(&corpus, &twelve),
    corpus.mpg123(&["--rva-mix"], &twelve),
  );
  let six = (
    ffmpeg_gained(&corpus, &six),
    corpus.mpg123(&["--rva-mix"], &six),
  );
  let plain = corpus.mpg123(&[], &zero);
  let zero = ffmpeg_gained(&corpus, &zero);
  assert!(twelve.0 != six.0 && twelve.1 != six.1 && zero != six.0 && plain != six.1);
  // What a reader decodes: as the reference, or silence.
  #[derive(Debug, Clone, Copy, PartialEq, Eq)]
  enum Heard {
    Twelve,
    Six,
    Zero,
    Silent,
  }
  let heard = |pcm: &[u8], twelve: &[u8], six: &[u8], zero: &[u8], what: &str| match pcm {
    pcm if pcm == twelve => Heard::Twelve,
    pcm if pcm == six => Heard::Six,
    pcm if pcm == zero => Heard::Zero,
    pcm if !pcm.is_empty() && pcm.iter().all(|&byte| byte == 0) => Heard::Silent,
    _ => panic!("{what}: none of the references"),
  };
  let overridden = |reader| Uncarried::ReplayGainOverridden { reader };
  let (ffmpeg, mpg123) = (Reader::Ffmpeg, Reader::Mpg123);
  for (description, value, by_ffmpeg, by_mpg123) in [
    (
      "REPLAYGAIN_TRACK_GAIN",
      "-12.00 dB",
      Heard::Twelve,
      Heard::Twelve,
    ),
    (
      "replaygain_track_gain",
      "-12.00 dB",
      Heard::Twelve,
      Heard::Twelve,
    ),
    // FFmpeg, of no track gain, applies the album's.
    (
      "REPLAYGAIN_ALBUM_GAIN",
      "-12.00 dB",
      Heard::Twelve,
      Heard::Six,
    ),
    // A peak alone mpg123 takes for the track's, of no gain.
    ("REPLAYGAIN_TRACK_PEAK", "0.5", Heard::Six, Heard::Zero),
    ("REPLAYGAIN_ALBUM_PEAK", "0.5", Heard::Six, Heard::Six),
    // An empty value FFmpeg reads as 0 dB, and mpg123 not at all.
    ("REPLAYGAIN_TRACK_GAIN", "", Heard::Zero, Heard::Six),
    // Past what FFmpeg reads, as `parse_value` does: −21474.83648 dB not,
    // −21474.83647 dB yes; and a number past an `int` cut to its low 32
    // bits, −12. mpg123 takes them all, and hears silence.
    (
      "REPLAYGAIN_TRACK_GAIN",
      "-21474.83648",
      Heard::Six,
      Heard::Silent,
    ),
    (
      "REPLAYGAIN_TRACK_GAIN",
      "-21474.83647",
      Heard::Silent,
      Heard::Silent,
    ),
    (
      "REPLAYGAIN_TRACK_GAIN",
      "-4294967308",
      Heard::Twelve,
      Heard::Silent,
    ),
    // A name that only opens with the key's neither reader takes:
    // FFmpeg's matches whole, and mpg123's a gain's or a peak's whole.
    ("REPLAYGAIN_TRACK_GAI", "-12.00 dB", Heard::Six, Heard::Six),
    ("mood", "-12.00 dB", Heard::Six, Heard::Six),
  ] {
    let what = format!("{description} = {value:?}");
    let text = [TextFrame::user(description, value)];
    let options = lamed.with_id3v2(Id3v2::new().with_text(&text));
    let (file, report) = gained(
      &corpus,
      &frames,
      "tagged.mp3",
      &options,
      track(Originator::Automatic),
    );
    let mut expected = Vec::new();
    // libmpg123 drops the `TXXX` of an empty value whole (law B14).
    if value.is_empty() {
      expected.push(Uncarried::Id3v2EmptyValuesDropped { at: Place::Text(0) });
    }
    if by_ffmpeg != Heard::Six {
      expected.push(overridden(ffmpeg));
    }
    if by_mpg123 != Heard::Six {
      expected.push(overridden(mpg123));
    }
    expected.push(peak_unread);
    assert_eq!(report, expected, "{what}");
    let pcm = ffmpeg_gained(&corpus, &file);
    assert_eq!(
      heard(&pcm, &twelve.0, &six.0, &zero, &what),
      by_ffmpeg,
      "{what}: FFmpeg"
    );
    let pcm = corpus.mpg123(&["--rva-mix"], &file);
    assert_eq!(
      heard(&pcm, &twelve.1, &six.1, &plain, &what),
      by_mpg123,
      "{what}: mpg123"
    );
  }
  // A gain mpg123 does not apply — beside no encoder string, or of no
  // originator — the tag's takes no place of: mpg123 applies the tag's
  // as it would alone, and the Xing frame's gain, alone, not at all;
  // FFmpeg applies the tag's in place of the Xing frame's. FFmpeg alone
  // named, beside the gain unheeded.
  let text = [TextFrame::user("REPLAYGAIN_TRACK_GAIN", "-12.00 dB")];
  for (encoder, originator) in [
    (Encoder::NONE, Originator::Automatic),
    (lame, Originator::Unset),
  ] {
    let what = format!("{encoder:?}, {originator:?}, beside the tag's");
    let bare = Options::new(Layer::III).with_encoder(encoder);
    let tagged = bare.with_id3v2(Id3v2::new().with_text(&text));
    let (file, report) = gained(
      &corpus,
      &frames,
      "unapplied.mp3",
      &tagged,
      track(originator),
    );
    assert_eq!(
      report,
      [
        Uncarried::ReplayGainUnheeded,
        overridden(ffmpeg),
        peak_unread
      ],
      "{what}"
    );
    let (alone, _) = gained(
      &corpus,
      &frames,
      "tag-alone.mp3",
      &tagged,
      ReplayGain::new(),
    );
    let (xing, _) = gained(&corpus, &frames, "xing-alone.mp3", &bare, track(originator));
    let by_tag = corpus.mpg123(&["--rva-mix"], &alone);
    assert!(by_tag != corpus.mpg123(&[], &alone), "{what}: mpg123");
    assert!(
      corpus.mpg123(&["--rva-mix"], &file) == by_tag,
      "{what}: mpg123"
    );
    assert!(
      corpus.mpg123(&["--rva-mix"], &xing) == corpus.mpg123(&[], &xing),
      "{what}: mpg123"
    );
    let by_tag = ffmpeg_gained(&corpus, &alone);
    assert!(by_tag != ffmpeg_gained(&corpus, &xing), "{what}: FFmpeg");
    assert!(ffmpeg_gained(&corpus, &file) == by_tag, "{what}: FFmpeg");
  }

  // Beside a LAME before 3.95, the gain mpg123 takes from the tag it does
  // not raise: of the track's kind, both readers take the tag's, and
  // nothing is raised; of the album's, mpg123 still raises the Xing
  // frame's track gain, −6 dB to none.
  let old = Encoder::new(b"LAME3.90.").unwrap();
  for (description, by_mpg123, raised) in [
    ("REPLAYGAIN_TRACK_GAIN", Heard::Twelve, false),
    ("REPLAYGAIN_ALBUM_GAIN", Heard::Zero, true),
  ] {
    let what = format!("{description}, beside LAME3.90.");
    let text = [TextFrame::user(description, "-12.00 dB")];
    let options = Options::new(Layer::III)
      .with_encoder(old)
      .with_id3v2(Id3v2::new().with_text(&text));
    let (file, report) = gained(
      &corpus,
      &frames,
      "old-tagged.mp3",
      &options,
      track(Originator::Automatic),
    );
    let mut expected = Vec::new();
    if raised {
      expected.push(Uncarried::ReplayGainRaised);
    }
    expected.push(overridden(ffmpeg));
    if !raised {
      expected.push(overridden(mpg123));
    }
    expected.push(peak_unread);
    assert_eq!(report, expected, "{what}");
    let pcm = ffmpeg_gained(&corpus, &file);
    assert_eq!(
      heard(&pcm, &twelve.0, &six.0, &zero, &what),
      Heard::Twelve,
      "{what}: FFmpeg"
    );
    let pcm = corpus.mpg123(&["--rva-mix"], &file);
    assert_eq!(
      heard(&pcm, &twelve.1, &six.1, &plain, &what),
      by_mpg123,
      "{what}: mpg123"
    );
  }

  // An album's peak alone, to `--rva-album`: mpg123 drops the Xing
  // frame's album gain for it; FFmpeg keeps it.
  let text = [TextFrame::user("REPLAYGAIN_ALBUM_PEAK", "0.5")];
  let options = lamed.with_id3v2(Id3v2::new().with_text(&text));
  let (file, report) = gained(
    &corpus,
    &frames,
    "album-peak.mp3",
    &options,
    album(Originator::Automatic),
  );
  assert_eq!(report, [overridden(mpg123)]);
  assert!(ffmpeg_gained(&corpus, &file) == ffmpeg_gained(&corpus, &six_album));
  assert!(corpus.mpg123(&["--rva-album"], &file) == corpus.mpg123(&[], &file));
  assert!(corpus.mpg123(&["--rva-album"], &six_album) != corpus.mpg123(&[], &six_album));
  // Where the reader does not read the `TXXX`: mpg123 skips a version
  // 2.3 tag written with unsynchronisation, and FFmpeg the frames after
  // its first zero — a UTF-16 `ÿ` puts one in — but reads those before;
  // version 2.4's both read.
  let gain = TextFrame::user("REPLAYGAIN_TRACK_GAIN", "-12.00 dB");
  let zeroed = TextFrame::new(FrameId::TIT2, "ÿà");
  for (version, text, by_ffmpeg, by_mpg123) in [
    (Id3v2Version::V3, [zeroed, gain], Heard::Six, Heard::Six),
    (Id3v2Version::V3, [gain, zeroed], Heard::Twelve, Heard::Six),
    (
      Id3v2Version::V4,
      [zeroed, gain],
      Heard::Twelve,
      Heard::Twelve,
    ),
  ] {
    let what = format!("{version:?} {text:?}");
    let tag = Id3v2::new()
      .with_version(version)
      .with_unsynchronisation(true)
      .with_text(&text);
    let (file, report) = gained(
      &corpus,
      &frames,
      "unsynchronised.mp3",
      &lamed.with_id3v2(tag),
      track(Originator::Automatic),
    );
    assert_eq!(
      report.contains(&overridden(ffmpeg)),
      by_ffmpeg != Heard::Six,
      "{what}: {report:?}"
    );
    assert_eq!(
      report.contains(&overridden(mpg123)),
      by_mpg123 != Heard::Six,
      "{what}: {report:?}"
    );
    let pcm = ffmpeg_gained(&corpus, &file);
    assert_eq!(
      heard(&pcm, &twelve.0, &six.0, &zero, &what),
      by_ffmpeg,
      "{what}: FFmpeg"
    );
    let pcm = corpus.mpg123(&["--rva-mix"], &file);
    assert_eq!(
      heard(&pcm, &twelve.1, &six.1, &plain, &what),
      by_mpg123,
      "{what}: mpg123"
    );
  }
  // The `TXXX` FFmpeg takes a gain of (review 5's 40): of a misread
  // version 2.3 tag, past a first of one kind of a value it reads none
  // of, the other kind's — the track's, or, of no track gain it reads,
  // the album's, which its filter applies then — and none of another
  // key, of a value it reads or not, past which it takes the gain's;
  // of a version 2.4 list,
  // the first value, not the last; of a UTF-16 `TXXX` it lands on at a
  // picture's tail, read short by the zeros its byte order marks take,
  // none where it decodes no value — a byte order mark of neither order,
  // or too short for one — and the value where it does. mpg123 skips each
  // version 2.3 tag, and of a list takes the first value.
  let past = |key| TextFrame::user(key, "21475");
  let album = TextFrame::user("REPLAYGAIN_ALBUM_GAIN", "-12.00 dB");
  let past_track = [past("REPLAYGAIN_TRACK_GAIN"), album, zeroed];
  let past_album = [past("REPLAYGAIN_ALBUM_GAIN"), gain, zeroed];
  let past_both = [
    past("REPLAYGAIN_TRACK_GAIN"),
    past("REPLAYGAIN_ALBUM_GAIN"),
    zeroed,
  ];
  let other = [TextFrame::user("MOOD", "-12.00 dB"), zeroed];
  let past_other = [past("MOOD"), gain, zeroed];
  let first = ["-12.00 dB", "-21474.83648"];
  let first = [TextFrame::user_list("REPLAYGAIN_TRACK_GAIN", &first)];
  let last = ["-21474.83648", "-12.00 dB"];
  let last = [TextFrame::user_list("REPLAYGAIN_TRACK_GAIN", &last)];
  // A UTF-16 `TXXX` of `REPLAYGAIN_TRACK_GAIN`, of the value's bytes as
  // they are, at the tail of a picture of as many `FF E0` pairs as it has
  // bytes, where FFmpeg lands.
  let landing = |value: &[u8]| {
    let mut content = vec![1, 0xFF, 0xFE];
    for unit in "REPLAYGAIN_TRACK_GAIN".encode_utf16() {
      content.extend_from_slice(&unit.to_le_bytes());
    }
    content.extend_from_slice(&[0, 0]);
    content.extend_from_slice(value);
    let mut tail = b"TXXX".to_vec();
    tail.extend_from_slice(&u32::try_from(content.len()).unwrap().to_be_bytes());
    tail.extend_from_slice(&[0, 0]);
    tail.extend_from_slice(&content);
    [b"BM", &[0xFF, 0xE0].repeat(tail.len())[..], &tail].concat()
  };
  let unknown = landing(&[0xAA, 0xAA, b'-', 0, b'1', 0, b'2', 0]);
  let unknown = [Picture::new(&unknown)];
  let short = landing(b"AA");
  let short = [Picture::new(&short)];
  let decoded = landing(&[0xFF, 0xFE, b'-', 0, b'1', 0, b'2', 0, b' ', 0]);
  let decoded = [Picture::new(&decoded)];
  let v3 = Id3v2::new()
    .with_version(Id3v2Version::V3)
    .with_unsynchronisation(true);
  // Of a version 2.3 tag mpg123 reads, a string of UTF-16 that opens with
  // U+FEFF or U+FFFE, which libmpg123 takes for a byte order mark (review
  // 6's 41): it judges the gain without it — a key of U+FEFF first it
  // takes, a peak of U+FEFF alone not, and after U+FFFE it reads the rest
  // with its bytes swapped, so a key written swapped it takes too. FFmpeg
  // reads the character as written: no key, and of a value it opens no
  // number, 0 dB.
  let v3_read = Id3v2::new().with_version(Id3v2Version::V3);
  let marked_key = [TextFrame::user(
    "\u{FEFF}REPLAYGAIN_TRACK_GAIN",
    "-12.00 dB",
  )];
  let marked_peak = [TextFrame::user("REPLAYGAIN_TRACK_PEAK", "\u{FEFF}")];
  let marked_gain = [TextFrame::user(
    "REPLAYGAIN_TRACK_GAIN",
    "\u{FEFF}-12.00 dB",
  )];
  let swapped: String = core::iter::once('\u{FFFE}')
    .chain(
      "REPLAYGAIN_TRACK_GAIN"
        .chars()
        .map(|char| char::from_u32(u32::from(char) << 8).expect("a character")),
    )
    .collect();
  let swapped_key = [TextFrame::user(&swapped, "-12.00 dB")];
  // Past ASCII elsewhere: UTF-16 all the same, and read as written.
  let snow = [TextFrame::user(
    "REPLAYGAIN_TRACK_GAIN",
    "-12.00 dB \u{2603}",
  )];
  for (what, tag, by_ffmpeg, by_mpg123) in [
    (
      "past the track's",
      v3.with_text(&past_track),
      Heard::Twelve,
      Heard::Six,
    ),
    (
      "past the album's",
      v3.with_text(&past_album),
      Heard::Twelve,
      Heard::Six,
    ),
    (
      "past both",
      v3.with_text(&past_both),
      Heard::Six,
      Heard::Six,
    ),
    (
      "another key's",
      v3.with_text(&other),
      Heard::Six,
      Heard::Six,
    ),
    (
      "past another key's",
      v3.with_text(&past_other),
      Heard::Twelve,
      Heard::Six,
    ),
    (
      "a list's first",
      Id3v2::new().with_text(&first),
      Heard::Twelve,
      Heard::Twelve,
    ),
    (
      "a list's last",
      Id3v2::new().with_text(&last),
      Heard::Six,
      Heard::Silent,
    ),
    (
      "of no known order",
      v3.with_pictures(&unknown),
      Heard::Six,
      Heard::Six,
    ),
    (
      "too short",
      v3.with_pictures(&short),
      Heard::Six,
      Heard::Six,
    ),
    (
      "decoded",
      v3.with_pictures(&decoded),
      Heard::Twelve,
      Heard::Six,
    ),
    (
      "a key of U+FEFF first",
      v3_read.with_text(&marked_key),
      Heard::Six,
      Heard::Twelve,
    ),
    (
      "a peak of U+FEFF alone",
      v3_read.with_text(&marked_peak),
      Heard::Six,
      Heard::Six,
    ),
    (
      "a gain of U+FEFF first",
      v3_read.with_text(&marked_gain),
      Heard::Zero,
      Heard::Twelve,
    ),
    (
      "a key swapped behind U+FFFE",
      v3_read.with_text(&swapped_key),
      Heard::Six,
      Heard::Twelve,
    ),
    (
      "a gain past ASCII after it",
      v3_read.with_text(&snow),
      Heard::Twelve,
      Heard::Twelve,
    ),
  ] {
    let (file, report) = gained(
      &corpus,
      &frames,
      "filed.mp3",
      &lamed.with_id3v2(tag),
      track(Originator::Automatic),
    );
    assert_eq!(
      report.contains(&overridden(ffmpeg)),
      by_ffmpeg != Heard::Six,
      "{what}: {report:?}"
    );
    assert_eq!(
      report.contains(&overridden(mpg123)),
      by_mpg123 != Heard::Six,
      "{what}: {report:?}"
    );
    let pcm = ffmpeg_gained(&corpus, &file);
    assert_eq!(
      heard(&pcm, &twelve.0, &six.0, &zero, what),
      by_ffmpeg,
      "{what}: FFmpeg"
    );
    let pcm = corpus.mpg123(&["--rva-mix"], &file);
    assert_eq!(
      heard(&pcm, &twelve.1, &six.1, &plain, what),
      by_mpg123,
      "{what}: mpg123"
    );
  }

  // The tag's gain and none in the Xing frame: nothing in its place, and
  // both readers apply the tag's.
  let alone = [gain];
  let options = lamed.with_id3v2(Id3v2::new().with_text(&alone));
  let (file, report) = gained(
    &corpus,
    &frames,
    "tag-alone.mp3",
    &options,
    ReplayGain::new(),
  );
  assert!(report.is_empty(), "{report:?}");
  assert!(ffmpeg_gained(&corpus, &file) == twelve.0, "FFmpeg");
  assert!(corpus.mpg123(&["--rva-mix"], &file) == twelve.1, "mpg123");

  // The peak: FFmpeg keeps a gain below clipping by it, and mpg123 does
  // not read it. A gain of +10 dB with a peak of one half: FFmpeg
  // applies +6 dB, mpg123 +10, as without the peak.
  let loud = Gain::from_tenths(100).unwrap();
  let (peaked, report) = gained(
    &corpus,
    &frames,
    "peaked.mp3",
    &lamed,
    ReplayGain::new().with_peak(1 << 22).with_track(loud),
  );
  assert_eq!(report, [peak_unread]);
  let (unpeaked, report) = gained(
    &corpus,
    &frames,
    "unpeaked.mp3",
    &lamed,
    ReplayGain::new().with_track(loud),
  );
  assert!(report.is_empty(), "{report:?}");
  assert!(ffmpeg_gained(&corpus, &peaked) != ffmpeg_gained(&corpus, &unpeaked));
  assert!(corpus.mpg123(&["--rva-mix"], &peaked) == corpus.mpg123(&["--rva-mix"], &unpeaked));
  // A peak beside no gain FFmpeg does not read either: its `volume`
  // filter, asked for 10 dB more than the gain, applies them only beside
  // replay gain it read — beside a gain of 0 dB and the peak, limited to
  // +6 dB by it.
  let preamped = |file: &Path| {
    corpus.ffmpeg(&[
      "-i",
      file.to_str().unwrap(),
      "-af",
      "volume=replaygain=track:replaygain_preamp=10",
      "-f",
      "s16le",
      "-",
    ])
  };
  let (none, report) = gained(&corpus, &frames, "none.mp3", &lamed, ReplayGain::new());
  assert!(report.is_empty(), "{report:?}");
  let (alone, report) = gained(
    &corpus,
    &frames,
    "peak-alone.mp3",
    &lamed,
    ReplayGain::new().with_peak(1 << 22),
  );
  assert_eq!(
    report,
    [
      Uncarried::ReplayGainPeakUnread { reader: ffmpeg },
      peak_unread
    ]
  );
  let (beside, report) = gained(
    &corpus,
    &frames,
    "peak-beside.mp3",
    &lamed,
    ReplayGain::new()
      .with_peak(1 << 22)
      .with_track(Gain::from_tenths(0).unwrap()),
  );
  assert_eq!(report, [peak_unread]);
  let none = preamped(&none);
  assert!(preamped(&alone) == none, "FFmpeg reads the peak alone");
  assert!(
    preamped(&beside) != none,
    "FFmpeg reads no peak beside a gain"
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
/// open either, and reported — its probe chaining no frame of it (B22)
/// as well; a file of no byte reports nothing.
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
    beside_delay(&finished),
    [
      Uncarried::LowProbeScore { chained: 0 },
      Uncarried::ShortStream { frames: 0 }
    ]
  );
  assert!(corpus.opens(&corpus.put("tag.mp3", &stream)).is_err());
  let (stream, finished) = write(&Options::new(Layer::III), [], |_| {});
  assert!(stream.is_empty() && beside_delay(&finished).is_empty());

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
      beside_delay(&finished),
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
        beside_delay(&finished).ends_with(&[Uncarried::ShortStream { frames: 2 }]),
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
    beside_delay(&finished),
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
      beside_delay(&finished),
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
/// FFmpeg text, FFmpeg reads no ID3v1 field, and the tag is named whole
/// ([`Uncarried::Id3v1Unread`]), no field of it; beside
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
/// and libmpg123 hands over none, and the report names the tag skipped;
/// written without, libmpg123 hands over the title, and nothing is named.
/// Of each frame
/// FFmpeg lands on in a misread tag — after a data length indicator,
/// encrypted, compressed, of a zero byte order mark, of an unknown
/// encoding, empty, of a lone surrogate, a `COMM` too short — it reads
/// the ID3v1 tag exactly where the report names its field. A chapter of
/// no title it titles `ch1`, and the report names it; one of a title, or
/// a `TXXX` it files under `title`, it reads, and nothing is named. Of an
/// unsynchronised version 2.3 tag, which the scheme puts zeros into each
/// chapter of, FFmpeg reads the first chapter short: it presents it,
/// titled `ch0` or by a title frame whole before the cut, or drops it —
/// and the tag is named misread, no chapter untitled. A version 2.3 day
/// or time and a `TXXX` of version 2.2's name for it keep their keys
/// without a year, and are not named; beside one, the `TXXX` is dropped,
/// and named.
#[test]
#[ignore = "requires the ffmpeg and ffprobe CLIs, and mpg123-tags"]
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
    beside_delay(&finished),
    [
      Uncarried::Id3v2EmptyText { at: Place::Text(0) },
      Uncarried::Id3v2ValuesUnread { at: Place::Text(1) },
      Uncarried::Id3v2GenreRenamed { at: Place::Text(2) },
      // The empty `mood` FFmpeg reads, and libmpg123 drops (law B14).
      Uncarried::Id3v2EmptyValuesDropped { at: Place::Text(4) },
    ]
  );
  let held = corpus.mpg123_tags(&corpus.put("v2.mp3", &stream));
  let extra = &held.v2.as_ref().expect("the tag").extra;
  assert!(
    extra
      .iter()
      .all(|(description, _)| c_string(description) != b"mood"),
    "{extra:?}"
  );
  // A number alone is the format's way to name ID3v1's genre, which
  // FFmpeg reads as its name, and the report says so; a name, as it is.
  let renamed = [Uncarried::Id3v2GenreRenamed { at: Place::Text(0) }];
  for (genre, as_read, report) in [
    ("17", "Rock", &renamed[..]),
    ("(17)", "Rock", &renamed),
    ("Electronic", "Electronic", &[]),
  ] {
    let text = [TextFrame::new(FrameId::TCON, genre)];
    let options = Options::new(Layer::III).with_id3v2(Id3v2::new().with_text(&text));
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let read = tags(&corpus, &corpus.put("genre.mp3", &stream));
    assert_eq!(read["genre"], as_read, "{genre}");
    assert_eq!(beside_delay(&finished), report, "{genre}");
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
  misread(&read, &beside_delay(&finished));
  assert_eq!(beside_delay(&finished).len(), 4);

  // Beside an ID3v2 tag of text, FFmpeg reads no ID3v1 field: the tag
  // named whole, and no field of it.
  let title = [TextFrame::new(FrameId::TIT2, "B6")];
  let options = Options::new(Layer::III)
    .with_id3v2(Id3v2::new().with_text(&title))
    .with_id3v1(v1);
  let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  let read = tags(&corpus, &corpus.put("both.mp3", &stream));
  assert_eq!(read["title"], "B6");
  assert_eq!(read["artist"], Value::Null);
  assert_eq!(beside_delay(&finished), [Uncarried::Id3v1Unread]);

  // Beside an ID3v2 tag that gives FFmpeg no text, it reads the ID3v1
  // tag: each field named as when alone.
  let dropped = [TextFrame::new(FrameId::TIT2, "")];
  let options = Options::new(Layer::III)
    .with_id3v2(Id3v2::new().with_text(&dropped))
    .with_id3v1(v1);
  let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  let read = tags(&corpus, &corpus.put("dropped.mp3", &stream));
  assert_eq!(read["comment"], "two words");
  let report = beside_delay(&finished);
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
  let report = beside_delay(&finished);
  assert_eq!(report[0], Uncarried::Id3v2EmptyText { at: Place::Text(0) });
  // libmpg123 hands over no chapter.
  assert_eq!(report[1], Uncarried::Id3v2ChaptersUnread);
  misread(&read, &report[2..]);
  assert_eq!(report.len(), 6);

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
    let named = (192..=254)
      .contains(&genre)
      .then_some(Uncarried::Id3v1Misread {
        field: Id3v1Field::Genre,
      });
    assert_eq!(beside_delay(&finished), named.as_slice(), "{genre}");
  }

  // Pairs alone, of which FFmpeg reads the first value: named.
  let pairs = [TextFrame::list(FrameId::new(*b"TMCL"), &musicians[..2])];
  let options = Options::new(Layer::III).with_id3v2(Id3v2::new().with_text(&pairs));
  let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  let read = tags(&corpus, &corpus.put("pairs.mp3", &stream));
  assert_eq!(read["TMCL"], "piano");
  assert_eq!(
    beside_delay(&finished),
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
    // A day and a time `merge_date` takes only beside a year: without
    // one, a `TXXX` of version 2.2's name for either keeps its own key;
    // beside one, it is dropped.
    (
      v3,
      &[new(b"TDAT", "0105"), new(b"TIT2", "t"), user("TDA", "x")],
      &[("TDAT", "0105"), ("title", "t"), ("TDA", "x")],
      false,
    ),
    (
      v4,
      &[new(b"TDAT", "0105"), new(b"TIT2", "t"), user("TDA", "x")],
      &[("TDAT", "0105"), ("title", "t"), ("TDA", "x")],
      false,
    ),
    (
      v3,
      &[
        new(b"TDAT", "0105"),
        new(b"TIME", "1230"),
        new(b"TIT2", "t"),
        user("TIM", "y"),
      ],
      &[
        ("TDAT", "0105"),
        ("TIME", "1230"),
        ("title", "t"),
        ("TIM", "y"),
      ],
      false,
    ),
    (
      v4,
      &[
        new(b"TDAT", "0105"),
        new(b"TIME", "1230"),
        new(b"TIT2", "t"),
        user("TIM", "y"),
      ],
      &[
        ("TDAT", "0105"),
        ("TIME", "1230"),
        ("title", "t"),
        ("TIM", "y"),
      ],
      false,
    ),
    (
      v3,
      &[
        new(b"TDAT", "0105"),
        new(b"TYER", "2020"),
        new(b"TIT2", "t"),
        user("TDA", "x"),
      ],
      &[("date", "2020-05-01"), ("title", "t")],
      true,
    ),
    (
      v4,
      &[
        new(b"TDAT", "0105"),
        new(b"TYER", "2020"),
        new(b"TIT2", "t"),
        user("TDA", "x"),
      ],
      &[("date", "2020-05-01"), ("title", "t")],
      true,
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
    // A `TDRL` it presents as `date`, and a `TXXX` it presents as
    // `title`: of a name that is another frame's, and named so too.
    let last = text.last().expect("a frame");
    let renamed = (last.id() == FrameId::new(*b"TDRL") || last.description() == Some("TT2"))
      .then_some(Uncarried::Id3v2KeyRenamed {
        at: Place::Text(text.len() - 1),
      });
    let expected: Vec<Uncarried> = named.into_iter().chain(renamed).collect();
    assert_eq!(beside_delay(&finished), expected, "{what}");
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
    // And libmpg123 hands over no chapter.
    let expected: Vec<Uncarried> = named
      .into_iter()
      .chain([Uncarried::Id3v2ChaptersUnread])
      .collect();
    assert_eq!(beside_delay(&finished), expected, "{text:?}");
  }

  // A chapter of no title FFmpeg titles with its element identifier,
  // `ch` and its place: named — of no frame, of a `TXXX` of another
  // description, of an empty title, of version 2.2's name, which a
  // chapter does not rename; not of a title, nor a `TXXX` FFmpeg files
  // under `title`, an empty one among them. The first such chapter.
  for (version, text, untitled) in [
    (v4, &[][..], true),
    (v3, &[][..], true),
    (v4, &[user("mood", "calm")], true),
    (v4, &[new(b"TIT2", "")], true),
    (v3, &[user("TT2", "t")], true),
    (v4, &[new(b"TIT2", "t")], false),
    (v3, &[user("Title", "t")], false),
    (v4, &[user("tit2", "t")], false),
    (v4, &[user("title", "")], false),
  ] {
    let what = format!("{version:?} {text:?}");
    let titled = [new(b"TIT2", "one")];
    let chapters = [
      Chapter::new(0, 1000, &titled),
      Chapter::new(1000, 2000, text),
    ];
    let options = Options::new(Layer::III)
      .with_id3v2(Id3v2::new().with_version(version).with_chapters(&chapters));
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let probed = corpus.probe(&["-show_chapters"], &corpus.put("untitled.mp3", &stream));
    let titles: Vec<Option<&str>> = probed["chapters"]
      .as_array()
      .expect("chapters")
      .iter()
      .map(|chapter| chapter["tags"]["title"].as_str())
      .collect();
    assert_eq!(titles[0], Some("one"), "{what}");
    assert_eq!(titles[1] == Some("ch1"), untitled, "{what}: {titles:?}");
    let named = untitled.then_some(Uncarried::Id3v2ChapterUntitled { chapter: 1 });
    let report = beside_delay(&finished);
    assert_eq!(
      report
        .iter()
        .filter(|line| matches!(line, Uncarried::Id3v2ChapterUntitled { .. }))
        .collect::<Vec<_>>(),
      named.iter().collect::<Vec<_>>(),
      "{what}"
    );
  }
  // Of a version 2.3 tag written with unsynchronisation, which puts
  // zeros into every chapter's offsets, eight bytes of `0xFF`, FFmpeg
  // reads the first chapter seven bytes short, and what follows from the
  // wrong place: it presents the chapter at its times, titled with its
  // element identifier unless a title frame lies whole before the cut,
  // where what is left holds no more than a frame's header; or drops it,
  // where it holds less than the chapter's times or more of a frame than
  // its header. Named misread, as the tag is; no chapter named untitled,
  // as FFmpeg reads none right.
  let artist = [TextFrame::new(FrameId::TPE1, "b")];
  let intro = [TextFrame::new(FrameId::TIT2, "Intro")];
  let before = [
    TextFrame::new(FrameId::TIT2, "Intro"),
    TextFrame::new(FrameId::TPE1, "bcd"),
  ];
  let after = [
    TextFrame::new(FrameId::TIT2, "Intro"),
    TextFrame::new(FrameId::TPE1, "bcdefghij"),
  ];
  for (text, presented) in [
    (&[][..], None),
    (&artist[..], Some("ch0")),
    (&intro, Some("ch0")),
    (&before, Some("Intro")),
    (&after, None),
  ] {
    let what = format!("{text:?}");
    let chapters = [Chapter::new(0, 1000, text), Chapter::new(1000, 2000, &[])];
    let options = Options::new(Layer::III).with_id3v2(
      Id3v2::new()
        .with_version(v3)
        .with_unsynchronisation(true)
        .with_chapters(&chapters),
    );
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let probed = corpus.probe(&["-show_chapters"], &corpus.put("untitled.mp3", &stream));
    let read: Vec<(&str, &str, Option<&str>)> = probed["chapters"]
      .as_array()
      .expect("chapters")
      .iter()
      .map(|chapter| {
        (
          chapter["start_time"].as_str().expect("a start"),
          chapter["end_time"].as_str().expect("an end"),
          chapter["tags"]["title"].as_str(),
        )
      })
      .collect();
    let expected: Vec<_> = presented
      .map(|title| ("0.000000", "1.000000", Some(title)))
      .into_iter()
      .collect();
    assert_eq!(read, expected, "{what}");
    assert_eq!(
      beside_delay(&finished),
      [Uncarried::Id3v2Unsynchronised, Uncarried::Id3v2Skipped],
      "{what}"
    );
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
      // And libmpg123 hands over no chapter.
      let expected: Vec<Uncarried> = named
        .into_iter()
        .chain([Uncarried::Id3v2ChaptersUnread])
        .collect();
      assert_eq!(beside_delay(&finished), expected, "{what}");
    }
  }

  // Beside a version 2.3 tag FFmpeg misreads, it reads the ID3v1 tag
  // where its reading of the ID3v2 tag finds no text: a title before an
  // altered picture it reads, a UTF-16 title of one character cut short
  // it does not, of two it does, a `TXXX` cut short it does.
  let marked = Id3v1::new().with_title("Déjà vu").with_comment("v1");
  let picture = [Picture::new(b"BM\xFF\xE0")];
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
    let report = beside_delay(&finished);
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
  // reach, reading the ID3v1 tag instead. And a frame of each way FFmpeg
  // reads one it lands on: a data length indicator passed before the
  // title; a frame called encrypted, or compressed, which gives no text,
  // beside one of neither; a `TXXX` of a byte order mark of zeros, and
  // one of an encoding FFmpeg does not know, empty and filed; a text of
  // ISO-8859-1 that opens with its end; one of UTF-16 of a high surrogate
  // no low one follows, empty, beside one of two characters; a `COMM` too
  // short to read, beside one of four bytes.
  for (tail, gives, title) in [
    (
      &b"ZZZZ\0\0\0\0\0\0TIT2\0\0\0\x06\0\0\0hello"[..],
      true,
      Some("hello"),
    ),
    (
      b"\0PAD\0\0\0\x04\0\0xxxxTIT2\0\0\0\x06\0\0\0hello",
      false,
      None,
    ),
    (b"TIT2\0\0\0\x08\0\x01\0\0\0\x04\0hi\0", true, Some("hi")),
    (b"TIT2\0\0\0\x04\0\x04\0hi\0", false, None),
    (b"TIT2\0\0\0\x04\0\x08\0hi\0", false, None),
    (b"TIT2\0\0\0\x04\0\0\0hi\0", true, Some("hi")),
    (
      b"TXXX\0\0\0\x09\0\0\x01\0\0\xFE\xFF\x01\x68\0\0",
      true,
      None,
    ),
    (b"TXXX\0\0\0\x04\0\0\x05ab\0", true, None),
    (b"TIT2\0\0\0\x04\0\0\0\0hi", false, None),
    (b"TIT2\0\0\0\x07\0\0\x01\xFE\xFF\xD8\0\0\x41", false, None),
    (
      b"TIT2\0\0\0\x07\0\0\x01\xFE\xFF\x01\x68\0\x41",
      true,
      Some("ŨA"),
    ),
    (b"COMM\0\0\0\x02\0\0\0e", false, None),
    (b"COMM\0\0\0\x04\0\0\0eng", true, None),
  ] {
    let what = tail.escape_ascii();
    let landing = [b"BM", &[0xFF, 0xE0].repeat(tail.len())[..], tail].concat();
    let landed = [Picture::new(&landing)];
    let options = Options::new(Layer::III)
      .with_id3v2(unsynchronised.with_pictures(&landed))
      .with_id3v1(marked);
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let read = tags(&corpus, &corpus.put("landing.mp3", &stream));
    if let Some(title) = title {
      assert_eq!(read["title"], title, "{what}: {read}");
    }
    assert_eq!(read["comment"] == "v1", !gives, "{what}: {read}");
    let report = beside_delay(&finished);
    assert_eq!(report[0], Uncarried::Id3v2Unsynchronised, "{what}");
    let named = report.contains(&Uncarried::Id3v1Misread {
      field: Id3v1Field::Title,
    });
    assert_eq!(named, !gives, "{what}: {report:?}");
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
    let held = corpus
      .mpg123_tags(&file)
      .v2
      .and_then(|v2| v2.fields[0].clone());
    assert_eq!(held.as_deref(), (!on).then_some(&b"B6 skipped"[..]), "{on}");
    let report = beside_delay(&finished);
    assert_eq!(report.contains(&Uncarried::Id3v2Skipped), on, "{report:?}");
  }
}

/// **B9 — the tags libmpg123 hands an application are the text given, or
/// the report names them.** Over libmp3lame's frames, read back through
/// libmpg123's API (`mpg123-tags`, `ci/mpg123-tags.c`) — the reader the
/// report calls mpg123; the `mpg123` program's display of the tags, which
/// the locale and the terminal rewrite, is no reader here. An ID3v1 tag
/// of `Déjà vu`, a field that ends in spaces, `ÿ`, a year of spaces, an
/// ASCII comment and a genre past mpg123's list of 147, alone and beside
/// ID3v2 tags — of a title, an empty one, every field it links, a `TDRC`,
/// a tag it skips: the library hands over its ISO-8859-1 bytes as
/// written, beside the ID3v2 tag's text as given; and the report names
/// none of it but what FFmpeg reads otherwise (law B6). Each genre byte
/// of ID3v1, the same. A `TCON` of each way FFmpeg, or mpg123's program,
/// reads a genre otherwise it hands over as written, a list's values
/// parted by zeros — but the empty values a list opens with, which it
/// drops, and the report names the frame's empty first value. Of a tag it
/// skips, of version 2.3 and written unsynchronised, it hands over no
/// text, and the tag is named skipped; of version 2.4 written so, the
/// text given. Text past ASCII — UTF-8 of version 2.4, UTF-16 of 2.3, a
/// `TXXX`'s too — it hands over as given, of a list every value. A string
/// of version 2.3 that opens with U+FEFF or U+FFFE — a value, a `TXXX`'s
/// description, a picture's description — it hands over without the
/// character, which it takes for a byte order mark, and the report names
/// the first frame of one: where no two collide, exactly the first it
/// hands over otherwise, and of a tag it skips none; of version 2.4 each
/// as given. A `TXXX` or a picture of such a description it files under
/// the description it hands over, so where another is of that
/// description — a picture, of its type too — it hands over one of the
/// two, the later in the earlier's place, and the report names the
/// marked one.
#[test]
#[ignore = "requires mpg123-tags (ci/tools.sh)"]
fn b9_the_tags_libmpg123_hands_over_are_the_text_given_or_reported() {
  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  let (v3, v4) = (Id3v2Version::V3, Id3v2Version::V4);
  let new = |id: &[u8; 4], text: &'static str| TextFrame::new(FrameId::new(*id), text);
  // A field as the ID3v1 tag holds it: its ISO-8859-1 bytes, then zeros.
  let latin1 = |text: &str, width: usize| {
    let mut bytes: Vec<u8> = text
      .chars()
      .map(|char| u8::try_from(u32::from(char)).expect("ISO-8859-1"))
      .collect();
    bytes.resize(width, 0);
    bytes
  };
  // The text frame of `id` the library holds.
  let held = |read: &Mpg123Tags, id: &[u8; 4]| {
    read
      .v2
      .as_ref()
      .and_then(|v2| v2.text.iter().find(|(held, _)| held == id))
      .map(|(_, text)| text.clone())
  };
  // The library holds no text of the tag.
  let none = |read: &Mpg123Tags| {
    read
      .v2
      .as_ref()
      .is_none_or(|v2| v2.text.is_empty() && v2.extra.is_empty())
  };

  let given_v1 = ["Déjà vu", "hello  ", "ÿ", "    ", "two words"];
  let widths = [30, 30, 30, 4, 30];
  let v1 = Id3v1::new()
    .with_title(given_v1[0])
    .with_artist(given_v1[1])
    .with_album(given_v1[2])
    .with_year(given_v1[3])
    .with_comment(given_v1[4])
    .with_genre(150);
  let full = [
    new(b"TIT2", "a"),
    new(b"TPE1", "b"),
    new(b"TALB", "c"),
    new(b"TYER", "2026"),
    new(b"TCON", "Rock"),
  ];
  let title = [new(b"TIT2", "v2 title")];
  let empty = [new(b"TIT2", "")];
  let recorded = [new(b"TDRC", "2026")];
  let skipped = [new(b"TIT2", "ÿ v2")];
  for (tag, text, skips) in [
    (None, &[][..], false),
    (Some(Id3v2::new().with_text(&title)), &title[..], false),
    (Some(Id3v2::new().with_text(&empty)), &empty, false),
    (Some(Id3v2::new().with_text(&full)), &full, false),
    (Some(Id3v2::new().with_text(&recorded)), &recorded, false),
    (
      Some(
        Id3v2::new()
          .with_version(v3)
          .with_unsynchronisation(true)
          .with_text(&skipped),
      ),
      &skipped,
      true,
    ),
  ] {
    let what = format!("{tag:?}");
    let mut options = Options::new(Layer::III).with_id3v1(v1);
    if let Some(tag) = tag {
      options = options.with_id3v2(tag);
    }
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let read = corpus.mpg123_tags(&corpus.put("b9.mp3", &stream));
    let tag = read.v1.as_ref().expect("the ID3v1 tag");
    for (index, given) in given_v1.into_iter().enumerate() {
      assert_eq!(tag.fields[index], latin1(given, widths[index]), "{what}");
    }
    assert_eq!(tag.genre, 150, "{what}");
    if skips {
      assert!(none(&read), "{what}: {read:?}");
    }
    for frame in text.iter().filter(|_| !skips) {
      let given = frame.values()[0].as_bytes();
      assert_eq!(
        held(&read, frame.id().as_bytes()).as_deref(),
        Some(given),
        "{what}"
      );
    }
    // Nothing named but what FFmpeg reads otherwise, and the tag skipped.
    let report = beside_delay(&finished);
    assert_eq!(report.contains(&Uncarried::Id3v2Skipped), skips, "{what}");
    assert!(
      report.iter().all(|line| matches!(
        line,
        Uncarried::Id3v1Misread { .. }
          | Uncarried::Id3v2EmptyText { .. }
          | Uncarried::Id3v2Unsynchronised
          | Uncarried::Id3v2Skipped
          | Uncarried::Id3v1Unread
      )),
      "{what}: {report:?}"
    );
  }

  // ID3v1's genres, each byte as written: named of none but those past
  // FFmpeg's list, where FFmpeg reads the tag.
  let rock = [new(b"TCON", "Rock")];
  for (genre, beside) in [
    (0u8, None),
    (17, None),
    (147, None),
    (148, None),
    (191, None),
    (192, None),
    (254, None),
    (255, None),
    (148, Some(Id3v2::new().with_text(&rock))),
    (200, Some(Id3v2::new().with_text(&rock))),
  ] {
    let mut options =
      Options::new(Layer::III).with_id3v1(Id3v1::new().with_title("B9").with_genre(genre));
    if let Some(tag) = beside {
      options = options.with_id3v2(tag);
    }
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let read = corpus.mpg123_tags(&corpus.put("b9-genre.mp3", &stream));
    assert_eq!(read.v1.expect("the ID3v1 tag").genre, genre, "{genre}");
    // Beside a tag of text, FFmpeg reads no ID3v1 field, and the tag
    // is named whole.
    let named = match beside {
      None => ((192..=254).contains(&genre)).then_some(Uncarried::Id3v1Misread {
        field: Id3v1Field::Genre,
      }),
      Some(_) => Some(Uncarried::Id3v1Unread),
    };
    assert_eq!(
      beside_delay(&finished),
      named.as_slice(),
      "{genre} {beside:?}"
    );
  }

  // The ID3v2 tag's genre, as written: of numbers past mpg123's list, of
  // numbers where the format makes none, of `((`, of values after numbers
  // in parentheses — and of lists, each value, but the empty ones first.
  for (version, values) in [
    (v3, &["17"][..]),
    (v4, &["(17)"]),
    (v3, &["147"]),
    (v3, &["148"]),
    (v4, &["(148)"]),
    (v3, &["(300)"]),
    (v4, &["Rock"]),
    (v4, &["80s Pop"]),
    (v3, &[" 17"]),
    (v3, &["(4)Eurodisco"]),
    (v4, &["(RX)"]),
    (v3, &["17)"]),
    (v4, &["(17"]),
    (v3, &["(17)18"]),
    (v4, &["1("]),
    (v3, &["((Rock)"]),
    (v4, &["17", "Pop"]),
    (v4, &["(17)", "Pop"]),
    (v4, &["17", "148"]),
    (v4, &["", "17"]),
    (v4, &["", "", "Pop", "", "Rock"]),
  ] {
    let what = format!("{version:?} {values:?}");
    let text = [TextFrame::list(FrameId::TCON, values)];
    let options =
      Options::new(Layer::III).with_id3v2(Id3v2::new().with_version(version).with_text(&text));
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let read = corpus.mpg123_tags(&corpus.put("b9-tcon.mp3", &stream));
    let held_values = held(&read, b"TCON").expect("the genre");
    let given: Vec<&str> = values
      .iter()
      .copied()
      .skip_while(|value| value.is_empty())
      .collect();
    assert_eq!(held_values, given.join("\0").as_bytes(), "{what}");
    assert_eq!(
      read.v2.as_ref().and_then(|v2| v2.fields[4].as_deref()),
      Some(&held_values[..]),
      "{what}"
    );
    // Read otherwise where the list opens with empty values: named.
    let report = beside_delay(&finished);
    assert_eq!(
      report.contains(&Uncarried::Id3v2EmptyText { at: Place::Text(0) }),
      given.len() < values.len(),
      "{what}: {report:?}"
    );
  }

  // Of a tag it skips, of version 2.3 written unsynchronised beside a
  // title whose `ÿ` the scheme puts a zero after, no text, and the tag
  // named; of version 2.4 written so, the text given.
  let text = [new(b"TCON", "148"), new(b"TIT2", "ÿà")];
  for version in [v3, v4] {
    let what = format!("{version:?}, unsynchronised");
    let tag = Id3v2::new()
      .with_version(version)
      .with_unsynchronisation(true)
      .with_text(&text);
    let options = Options::new(Layer::III).with_id3v2(tag);
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let read = corpus.mpg123_tags(&corpus.put("b9-skipped.mp3", &stream));
    let skips = version == v3;
    assert_eq!(none(&read), skips, "{what}: {read:?}");
    if !skips {
      assert_eq!(held(&read, b"TCON").as_deref(), Some(&b"148"[..]), "{what}");
      assert_eq!(
        held(&read, b"TIT2").as_deref(),
        Some("ÿà".as_bytes()),
        "{what}"
      );
    }
    let report = beside_delay(&finished);
    assert_eq!(
      report.contains(&Uncarried::Id3v2Skipped),
      skips,
      "{what}: {report:?}"
    );
  }

  // Text past ASCII, as given, of either version and a `TXXX`'s too; of a
  // list, every value.
  let artists = ["Alice", "Bob"];
  for (version, unsynchronisation, title) in [
    (v4, false, "Déjà vu 章 🦀"),
    (v4, true, "ÿà album"),
    (v3, false, "Ünïcödé"),
  ] {
    // Version 2.3 holds no list.
    let artists = if version == v4 {
      &artists[..]
    } else {
      &artists[..1]
    };
    let text = [
      TextFrame::new(FrameId::TIT2, title),
      TextFrame::list(FrameId::TPE1, artists),
      TextFrame::user("Stimmung", title),
    ];
    let tag = Id3v2::new()
      .with_version(version)
      .with_unsynchronisation(unsynchronisation)
      .with_text(&text);
    let (stream, finished) = write(
      &Options::new(Layer::III).with_id3v2(tag),
      frames.iter().map(Vec::as_slice),
      |_| {},
    );
    let read = corpus.mpg123_tags(&corpus.put("b9-text.mp3", &stream));
    assert_eq!(held(&read, b"TIT2").as_deref(), Some(title.as_bytes()));
    assert_eq!(
      held(&read, b"TPE1").as_deref(),
      Some(artists.join("\0").as_bytes()),
      "{title}"
    );
    // The description as an application reads it, a C string: the
    // library holds it with the terminator the frame gave it.
    let extra: Vec<(&[u8], &[u8])> = read
      .v2
      .as_ref()
      .expect("the tag")
      .extra
      .iter()
      .map(|(description, text)| {
        let end = description.iter().position(|&byte| byte == 0);
        (&description[..end.unwrap_or(description.len())], &text[..])
      })
      .collect();
    assert_eq!(extra, [(&b"Stimmung"[..], title.as_bytes())], "{title}");
    // A list FFmpeg reads the first value of: named, to FFmpeg alone.
    let report = beside_delay(&finished);
    let unread = Uncarried::Id3v2ValuesUnread { at: Place::Text(1) };
    assert_eq!(
      report,
      (version == v4).then_some(unread).as_slice(),
      "{title}"
    );
  }

  // Strings that open with U+FEFF or U+FFFE (review 6's 41). Of version
  // 2.3, UTF-16 behind the writer's byte order mark, the library takes
  // each such character a string opens with for a byte order mark: it
  // hands the string over without it, and after U+FFFE the rest read
  // with its bytes swapped; the report names the first frame — of the
  // text frames, then of the pictures — of a string not handed over as
  // given, and nothing else. Of version 2.4, UTF-8, every string as
  // given, and the report names none. A text frame's value, a `TXXX`'s
  // description and its value, a picture's description; the character
  // later in the string, or another past ASCII first, as given.
  let data: Vec<u8> = b"\x89PNG\r\n\x1a\n"
    .iter()
    .copied()
    .chain(0..=0xFF)
    .collect();
  type Frame = (&'static [u8; 4], Option<&'static str>, &'static str);
  let cases: [(&[Frame], &[&str], Option<&str>); 14] = [
    (&[(b"TIT2", None, "\u{FEFF}abc")], &[], Some("abc")),
    (&[(b"TIT2", None, "\u{FEFF}")], &[], Some("")),
    (&[(b"TIT2", None, "\u{FEFF}\u{FEFF}x")], &[], Some("x")),
    (&[(b"TIT2", None, "\u{FFFE}abc")], &[], Some("愀戀挀")),
    (&[(b"TIT2", None, "\u{FFFE}\u{FEFF}x")], &[], Some("x")),
    (
      &[(b"TIT2", None, "\u{FFFE}\u{D8}\u{DC}")],
      &[],
      Some("\u{10000}"),
    ),
    (&[(b"TIT2", None, "a\u{FEFF}bc")], &[], None),
    (&[(b"TIT2", None, "☃abc")], &[], None),
    (&[(b"TXXX", Some("\u{FEFF}Stimmung"), "x")], &[], None),
    (&[(b"TXXX", Some("Stimmung"), "\u{FEFF}x")], &[], None),
    (&[(b"TIT2", None, "☃")], &["\u{FEFF}cover"], None),
    (&[(b"TIT2", None, "☃")], &["cover ☃", "\u{FEFF}back"], None),
    (
      &[
        (b"TIT2", None, "☃"),
        (b"TPE1", None, "\u{FEFF}b"),
        (b"TALB", None, "\u{FFFE}c"),
      ],
      &["\u{FEFF}cover"],
      None,
    ),
    (&[(b"TIT2", None, "x")], &["cover ☃"], None),
  ];
  for (given, descriptions, title) in cases {
    let text: Vec<TextFrame<'_>> = given
      .iter()
      .map(|&(id, description, value)| match description {
        Some(description) => TextFrame::user(description, value),
        None => new(id, value),
      })
      .collect();
    let pictures: Vec<Picture<'_>> = descriptions
      .iter()
      .map(|description| Picture::new(&data).with_description(description))
      .collect();
    for version in [v3, v4] {
      let what = format!("{version:?} {given:?} {descriptions:?}");
      let tag = Id3v2::new()
        .with_version(version)
        .with_text(&text)
        .with_pictures(&pictures);
      let (stream, finished) = write(
        &Options::new(Layer::III).with_id3v2(tag),
        frames.iter().map(Vec::as_slice),
        |_| {},
      );
      let read = corpus.mpg123_tags(&corpus.put("b9-mark.mp3", &stream));
      let v2 = read.v2.as_ref().expect("the tag");
      // The first frame of a string not handed over as given.
      let mut differs = None;
      let mut extras = v2.extra.iter();
      for (index, &(id, description, value)) in given.iter().enumerate() {
        let as_given = match description {
          Some(description) => {
            let (held, text) = extras.next().expect("the TXXX");
            c_string(held) == description.as_bytes() && text == value.as_bytes()
          }
          None => held(&read, id).as_deref() == Some(value.as_bytes()),
        };
        if !as_given {
          differs = differs.or(Some(Place::Text(index)));
        }
      }
      assert_eq!(v2.pictures.len(), descriptions.len(), "{what}");
      for (index, (held, description)) in v2.pictures.iter().zip(descriptions).enumerate() {
        assert_eq!(held.kind, 0, "{what}");
        assert_eq!(c_string(&held.mime_type), b"image/png", "{what}");
        assert_eq!(held.data, data, "{what}");
        if c_string(&held.description) != description.as_bytes() {
          differs = differs.or(Some(Place::Picture(index)));
        }
      }
      if version == v4 {
        assert_eq!(differs, None, "{what}");
      } else if let Some(title) = title {
        // What the library hands over in its place.
        assert_eq!(
          held(&read, b"TIT2").as_deref(),
          Some(title.as_bytes()),
          "{what}"
        );
      }
      let report = beside_delay(&finished);
      assert_eq!(
        report,
        differs
          .map(|at| Uncarried::Id3v2ByteOrderMark { at })
          .as_slice(),
        "{what}"
      );
    }
  }
  // The library files a `TXXX` and a picture under the description it
  // hands over, and keeps one of each description — of a picture, of
  // each type — the later in the earlier's place (`add_id3_text`,
  // `add_id3_picture`). So one whose description it hands over without
  // the character takes the place of one of that description before it,
  // or gives way to one after it, and the application is handed the
  // later of the two. The report names the frame of the marked string;
  // above, where no two collide, it is the first not handed over as
  // given. Of a description within ASCII, written in ISO-8859-1 beside
  // the marked one's UTF-16, and of one past it, both UTF-16, alike; of
  // version 2.4, both as given.
  let one: Vec<u8> = data.iter().copied().chain([1]).collect();
  let two: Vec<u8> = data.iter().copied().chain([2]).collect();
  let title = [new(b"TIT2", "x")];
  for (plain, marked) in [
    ("Stimmung", "\u{FEFF}Stimmung"),
    ("Stimmung ☃", "\u{FEFF}Stimmung ☃"),
  ] {
    for (first, second, mark) in [(plain, marked, 1), (marked, plain, 0)] {
      let text = [TextFrame::user(first, "1"), TextFrame::user(second, "2")];
      let pictures = [
        Picture::new(&one).with_description(first),
        Picture::new(&two).with_description(second),
      ];
      for version in [v3, v4] {
        let what = format!("{version:?} {first:?} then {second:?}");
        let tag = Id3v2::new().with_version(version).with_text(&text);
        let (stream, finished) = write(
          &Options::new(Layer::III).with_id3v2(tag),
          frames.iter().map(Vec::as_slice),
          |_| {},
        );
        let read = corpus.mpg123_tags(&corpus.put("b9-mark-filed.mp3", &stream));
        let held: Vec<(Vec<u8>, &[u8])> = read
          .v2
          .as_ref()
          .expect("the tag")
          .extra
          .iter()
          .map(|(description, text)| (c_string(description), text.as_slice()))
          .collect();
        let (filed, report) = if version == v3 {
          (
            vec![(plain.as_bytes().to_vec(), &b"2"[..])],
            Some(Uncarried::Id3v2ByteOrderMark {
              at: Place::Text(mark),
            }),
          )
        } else {
          (
            vec![
              (first.as_bytes().to_vec(), &b"1"[..]),
              (second.as_bytes().to_vec(), &b"2"[..]),
            ],
            None,
          )
        };
        assert_eq!(held, filed, "{what}, TXXX");
        assert_eq!(beside_delay(&finished), report.as_slice(), "{what}, TXXX");

        let tag = Id3v2::new()
          .with_version(version)
          .with_text(&title)
          .with_pictures(&pictures);
        let (stream, finished) = write(
          &Options::new(Layer::III).with_id3v2(tag),
          frames.iter().map(Vec::as_slice),
          |_| {},
        );
        let read = corpus.mpg123_tags(&corpus.put("b9-mark-filed.mp3", &stream));
        let held: Vec<(u8, Vec<u8>, &[u8])> = read
          .v2
          .as_ref()
          .expect("the tag")
          .pictures
          .iter()
          .map(|held| (held.kind, c_string(&held.description), held.data.as_slice()))
          .collect();
        let (filed, report) = if version == v3 {
          (
            vec![(0, plain.as_bytes().to_vec(), two.as_slice())],
            Some(Uncarried::Id3v2ByteOrderMark {
              at: Place::Picture(mark),
            }),
          )
        } else {
          (
            vec![
              (0, first.as_bytes().to_vec(), one.as_slice()),
              (0, second.as_bytes().to_vec(), two.as_slice()),
            ],
            None,
          )
        };
        assert_eq!(held, filed, "{what}, pictures");
        assert_eq!(
          beside_delay(&finished),
          report.as_slice(),
          "{what}, pictures"
        );
      }
    }
  }
  // A version 2.3 tag the library skips: none of it handed over, and only
  // the skipping named, not the string it would have misread.
  let text = [new(b"TIT2", "\u{FEFF}ÿà")];
  let tag = Id3v2::new()
    .with_version(v3)
    .with_unsynchronisation(true)
    .with_text(&text);
  let (stream, finished) = write(
    &Options::new(Layer::III).with_id3v2(tag),
    frames.iter().map(Vec::as_slice),
    |_| {},
  );
  let read = corpus.mpg123_tags(&corpus.put("b9-mark-skipped.mp3", &stream));
  assert!(none(&read), "{read:?}");
  let report = beside_delay(&finished);
  assert!(report.contains(&Uncarried::Id3v2Skipped), "{report:?}");
  assert!(
    !report
      .iter()
      .any(|line| matches!(line, Uncarried::Id3v2ByteOrderMark { .. })),
    "{report:?}"
  );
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
        // Of a BMP's signature: a picture of no format is refused.
        let mut data = b"BM".to_vec();
        data.extend((0..next(200)).map(|_| match next(6) {
          0 | 1 => 0xFF,
          2 => 0,
          3 => 0xE0 + next(32) as u8,
          4 => b'T',
          _ => next(256) as u8,
        }));
        data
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
        Picture::new(data)
          .with_kind(PictureType::FrontCover)
          .with_description(descriptions[index.min(1)])
      })
      .collect();
    if text.is_empty() && chapters.is_empty() && pictures.is_empty() {
      continue;
    }
    // Two front covers of one description are refused: one, then.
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
    let report = beside_delay(&finished);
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
/// descriptions, the two file icons, once each, and — which the format
/// does not allow, and FFmpeg writes — a back cover and an artist of no
/// description, both: FFprobe reads six attached pictures, each with its
/// description and its type, libmpg123 hands over the same six, and the
/// report is empty. (The `id3` crate keeps one picture of a type, so it
/// cannot read the two covers back: FFmpeg's reader can.) Two pictures of
/// one type and one description, or two icons of one type, are refused at
/// open.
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
    Picture::new(&png)
      .with_kind(kind)
      .with_description(description)
  };
  let pictures = [
    picture(PictureType::FrontCover, "front"),
    picture(PictureType::FrontCover, "front, inside"),
    picture(PictureType::FileIcon, "icon"),
    picture(PictureType::OtherFileIcon, "other icon"),
    picture(PictureType::BackCover, ""),
    picture(PictureType::Artist, ""),
  ];
  let options = Options::new(Layer::III).with_id3v2(Id3v2::new().with_pictures(&pictures));
  let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  assert!(
    beside_delay(&finished).is_empty(),
    "{:?}",
    finished.report()
  );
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
      ("", "Cover (back)"),
      ("", "Artist/performer"),
    ]
    .map(|(title, kind)| (title.to_owned(), kind.to_owned()))
  );

  // As FFmpeg's muxer writes a front and a back cover nobody described.
  let cover =
    |index: usize, kind: &str| [format!("-metadata:s:v:{index}"), format!("comment={kind}")];
  let (front, back) = (cover(0, "Cover (front)"), cover(1, "Cover (back)"));
  let sound = "sine=frequency=440:sample_rate=44100:duration=1";
  let mut args = vec![
    "-f", "lavfi", "-i", sound, "-i", "icon.png", "-i", "icon.png",
  ];
  args.extend([
    "-map",
    "0",
    "-map",
    "1",
    "-map",
    "2",
    "-c:a",
    "libmp3lame",
    "-c:v",
    "copy",
  ]);
  args.extend(front.iter().chain(&back).map(String::as_str));
  args.push("covers.mp3");
  corpus.ffmpeg(&args);
  let theirs = std::fs::read(corpus.path("covers.mp3")).expect("FFmpeg's file");
  let theirs = OwnedTag::read(Parsed::read(&theirs).id3v2, ChapterSizes::Plain);
  let covers: Vec<(u8, &str)> = theirs
    .frames
    .iter()
    .filter_map(|frame| match frame {
      OwnedFrame::Picture {
        kind, description, ..
      } => Some((*kind, description.as_str())),
      _ => None,
    })
    .collect();
  assert_eq!(covers, [(3, ""), (4, "")]);

  let handed = corpus.mpg123_tags(&corpus.path("pictures.mp3"));
  let handed: Vec<(u8, Vec<u8>)> = handed
    .v2
    .expect("the tag")
    .pictures
    .into_iter()
    .map(|held| {
      let end = held.description.iter().position(|&byte| byte == 0);
      let end = end.unwrap_or(held.description.len());
      (held.kind, held.description[..end].to_vec())
    })
    .collect();
  assert_eq!(
    handed,
    pictures.map(|given| (given.kind().byte(), given.description().as_bytes().to_vec()))
  );

  for (pictures, refusal) in [
    (
      [
        picture(PictureType::BackCover, ""),
        picture(PictureType::BackCover, ""),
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

/// A PNG of `side` by `side` pixels, as FFmpeg's encoder makes it.
fn png(corpus: &Corpus, side: u32) -> Vec<u8> {
  let name = format!("{side}.png");
  corpus.ffmpeg(&[
    "-f",
    "lavfi",
    "-i",
    &format!("testsrc2=size={side}x{side}:rate=1"),
    "-frames:v",
    "1",
    "-c:v",
    "png",
    &name,
  ]);
  std::fs::read(corpus.path(&name)).expect("the PNG")
}

/// The picture types of ID3v2.4 §4.14 — ID3v2.3 §4.15's the same — each
/// its byte and its name there, which FFmpeg states as the picture's
/// comment (`ff_id3v2_picture_types`, `id3v2.c` 112–134): written out
/// here from the format, not taken from the crate.
const PICTURE_TYPES: [(PictureType, u8, &str); 21] = [
  (PictureType::Other, 0x00, "Other"),
  (PictureType::FileIcon, 0x01, "32x32 pixels 'file icon'"),
  (PictureType::OtherFileIcon, 0x02, "Other file icon"),
  (PictureType::FrontCover, 0x03, "Cover (front)"),
  (PictureType::BackCover, 0x04, "Cover (back)"),
  (PictureType::Leaflet, 0x05, "Leaflet page"),
  (PictureType::Media, 0x06, "Media (e.g. label side of CD)"),
  (
    PictureType::LeadArtist,
    0x07,
    "Lead artist/lead performer/soloist",
  ),
  (PictureType::Artist, 0x08, "Artist/performer"),
  (PictureType::Conductor, 0x09, "Conductor"),
  (PictureType::Band, 0x0A, "Band/Orchestra"),
  (PictureType::Composer, 0x0B, "Composer"),
  (PictureType::Lyricist, 0x0C, "Lyricist/text writer"),
  (PictureType::RecordingLocation, 0x0D, "Recording Location"),
  (PictureType::DuringRecording, 0x0E, "During recording"),
  (PictureType::DuringPerformance, 0x0F, "During performance"),
  (
    PictureType::ScreenCapture,
    0x10,
    "Movie/video screen capture",
  ),
  (
    PictureType::BrightColouredFish,
    0x11,
    "A bright coloured fish",
  ),
  (PictureType::Illustration, 0x12, "Illustration"),
  (PictureType::BandLogo, 0x13, "Band/artist logotype"),
  (
    PictureType::PublisherLogo,
    0x14,
    "Publisher/Studio logotype",
  ),
];

/// **B10 — each of the 21 picture types is the format's byte on disk, and
/// the kind each reader names.** A tag of one picture of each type, in
/// either version, each its own bytes and description: the `APIC`
/// frames hold the type bytes of ID3v2.4 §4.14, read apart here; FFmpeg
/// attaches each picture's very bytes, titled by its description and
/// commented by the format's name of that byte; libmpg123 hands each
/// over with that byte. The table is the format's, written out apart from
/// the crate's own: a writer that swaps two types' bytes fails here.
#[test]
#[ignore = "requires the ffmpeg CLI, avformat-tags and mpg123-tags"]
fn b10_each_picture_type_is_the_formats_byte_to_both_readers() {
  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  let icon = png(&corpus, 32);
  // The file icon a 32 by 32 PNG, as the format asks; every other its own
  // bytes.
  let data: Vec<Vec<u8>> = PICTURE_TYPES
    .iter()
    .map(|&(_, byte, _)| {
      let mut data = icon.clone();
      if byte != 1 {
        data.push(byte);
      }
      data
    })
    .collect();
  let descriptions: Vec<String> = PICTURE_TYPES
    .iter()
    .map(|(_, byte, _)| format!("type {byte}"))
    .collect();
  for version in [Id3v2Version::V3, Id3v2Version::V4] {
    let pictures: Vec<Picture<'_>> = PICTURE_TYPES
      .iter()
      .zip(&data)
      .zip(&descriptions)
      .map(|((&(kind, ..), data), description)| {
        Picture::new(data)
          .with_kind(kind)
          .with_description(description)
      })
      .collect();
    let tag = Id3v2::new().with_version(version).with_pictures(&pictures);
    let options = Options::new(Layer::III).with_id3v2(tag);
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    assert!(
      beside_delay(&finished).is_empty(),
      "{version:?}: {:?}",
      finished.report()
    );

    // On disk: the format's bytes.
    let held = OwnedTag::read(Parsed::read(&stream).id3v2, ChapterSizes::Plain);
    let on_disk: Vec<(u8, &str, &[u8])> = held
      .frames
      .iter()
      .filter_map(|frame| match frame {
        OwnedFrame::Picture {
          kind,
          description,
          data,
          ..
        } => Some((*kind, description.as_str(), data.as_slice())),
        _ => None,
      })
      .collect();
    let expected: Vec<(u8, &str, &[u8])> = PICTURE_TYPES
      .iter()
      .zip(&descriptions)
      .zip(&data)
      .map(|((&(_, byte, _), description), data)| (byte, description.as_str(), data.as_slice()))
      .collect();
    assert_eq!(on_disk, expected, "{version:?}");

    // FFmpeg: each picture's bytes, its description and the format's
    // name of its byte.
    type Attached<'a> = (Option<&'a [u8]>, Option<&'a [u8]>, &'a [u8]);
    let file = corpus.put("b10.mp3", &stream);
    let read = corpus.avformat_tags(&file);
    let attached: Vec<Attached<'_>> = read
      .pictures()
      .map(|stream| {
        (
          stream.get("title"),
          stream.get("comment"),
          stream.picture.as_slice(),
        )
      })
      .collect();
    let expected: Vec<Attached<'_>> = PICTURE_TYPES
      .iter()
      .zip(&descriptions)
      .zip(&data)
      .map(|((&(_, _, name), description), data)| {
        (
          Some(description.as_bytes()),
          Some(name.as_bytes()),
          data.as_slice(),
        )
      })
      .collect();
    assert_eq!(attached, expected, "{version:?}: FFmpeg");

    // libmpg123: each picture's byte and bytes.
    let read = corpus.mpg123_tags(&file);
    let handed: Vec<(u8, &[u8])> = read
      .v2
      .as_ref()
      .expect("the tag")
      .pictures
      .iter()
      .map(|picture| (picture.kind, picture.data.as_slice()))
      .collect();
    let expected: Vec<(u8, &[u8])> = PICTURE_TYPES
      .iter()
      .zip(&data)
      .map(|(&(_, byte, _), data)| (byte, data.as_slice()))
      .collect();
    assert_eq!(handed, expected, "{version:?}: libmpg123");
  }
}

/// Bytes that open with each signature the crate names a MIME type by,
/// that MIME type, and the codec FFmpeg gives a picture of it
/// (`ff_id3v2_mime_tags`, `libavformat/id3v2.c` 136–148 in FFmpeg 9.0.1).
const FORMATS: [(&[u8], &str, &str); 10] = [
  (b"\xFF\xD8\xFF\xE0 a JPEG", "image/jpeg", "mjpeg"),
  (b"\x89PNG\r\n\x1a\n a PNG", "image/png", "png"),
  (b"GIF87a a GIF", "image/gif", "gif"),
  (b"GIF89a a GIF", "image/gif", "gif"),
  (b"BM a BMP", "image/bmp", "bmp"),
  (b"II*\0 a TIFF", "image/tiff", "tiff"),
  (b"MM\0* a TIFF", "image/tiff", "tiff"),
  (b"RIFF\x04\0\0\0WEBP a WebP", "image/webp", "webp"),
  (b"\xFF\x0A a codestream", "image/jxl", "jpegxl"),
  (b"\0\0\0\x0CJXL \r\n\x87\n a box", "image/jxl", "jpegxl"),
];

/// **B11 — a picture is handed over of the type its bytes are, and its
/// description as given or reported; one no reader would attach is
/// refused.** Of each format FFmpeg reads an attached picture of, the
/// frame names the MIME type the bytes are of, so libavformat's API hands
/// over the codec of that format and the very bytes, titled by the
/// description, and libmpg123 the MIME type, the bytes and the
/// description. A description that ends in spaces FFmpeg titles without
/// them (`rstrip_spaces`, `id3v2.c` 605–610, 689), and one of spaces
/// alone not at all, while libmpg123 hands it over whole: the report names
/// it ([`Uncarried::Id3v2DescriptionTrimmed`]). An SVG, the URL of the
/// format's link and no byte at all, none of which FFmpeg attaches
/// (646–660, 684), and a file icon that is not a 32 by 32 PNG — of 16 by
/// 16 — are refused at open, by name; the 32 by 32 icon is taken, and
/// FFmpeg names its kind.
#[test]
#[ignore = "requires the ffmpeg CLI, avformat-tags and mpg123-tags"]
fn b11_a_picture_is_typed_by_its_bytes_and_titled_or_reported() {
  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  let cover = png(&corpus, 32);
  let small = png(&corpus, 16);
  let cover = cover.as_slice();
  let typed = FORMATS.map(|(data, mime_type, codec)| (data, mime_type, codec, "Cover", false));
  let described = [
    (cover, "image/png", "png", "Cover", false),
    (cover, "image/png", "png", "", false),
    (cover, "image/png", "png", " Co ver", false),
    (cover, "image/png", "png", "Cover  ", true),
    (cover, "image/png", "png", "  ", true),
  ];
  for (data, mime_type, codec, description, trimmed) in typed.into_iter().chain(described) {
    for version in [Id3v2Version::V3, Id3v2Version::V4] {
      let what = format!("{version:?}, {mime_type}, {description:?}");
      let pictures = [Picture::new(data)
        .with_kind(PictureType::FrontCover)
        .with_description(description)];
      let tag = Id3v2::new().with_version(version).with_pictures(&pictures);
      let (stream, finished) = write(
        &Options::new(Layer::III).with_id3v2(tag),
        frames.iter().map(Vec::as_slice),
        |_| {},
      );
      let named = trimmed.then_some(Uncarried::Id3v2DescriptionTrimmed { picture: 0 });
      assert_eq!(beside_delay(&finished), named.as_slice(), "{what}");
      let file = corpus.put("b11.mp3", &stream);
      let read = corpus.avformat_tags(&file);
      let held: Vec<_> = read.pictures().collect();
      let [held] = held[..] else {
        panic!("{what}: FFmpeg reads {} pictures", held.len());
      };
      let title = description.trim_end_matches(' ');
      let title = (!title.is_empty()).then_some(title.as_bytes());
      assert_eq!(
        (&held.codec[..], held.get("title"), &held.picture[..]),
        (codec.as_bytes(), title, data),
        "{what}: FFmpeg"
      );
      // libmpg123: whole, its description untrimmed.
      let read = corpus.mpg123_tags(&file);
      let handed: Vec<(Vec<u8>, Vec<u8>, &[u8])> = read
        .v2
        .as_ref()
        .expect("the tag")
        .pictures
        .iter()
        .map(|picture| {
          (
            c_string(&picture.mime_type),
            c_string(&picture.description),
            picture.data.as_slice(),
          )
        })
        .collect();
      assert_eq!(
        handed,
        [(mime_type.into(), description.into(), data)],
        "{what}: libmpg123"
      );
    }
  }

  // Refused: a picture of no format, and an icon of 16 by 16.
  let open = |pictures: &[Picture<'_>]| {
    let options = Options::new(Layer::III).with_id3v2(Id3v2::new().with_pictures(pictures));
    Writer::open(&options).map(|_| ())
  };
  for data in [
    &b""[..],
    br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"/>"#,
    b"https://example.org/cover.png",
  ] {
    for kind in [PictureType::FrontCover, PictureType::FileIcon] {
      assert_eq!(
        open(&[Picture::new(data).with_kind(kind)]),
        Err(OpenError::Id3v2(Id3v2Refusal::PictureFormat { picture: 0 }))
      );
    }
  }
  assert_eq!(
    open(&[Picture::new(&small).with_kind(PictureType::FileIcon)]),
    Err(OpenError::Id3v2(Id3v2Refusal::FileIcon { picture: 0 }))
  );
  // The 16 by 16 PNG as any other kind, and the 32 by 32 as the icon.
  let pictures = [
    Picture::new(&small)
      .with_kind(PictureType::OtherFileIcon)
      .with_description("small"),
    Picture::new(cover)
      .with_kind(PictureType::FileIcon)
      .with_description("icon"),
  ];
  let options = Options::new(Layer::III).with_id3v2(Id3v2::new().with_pictures(&pictures));
  let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  assert!(
    beside_delay(&finished).is_empty(),
    "{:?}",
    finished.report()
  );
  let read = corpus.avformat_tags(&corpus.put("icon.mp3", &stream));
  let held: Vec<(Option<&[u8]>, &[u8])> = read
    .pictures()
    .map(|stream| (stream.get("comment"), stream.picture.as_slice()))
    .collect();
  assert_eq!(
    held,
    [
      (Some(&b"Other file icon"[..]), &small[..]),
      (Some(&b"32x32 pixels 'file icon'"[..]), cover),
    ]
  );
}

/// What an application reads of a string libmpg123 holds with the
/// terminator the frame gave it: a C string.
fn c_string(bytes: &[u8]) -> Vec<u8> {
  let end = bytes.iter().position(|&byte| byte == 0);
  bytes[..end.unwrap_or(bytes.len())].to_vec()
}

/// **B12 — a genre FFmpeg renames by its number is reported, and one of a
/// number past `int` is reported whatever FFmpeg makes of it.** FFmpeg
/// reads a `TCON` that opens with a number by `sscanf`'s `%d` into an
/// `unsigned` (`read_ttag`, `id3v2.c` 356–360): of a number C's `int`
/// holds, the genre of that index where it is one — the number alone, or
/// within parentheses, as a text that opens with it — and the report names
/// it exactly where FFmpeg reads otherwise than written. Of a number past `int`, the
/// conversion is not C's to define — FFmpeg 9.0.1 on macOS names
/// `4294967313foo` and `-4294967279tail` `Rock`, and hands `4294967500` and
/// twenty-five nines over as written — and the report names every such
/// genre as one FFmpeg may rename, whatever this FFmpeg reads.
#[test]
#[ignore = "requires the ffmpeg CLI and avformat-tags"]
fn b12_a_genre_ffmpeg_renames_by_its_number_is_reported() {
  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  // Each genre, and whether it is of a number past `int`.
  for (genre, past_int) in [
    ("4294967313foo", true),
    ("-4294967279tail", true),
    ("(4294967313)", true),
    ("4294967313", true),
    ("99999999999999999999x", true),
    ("2147483648x", true),
    ("-2147483649x", true),
    ("4294967500", true),
    ("9999999999999999999999999", true),
    ("17", false),
    ("(17)", false),
    ("17tail", false),
    ("(17)tail", false),
    ("2147483647x", false),
    ("-2147483648x", false),
    ("192x", false),
    ("Rock", false),
  ] {
    let text = [TextFrame::new(FrameId::TCON, genre)];
    let options = Options::new(Layer::III).with_id3v2(Id3v2::new().with_text(&text));
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    let line = Uncarried::Id3v2GenreRenamed { at: Place::Text(0) };
    let named = finished.report().uncarried().contains(&line);
    assert!(line.to_string().contains("may"), "{line}");
    let read = corpus.avformat_tags(&corpus.put("b12.mp3", &stream));
    let read = read.get("genre").expect("a genre");
    let what = format!("{genre}: FFmpeg reads {:?}", String::from_utf8_lossy(read));
    if past_int {
      assert!(named, "{what}");
    } else {
      assert_eq!(named, read != genre.as_bytes(), "{what}");
    }
  }
}

/// **B13 — beside an ID3v2 tag that gives FFmpeg text, the ID3v1 tag is
/// written, and reported as FFmpeg reads none of it.** FFmpeg reads the
/// ID3v1 tag only where the ID3v2 tag gave it no metadata
/// (`mp3dec.c` 401–402). An ID3v1 title alone FFmpeg reads, and nothing
/// is named; beside a version 2.4 artist, of another key, FFmpeg reads
/// the artist and no title, libmpg123 hands over the ID3v1 title still,
/// and the report names the ID3v1 tag
/// ([`Uncarried::Id3v1Unread`]). An ID3v1 tag FFmpeg would read nothing
/// of — of no text, no track and genre 255 — is not named; one of a
/// genre alone is. And the review's, beside a title: a comment of 28
/// spaces then `ab`, no track written, whose last two bytes FFmpeg would
/// read of the tag alone — named, and libmpg123 hands it over — and of
/// the 28 spaces alone, which FFmpeg would read nothing of: not named.
#[test]
#[ignore = "requires the ffmpeg CLI, avformat-tags and mpg123-tags"]
fn b13_an_id3v1_tag_ffmpeg_reads_none_of_is_reported() {
  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  let artist = [TextFrame::new(FrameId::TPE1, "Artist")];
  let v1 = Id3v1::new().with_title("Only in v1");
  let v2 = Id3v2::new().with_text(&artist);

  let alone = Options::new(Layer::III).with_id3v1(v1);
  let (stream, finished) = write(&alone, frames.iter().map(Vec::as_slice), |_| {});
  assert!(
    beside_delay(&finished).is_empty(),
    "{:?}",
    finished.report()
  );
  let read = corpus.avformat_tags(&corpus.put("v1only.mp3", &stream));
  assert_eq!(read.get("title"), Some(&b"Only in v1"[..]));

  let both = alone.with_id3v2(v2);
  let (stream, finished) = write(&both, frames.iter().map(Vec::as_slice), |_| {});
  assert_eq!(beside_delay(&finished), [Uncarried::Id3v1Unread]);
  let file = corpus.put("both.mp3", &stream);
  let read = corpus.avformat_tags(&file);
  assert_eq!(read.get("artist"), Some(&b"Artist"[..]));
  assert_eq!(read.get("title"), None);
  let read = corpus.mpg123_tags(&file);
  let title = &read.v1.as_ref().expect("the ID3v1 tag").fields[0];
  assert_eq!(c_string(title), b"Only in v1");

  // Of nothing FFmpeg would read, nothing named; of a genre, named.
  for (v1, named) in [(Id3v1::new(), false), (Id3v1::new().with_genre(17), true)] {
    let options = Options::new(Layer::III).with_id3v2(v2).with_id3v1(v1);
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    assert_eq!(
      beside_delay(&finished),
      &[Uncarried::Id3v1Unread][..usize::from(named)],
      "{v1:?}"
    );
    let alone = Options::new(Layer::III).with_id3v1(v1);
    let (alone, _) = write(&alone, frames.iter().map(Vec::as_slice), |_| {});
    let read = corpus.avformat_tags(&corpus.put("alone.mp3", &alone));
    assert_eq!(read.get("genre").is_some(), named, "{v1:?}");
    let read = corpus.avformat_tags(&corpus.put("beside.mp3", &stream));
    assert_eq!(read.get("genre"), None, "{v1:?}");
  }

  let title = [TextFrame::new(FrameId::TIT2, "Title")];
  let spaced = "                            ab";
  assert_eq!(spaced.find('a'), Some(28));
  for (comment, named) in [(spaced, true), (spaced.split_at(28).0, false)] {
    let what = format!("{comment:?}");
    let v1 = Id3v1::new().with_comment(comment);
    let options = Options::new(Layer::III)
      .with_id3v2(Id3v2::new().with_text(&title))
      .with_id3v1(v1);
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
    assert_eq!(
      beside_delay(&finished),
      &[Uncarried::Id3v1Unread][..usize::from(named)],
      "{what}"
    );
    let file = corpus.put("comment.mp3", &stream);
    let read = corpus.avformat_tags(&file);
    assert_eq!(read.get("title"), Some(&b"Title"[..]), "{what}");
    assert_eq!(read.get("comment"), None, "{what}");
    let read = corpus.mpg123_tags(&file);
    let held = &read.v1.as_ref().expect("the ID3v1 tag").fields[4];
    assert_eq!(c_string(held), comment.as_bytes(), "{what}");
    let alone = Options::new(Layer::III).with_id3v1(v1);
    let (alone, _) = write(&alone, frames.iter().map(Vec::as_slice), |_| {});
    let read = corpus.avformat_tags(&corpus.put("alone.mp3", &alone));
    assert_eq!(read.get("comment").is_some(), named, "{what}");
  }
}

/// **B14 — a list whose first value is empty, which libmpg123 drops, is
/// reported for libmpg123 apart from FFmpeg.** libmpg123 skips the zeros
/// a string opens with (`INT123_id3_to_utf8`, `id3.c`), so of a
/// version 2.4 list of an empty value and `second` it hands over the six
/// bytes of `second`, of a `TXXX` as of a text frame; FFmpeg reads the
/// first value, the empty one. The report names libmpg123's loss
/// ([`Uncarried::Id3v2EmptyValuesDropped`]) beside FFmpeg's
/// ([`Uncarried::Id3v2ValuesUnread`]). A list of two values that are
/// not empty libmpg123 hands over whole, the two parted by a zero, and
/// only FFmpeg's loss is named.
///
/// And a `TXXX` of one empty value, which ends at its description's
/// terminator in version 2.4's UTF-8 and 2.3's ISO-8859-1, beside a
/// title: libmpg123 hands over no `TXXX` of it (`next_text`,
/// `process_extra`, `id3.c` 418–451, 723–729), and the report names it
/// ([`Uncarried::Id3v2EmptyValuesDropped`]), described `custom` in
/// either version, or of no description in 2.4. Described `cüstom` in
/// 2.3, of UTF-16, the value is its byte order mark, which libmpg123
/// hands over as the empty value, and nothing is named; nor of the
/// value `v` in any of them. FFmpeg reads each as written.
#[test]
#[ignore = "requires the ffmpeg CLI, avformat-tags and mpg123-tags"]
fn b14_a_list_libmpg123_drops_the_empty_first_value_of_is_reported() {
  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  for (values, handed) in [
    (["", "second"], &b"second"[..]),
    (["first", "second"], &b"first\0second"[..]),
  ] {
    let what = format!("{values:?}");
    let dropped = values[0].is_empty();
    for user in [true, false] {
      let text = [if user {
        TextFrame::user_list("custom", &values)
      } else {
        TextFrame::list(FrameId::TPE1, &values)
      }];
      let options = Options::new(Layer::III).with_id3v2(Id3v2::new().with_text(&text));
      let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
      let at = Place::Text(0);
      let mut expected = vec![Uncarried::Id3v2ValuesUnread { at }];
      if dropped {
        if !user {
          // FFmpeg drops an empty artist (law B6).
          expected.insert(0, Uncarried::Id3v2EmptyText { at });
        }
        expected.push(Uncarried::Id3v2EmptyValuesDropped { at });
      }
      assert_eq!(beside_delay(&finished), expected, "{what}, {user}");
      let file = corpus.put("b14.mp3", &stream);
      let read = corpus.mpg123_tags(&file);
      let v2 = read.v2.as_ref().expect("the tag");
      let held = if user {
        v2.extra
          .iter()
          .find(|(description, _)| c_string(description) == b"custom")
          .map(|(_, text)| text.as_slice())
      } else {
        v2.text
          .iter()
          .find(|(id, _)| id == b"TPE1")
          .map(|(_, text)| text.as_slice())
      };
      assert_eq!(held, Some(handed), "{what}, {user}: libmpg123");
      let read = corpus.avformat_tags(&file);
      let key = if user { "custom" } else { "artist" };
      let first = Some(values[0].as_bytes()).filter(|first| user || !first.is_empty());
      assert_eq!(read.get(key), first, "{what}, {user}: FFmpeg");
    }
  }

  // The review's: a `TXXX` of one empty value beside a title.
  let title = TextFrame::new(FrameId::TIT2, "Title");
  for (name, version, description, dropped) in [
    ("empty-v4", Id3v2Version::V4, "custom", true),
    ("empty-v3", Id3v2Version::V3, "custom", true),
    ("empty-v4-nodesc", Id3v2Version::V4, "", true),
    ("empty-v3-utf16", Id3v2Version::V3, "c\u{fc}stom", false),
  ] {
    for value in ["", "v"] {
      let what = format!("{name}, {value:?}");
      let text = [title, TextFrame::user(description, value)];
      let tag = Id3v2::new().with_version(version).with_text(&text);
      let options = Options::new(Layer::III).with_id3v2(tag);
      let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
      let lost = dropped && value.is_empty();
      assert_eq!(
        beside_delay(&finished),
        &[Uncarried::Id3v2EmptyValuesDropped { at: Place::Text(1) }][..usize::from(lost)],
        "{what}"
      );
      let file = corpus.put("b14.mp3", &stream);
      let read = corpus.mpg123_tags(&file);
      let v2 = read.v2.as_ref().expect("the tag");
      assert_eq!(v2.fields[0].as_deref(), Some(&b"Title"[..]), "{what}");
      let extra: Vec<(Vec<u8>, &[u8])> = v2
        .extra
        .iter()
        .map(|(description, text)| (c_string(description), text.as_slice()))
        .collect();
      let handed = [(description.as_bytes().to_vec(), value.as_bytes())];
      assert_eq!(extra, &handed[..usize::from(!lost)], "{what}: libmpg123");
      let read = corpus.avformat_tags(&file);
      assert_eq!(read.get("title"), Some(&b"Title"[..]), "{what}");
      assert_eq!(
        read.get(description),
        Some(value.as_bytes()),
        "{what}: FFmpeg"
      );
    }
  }
}

/// **B15 — chapters are written, and reported as libmpg123's API hands
/// over none.** `mpg123_id3v2` has no member for a chapter
/// (`mpg123.h`). A chapter of 0 to 500 ms titled `Chapter`: FFmpeg reads
/// its span and title; libmpg123 hands over no text of it; the report
/// names the chapters ([`Uncarried::Id3v2ChaptersUnread`]). A tag of a
/// title and no chapter names nothing.
#[test]
#[ignore = "requires the ffmpeg CLI, avformat-tags and mpg123-tags"]
fn b15_chapters_libmpg123_hands_over_none_of_are_reported() {
  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  let title = [TextFrame::new(FrameId::TIT2, "Chapter")];
  let chapters = [Chapter::new(0, 500, &title)];
  let options = Options::new(Layer::III).with_id3v2(Id3v2::new().with_chapters(&chapters));
  let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  assert_eq!(beside_delay(&finished), [Uncarried::Id3v2ChaptersUnread]);
  let file = corpus.put("chapter.mp3", &stream);
  let read = corpus.avformat_tags(&file);
  assert_eq!(read.chapters.len(), 1);
  let chapter = &read.chapters[0];
  assert_eq!(
    (chapter.start, chapter.end, chapter.time_base),
    (0, 500, (1, 1000))
  );
  assert_eq!(chapter.get("title"), Some(&b"Chapter"[..]));
  let read = corpus.mpg123_tags(&file);
  if let Some(v2) = &read.v2 {
    assert!(
      v2.text.is_empty() && v2.fields.iter().all(Option::is_none),
      "{v2:?}"
    );
  }

  let options = Options::new(Layer::III).with_id3v2(Id3v2::new().with_text(&title));
  let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  assert!(
    beside_delay(&finished).is_empty(),
    "{:?}",
    finished.report()
  );
  let read = corpus.mpg123_tags(&corpus.put("title.mp3", &stream));
  assert_eq!(
    read.v2.expect("the tag").fields[0].as_deref(),
    Some(&b"Chapter"[..])
  );
}

/// **B16 — the encoder string, the gain and the peak FFmpeg's API hands
/// over are the ones given, or refused, or reported.** FFmpeg reads the
/// encoder string as a C string (`mp3dec.c` 295): one of a zero before
/// other bytes is refused by name, and one of zeros after its name reads
/// as the name. Of the gain, FFmpeg's `AVReplayGain` of the stream's
/// coded side data holds the written tenths of a decibel: ±51.1 dB
/// exactly at the field's ends, a gain past them refused before any
/// division, and one past its tenth written cut and reported
/// ([`Uncarried::ReplayGainCut`]) — the track's or the album's, each of
/// its own. Of the peak, FFmpeg rescales the
/// field's 2²³ of full scale to its 100,000 (`mp3dec.c` 224–225),
/// rounding to the nearest: half scale reads 50,000; a peak of 42 reads
/// 1, its documented precision, and is not named; one of 41 or 1 reads
/// 0, which the API takes for unknown, and the report names it
/// ([`Uncarried::ReplayGainPeakUnread`]).
#[test]
#[ignore = "requires the ffmpeg CLI and avformat-tags"]
fn b16_the_encoder_gain_and_peak_ffmpeg_reads_are_given_or_reported() {
  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  assert_eq!(
    Encoder::new(b"LAME\0TAIL"),
    Err(mpegoat::LameRefusal::EncoderNul { at: 4 })
  );
  for microbels in [5_110_001, 5_119_999, -5_110_001, -5_119_999] {
    assert_eq!(
      Gain::from_microbels(microbels),
      Err(mpegoat::LameRefusal::GainMicrobels { microbels })
    );
  }
  let side_data = |encoder: Encoder, gain: Option<ReplayGain>| {
    let options = Options::new(Layer::III).with_encoder(encoder);
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |writer| {
      if let Some(gain) = gain {
        writer.set_replay_gain(gain);
      }
    });
    let read = corpus.avformat_tags(&corpus.put("b16.mp3", &stream));
    let audio = read.streams[0].clone();
    (audio, beside_delay(&finished))
  };
  let (audio, _) = side_data(Encoder::new(b"LAME\0\0").unwrap(), None);
  assert_eq!(audio.get("encoder"), Some(&b"LAME"[..]));

  let peak_unread = Uncarried::ReplayGainPeakUnread {
    reader: Reader::Ffmpeg,
  };
  // The gain, in hundred-thousandths of a decibel: the read, and the cut
  // reported.
  for (microbels, read, cut) in [
    (5_110_000, 5_110_000, 0),
    (-5_110_000, -5_110_000, 0),
    (123_456, 120_000, 3_456),
    (-649_999, -640_000, -9_999),
  ] {
    let gain = ReplayGain::new().with_track(Gain::from_microbels(microbels).unwrap());
    let (audio, report) = side_data(Encoder::LAVF, Some(gain));
    let side = audio.replay_gain.expect("the replay gain");
    assert_eq!(side.track_gain, read, "{microbels}");
    let named = report
      .iter()
      .find(|line| matches!(line, Uncarried::ReplayGainCut { .. }));
    let cut_line = Uncarried::ReplayGainCut {
      track: cut,
      album: 0,
    };
    assert_eq!(named, (cut != 0).then_some(&cut_line), "{microbels}");
  }
  // The album's gain beside the track's of a whole tenth: its cut named
  // of the album alone.
  for (microbels, read, cut) in [(123_456, 120_000, 3_456), (-649_999, -640_000, -9_999)] {
    let gain = ReplayGain::new()
      .with_track(Gain::from_microbels(100_000).unwrap())
      .with_album(Gain::from_microbels(microbels).unwrap());
    let (audio, report) = side_data(Encoder::LAVF, Some(gain));
    let side = audio.replay_gain.expect("the replay gain");
    assert_eq!(
      (side.track_gain, side.album_gain),
      (100_000, read),
      "{microbels}"
    );
    let named = report
      .iter()
      .find(|line| matches!(line, Uncarried::ReplayGainCut { .. }));
    let cut_line = Uncarried::ReplayGainCut {
      track: 0,
      album: cut,
    };
    assert_eq!(named, Some(&cut_line), "{microbels}");
  }
  // The peak, beside a gain of a decibel.
  for (peak, read) in [(1, 0), (41, 0), (42, 1), (1_000, 12), (1 << 22, 50_000)] {
    let gain = ReplayGain::new()
      .with_track(Gain::from_microbels(100_000).unwrap())
      .with_peak(peak);
    let (audio, report) = side_data(Encoder::LAVF, Some(gain));
    let side = audio.replay_gain.expect("the replay gain");
    assert_eq!(
      (side.track_gain, side.track_peak),
      (100_000, read),
      "{peak}"
    );
    assert_eq!(
      report.contains(&peak_unread),
      read == 0,
      "{peak}: {report:?}"
    );
  }
}

/// **B17 — the tags libmpg123 hands over are the file's at its end.**
/// libmpg123 reads an ID3v2 tag wherever it meets one, and holds the
/// last: of two streams one after the other, the first tagged with an
/// artist and the second with a genre, decoded to the track's end
/// (`MPG123_DONE`), it hands over the genre and no artist — where
/// stopped at its first decoded byte it would hand over the artist. The
/// helper every libmpg123 law reads by decodes to the end
/// ([`Corpus::mpg123_tags`]).
#[test]
#[ignore = "requires the ffmpeg CLI and mpg123-tags"]
fn b17_the_tags_libmpg123_hands_over_are_the_files_at_its_end() {
  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  let artist = [TextFrame::new(FrameId::TPE1, "Artist")];
  let genre = [TextFrame::new(FrameId::TCON, "Rock")];
  let segment = |text: &[TextFrame<'_>], frames: &[Vec<u8>]| {
    let options = Options::new(Layer::III)
      .with_sink(Sink::Unseekable)
      .with_id3v2(Id3v2::new().with_text(text));
    write(&options, frames.iter().map(Vec::as_slice), |_| {}).0
  };
  let mut file = segment(&artist, &frames[..10]);
  file.extend_from_slice(&segment(&genre, &frames[10..20]));
  let file = corpus.put("midstream.mp3", &file);
  let decoded = corpus.mpg123_decoded(&file);
  assert_eq!(decoded.end, support::MPG123_DONE);
  assert_eq!(decoded.pcm, 20 * 1152 * 2 * 2);
  let v2 = corpus.mpg123_tags(&file).v2.expect("a tag");
  // The title, the artist, the album, the year, the genre, the comment.
  assert_eq!(v2.fields[1], None, "the first segment's artist");
  assert_eq!(v2.fields[4].as_deref(), Some(&b"Rock"[..]));
}

/// A free format layer I frame, MPEG-1 at 44.1 kHz, of one channel: 104
/// four-byte slots, and a slot more where `padded`, of which the last
/// three bytes are `slot`. Its first subband is coded of four-bit samples
/// told apart by `seed`, so that each frame's audio is its own; the rest
/// of the frame is zeros.
fn layer_one(seed: usize, padded: bool, slot: [u8; 3]) -> Vec<u8> {
  let mut frame = vec![0; 416 + 4 * padded as usize];
  frame[..4].copy_from_slice(&[0xFF, 0xFF, (padded as u8) << 1, 0xC0]);
  // The allocation, four bits a subband: the first's 3, of samples of
  // four bits, and none other's.
  frame[4] = 0x30;
  // After the 32 allocations: the first subband's scalefactor, of six
  // bits, then its 12 samples, none of four ones.
  let mut coded: u64 = 10;
  for sample in 0..12 {
    coded = coded << 4 | ((seed * 7 + sample * 5) % 15) as u64;
  }
  frame[20..28].copy_from_slice(&(coded << (64 - 6 - 48)).to_be_bytes());
  if padded {
    let len = frame.len();
    frame[len - 3..].copy_from_slice(&slot);
  }
  frame
}

/// **B19 — libmpg123 decodes a free format layer I stream as its frames
/// unpadded, or the report names the stream as one it finds no spacing
/// of.** libmpg123 counts a frame's padding a byte to the first frame's
/// length (`parse.c` 847, 864 in mpg123 1.34.1), and a layer I slot is
/// four. Of 64 frames of audio, written into either sink: unpadded, and
/// padded every one, it decodes the samples of the frames unpadded — to
/// the stream's end, every sample, each frame's those of the frames
/// unpadded. Padded by turns, of slots of zeros or of slots ending in
/// bytes it reads as a layer II header, and unpadded after a padded
/// first, it decodes other samples — of every frame, of fewer, or of
/// more — and the report names [`Uncarried::Unsynced`]. Each judged by
/// libmpg123's API: the end and the samples an application gets, and
/// each frame's audio.
#[test]
#[ignore = "requires mpg123-tags"]
fn b19_a_layer_one_stream_libmpg123_counts_the_padding_of_is_reported() {
  let corpus = Corpus::new();
  let zeros = [0, 0, 0];
  let stream = |padded: fn(usize) -> bool, slot: [u8; 3]| -> Vec<Vec<u8>> {
    (0..64)
      .map(|index| layer_one(index, padded(index), slot))
      .collect()
  };
  let whole = 64 * 384 * 2;
  let cases: [(&str, Vec<Vec<u8>>, bool); 6] = [
    ("unpadded", stream(|_| false, zeros), false),
    ("padded", stream(|_| true, zeros), false),
    (
      "padded by turns",
      stream(|index| index % 2 == 1, zeros),
      true,
    ),
    (
      "padded by turns, the slots ending in a layer II header",
      stream(|index| index % 2 == 1, [0xFF, 0xFD, 0x00]),
      true,
    ),
    ("the first padded", stream(|index| index == 0, zeros), true),
    (
      "the first padded, then by turns",
      stream(|index| index % 2 == 0, zeros),
      true,
    ),
  ];
  let mut heard = None;
  for (name, frames, unsynced) in &cases {
    for sink in [Sink::Seekable, Sink::Unseekable] {
      let what = format!("{name}, {sink:?}");
      let options = Options::new(Layer::I).with_sink(sink);
      let (written, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
      assert!(written == frames.concat(), "{what}: written as given");
      let file = corpus.put("b19.mp1", &written);
      let decoded = corpus.mpg123_decoded(&file);
      let samples = support::mpg123_audio(&corpus.mpg123_frames(&file));
      let reference = heard.get_or_insert_with(|| samples.clone());
      assert_eq!(
        beside_delay(&finished).contains(&Uncarried::Unsynced),
        *unsynced,
        "{what}: {:?}",
        finished.report()
      );
      if *unsynced {
        assert!(samples != *reference, "{what}: decoded as unpadded");
      } else {
        assert_eq!(
          (decoded.end, decoded.pcm),
          (support::MPG123_DONE, whole),
          "{what}"
        );
        assert!(samples == *reference, "{what}: decoded otherwise");
      }
    }
  }
  let heard = heard.expect("the first case");
  assert_eq!(heard.len(), 64);
  assert!(heard.iter().all(|frame| frame.bytes == 384 * 2));
}

/// **B20 — the length libmpg123 states of a stream is the samples
/// written: of layer III as soon as it opens, by the writer's Info frame;
/// of layer I and II after a scan, or decoding to the end — and before
/// either, a guess by the file's size, which the report names
/// ([`Uncarried::FrameCount`]).**
/// libmpg123 reads an Info frame of layer III alone (`parse.c` 618 in
/// mpg123 1.34.1), and of a stream it reads none of, `mpg123_length64`
/// "will guess based on file size if neither Info frame nor scan data
/// are present" (`mpg123.h`): the file's size by the first frame's
/// length, so of frames padded otherwise than the first, off — by 7, 1
/// and 58 samples below. `mpg123_scan`
/// stores "an accurate length value", and so does decoding to the
/// track's end. No writer gives libmpg123 a layer I or II stream's length
/// before a scan. Of frames of silence, each judged by libmpg123's API at open, after a scan and after
/// decoding:
///
/// - free format layer II of one channel, the first frame padded and the
///   three after it not, into a sink that seeks: a guess of 4601 samples,
///   of 4608;
/// - free format layer II, joint stereo, the second of two frames padded,
///   into one that does not: 2305, of 2304;
/// - layer II at 192 kbit/s and 44.1 kHz, of two channels, padded by
///   turns: 73786, of 73728;
/// - layer III at 128 kbit/s and 44.1 kHz, FFmpeg's encoder named and a
///   delay and a padding stated: at open, by the writer's Info frame, the
///   frames' samples less the delay and the padding.
#[test]
#[ignore = "requires mpg123-tags"]
fn b20_libmpg123s_length_is_the_samples_written_once_it_can_know_them() {
  let corpus = Corpus::new();
  let free = |mode: u8, padded: bool, len: usize| {
    let mut frame = vec![0; len];
    frame[..4].copy_from_slice(&[0xFF, 0xFD, (padded as u8) << 1, mode << 6]);
    frame
  };
  let (mono, joint) = (3, 1);
  // Of the bit rate of `index` in the layer's table, at 44.1 kHz (index
  // 0).
  let standard = |layer: Layer, index: u32, padded: bool| {
    silent(header(
      Version::Mpeg1,
      layer,
      index,
      0,
      padded,
      ChannelMode::Stereo,
    ))
  };
  let (delay, padding) = (576, 1105);
  // A free format stream's headers FFmpeg's probe reads none of (B22).
  const UNPROBED: Uncarried = Uncarried::LowProbeScore { chained: 0 };
  // Each case: its frames, the sink, the report, and the length
  // libmpg123 states at open.
  type Case<'a> = (&'a str, Layer, Vec<Vec<u8>>, Sink, &'a [Uncarried], i64);
  #[rustfmt::skip]
  let cases: [Case<'_>; 4] = [
    (
      "free format layer II, the first of four frames padded",
      Layer::II,
      vec![free(mono, true, 547), free(mono, false, 546), free(mono, false, 546), free(mono, false, 546)],
      Sink::Seekable, &[Uncarried::FrameCount, Uncarried::FreeFormat, UNPROBED, Uncarried::ShortStream { frames: 4 }], 4601,
    ),
    (
      "free format layer II, the second of two frames padded",
      Layer::II, vec![free(joint, false, 964), free(joint, true, 965)],
      Sink::Unseekable, &[Uncarried::FrameCount, Uncarried::FreeFormat, UNPROBED, Uncarried::ShortStream { frames: 2 }], 2305,
    ),
    (
      "layer II at 192 kbit/s, padded by turns",
      Layer::II, (0..64).map(|index| standard(Layer::II, 10, index % 2 == 1)).collect(),
      Sink::Seekable, &[Uncarried::FrameCount], 73786,
    ),
    (
      "layer III at 128 kbit/s, a delay and a padding stated",
      Layer::III, (0..20).map(|index| standard(Layer::III, 9, index % 2 == 1)).collect(),
      Sink::Seekable, &[], 20 * 1152 - delay - padding,
    ),
  ];
  for (name, layer, frames, sink, reported, opened) in &cases {
    let options = Options::new(*layer).with_sink(*sink);
    let options = match layer {
      Layer::III => options.with_encoder(Encoder::LAVF),
      _ => options,
    };
    let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |writer| {
      if *layer == Layer::III {
        writer.set_gapless(Gapless::new(delay as u32, padding as u32).unwrap());
      }
    });
    assert!(stream.ends_with(&frames.concat()), "{name}");
    assert_eq!(beside_delay(&finished), *reported, "{name}");
    let file = corpus.put("b20.mp2", &stream);
    let decoded = corpus.mpg123_decoded(&file);
    let channels = if frames[0][3] >> 6 == 3 { 1 } else { 2 };
    let written = match layer {
      Layer::III => frames.len() as i64 * 1152 - delay - padding,
      _ => frames.len() as i64 * 1152,
    };
    assert_eq!(decoded.end, support::MPG123_DONE, "{name}");
    assert_eq!((decoded.pcm / (2 * channels)) as i64, written, "{name}");
    assert_eq!(
      decoded.length,
      Mpg123Length {
        opened: *opened,
        scanned: Some(written),
        decoded: written,
      },
      "{name}"
    );
  }
}

/// **B21 — a stream the patch never reaches reads back the samples
/// written, in both readers, by every path they read a file by: of every
/// version, one channel and two, a constant bit rate and a variable one,
/// a CRC after each header or none, and free format in libmpg123.** Its
/// Xing frame stays as reserved — an `Info` frame of no flag and no
/// count, its original bit set against the first frame's — in two files:
/// one another handle wrote a byte to before `finish`, which answers so and
/// writes nothing more; and one cut before `finish`, its sink taken back
/// without it — each of a stream that owes an ID3v1 tag, which neither
/// gets, and again behind an ID3v2 tag too, which moves the reserved frame
/// and the frames after it by its length. Of every stream, the reserved
/// header
/// differs from the first frame's in what FFmpeg compares (`MP3_MASK`),
/// and the patch's is the reserved one but for the original bit: of the
/// streams alike the Xing frame's header, the first frame's like in what
/// FFmpeg compares.
///
/// Of each file, libmpg123's API decodes each frame at the offset it was
/// written at, and none other, to the samples it decodes of the frames
/// written whole with no Xing frame — the samples written — to the
/// track's end, and states that many as the length after a scan and after
/// decoding. So it does read as a stream — by its path, and fed —
/// stating, before it decodes, where it stands fed, and by its path a
/// guess by the file's size (printed, not held), and the kind of bit rate
/// it states of those frames (`mpg123_info2`'s `vbr`); and it warns of
/// nothing it does not of the frames written whole. FFmpeg decodes the
/// same samples as of those frames, of the file named with its extension
/// and with none, and through its API, sure of the format, frame by frame
/// as of those frames. Of every file behind an ID3v2 tag, both read its
/// title. Seeking to about a quarter, a half and nine
/// tenths of the stream, by its default seek FFmpeg lands at the start of
/// the frame the target falls in, and hands over that time exactly; by
/// its fast one, it lands, and hands over a time, each within less than a
/// frame of where it does of the frames written whole. The duration it
/// states is its estimate by the bit rate: printed, not held. FFmpeg
/// decodes no free format stream ([`Uncarried::FreeFormat`]).
#[test]
#[cfg(feature = "std")]
#[ignore = "requires the ffmpeg, ffprobe and lame CLIs, mpg123-tags and avformat-tags"]
fn b21_a_stream_never_patched_reads_back_the_samples_written() {
  use std::io::{Seek, SeekFrom, Write};

  use mpegoat::io::SinkWriter;

  let corpus = Corpus::new();
  // Each stream: its name, its frames, and whether FFmpeg decodes it.
  let mut streams: Vec<(String, Vec<Vec<u8>>, bool)> = SOURCES
    .iter()
    .map(|source| {
      let reference = corpus.reference(source, &format!("{}.mp3", source.name), &[]);
      let frames = Parsed::read(&reference)
        .audio()
        .iter()
        .map(|frame| frame.to_vec())
        .collect();
      (source.name.to_owned(), frames, true)
    })
    .collect();
  for (name, rate, channels, args, decoded) in [
    (
      "crc-mpeg1-stereo",
      "44100",
      "2",
      &["-p", "-b", "128"][..],
      true,
    ),
    (
      "crc-mpeg2-mono",
      "22050",
      "1",
      &["-p", "-m", "m", "-b", "32"],
      true,
    ),
    (
      "free-format",
      "44100",
      "2",
      &["--freeformat", "-b", "400"],
      false,
    ),
    // Streams whose headers agree with the Xing frame's in what FFmpeg
    // compares (`MP3_MASK` below): stereo not joint, or one channel, and
    // marked not original.
    (
      "alike-mpeg1-stereo-vbr",
      "44100",
      "2",
      &["-m", "s", "-o", "-V", "2"],
      true,
    ),
    (
      "alike-mpeg2-mono-crc",
      "22050",
      "1",
      &["-p", "-m", "m", "-o", "-b", "32"],
      true,
    ),
    (
      "alike-mpeg25-stereo-crc",
      "11025",
      "2",
      &["-p", "-m", "s", "-o", "-b", "32"],
      true,
    ),
  ] {
    let wave = format!("{name}.wav");
    let signal = format!("sine=frequency=440:sample_rate={rate}:duration=2");
    corpus.ffmpeg(&["-f", "lavfi", "-i", &signal, "-ac", channels, &wave]);
    let made = corpus.path(&format!("{name}.mp3"));
    let status = std::process::Command::new("lame")
      .arg("--quiet")
      .args(args)
      .arg(corpus.path(&wave))
      .arg(&made)
      .stdin(std::process::Stdio::null())
      .status()
      .unwrap_or_else(|error| {
        panic!("this law requires the lame CLI, and it does not run: {error}")
      });
    assert!(status.success(), "lame {args:?}");
    let made = std::fs::read(made).expect("LAME's file");
    // The frames after LAME's own Info frame, where it wrote one: none
    // of 32 kbit/s at 22.05 kHz, whose frames are too short for the tag,
    // and the writer's Xing frame is of a higher bit rate.
    let parsed = Parsed::read(&made);
    let frames: Vec<Vec<u8>> = parsed.audio().iter().map(|frame| frame.to_vec()).collect();
    let first = FrameHeader::parse(*frames[0].first_chunk().unwrap()).unwrap();
    assert_eq!(first.is_protected(), args.contains(&"-p"), "{name}");
    streams.push((name.to_owned(), frames, decoded));
  }

  let v1 = Options::new(Layer::III).with_id3v1(Id3v1::new().with_title("B21"));
  let title = [TextFrame::new(FrameId::TIT2, "B21 v2")];
  let v2 = v1.with_id3v2(Id3v2::new().with_text(&title));
  let runs = streams.iter().flat_map(|(name, frames, decodes)| {
    [("v1", v1, false), ("v2", v2, true)]
      .map(|(tags, options, v2)| (format!("{name}-{tags}"), frames, *decodes, options, v2))
  });
  for (name, frames, ffmpeg_decodes, options, v2) in runs {
    let first = FrameHeader::parse(*frames[0].first_chunk().unwrap()).unwrap();
    let channels = first.channels() as usize;
    let samples = frames.len() as i64 * first.samples() as i64;

    // The samples written: of the frames written whole, with no Xing frame.
    let (plain, _) = write(
      &options.with_sink(Sink::Unseekable),
      frames.iter().map(Vec::as_slice),
      |_| {},
    );
    let plain = corpus.put(&format!("{name}-plain.mp3"), &plain);
    let heard = corpus.mpg123_frames(&plain);
    assert_eq!(heard.len(), frames.len(), "{name}");
    let pcm = corpus.mpg123_decoded(&plain).pcm;
    assert_eq!((pcm / (2 * channels)) as i64, samples, "{name}");
    let ffmpeg_pcm = ffmpeg_decodes.then(|| corpus.decode(&plain));
    if let Some(pcm) = &ffmpeg_pcm {
      assert_eq!((pcm.len() / (2 * channels)) as i64, samples, "{name}");
    }
    let samples_per_frame = first.samples() as i64;
    // Of the frames written whole, FFmpeg's read through its API by the
    // path, frame by frame; and where its fast seek lands at each target,
    // as (landed - target, time - landed), the reserved frame's to be held
    // to.
    let shares = [25, 50, 90];
    let plain_read = ffmpeg_decodes.then(|| {
      let read = corpus.avformat_read(std::slice::from_ref(&plain)).remove(0);
      assert!(read.sure() && read.opened == 0, "{name}: {read:?}");
      assert_eq!(read.samples() as i64, samples, "{name}");
      read
    });
    let plain_fast: Vec<(i64, i64)> = shares
      .iter()
      .filter(|_| ffmpeg_decodes)
      .map(|share| {
        let target = samples * share / 100;
        let seek = corpus.avformat_seek(&plain, &plain, true, target);
        let placed = seek.placed();
        let said = format!("{name}, written whole: fast, to {target}: {seek:?}");
        assert_eq!(seek.seek, 0, "{said}");
        let Some(&(start, off)) = placed.first() else {
          panic!("{said}: no frame decoded stands at one place only")
        };
        assert!(
          placed.iter().all(|&placed| placed == (start, off)),
          "{said}"
        );
        (start - target, off)
      })
      .collect();

    // The two files the patch never reaches.
    let path = |what: &str| corpus.path(&format!("{name}-{what}.mp3"));
    let open = |what: &str| std::fs::File::create_new(path(what)).expect("a file");
    let written = |file: std::fs::File| {
      let mut writer = SinkWriter::open(file, &options).expect("opened");
      for frame in frames {
        writer.write_frame(frame).expect("a frame");
      }
      writer
    };
    let other = open("moved");
    let mut another = other.try_clone().expect("a second handle");
    let writer = written(other);
    another.seek(SeekFrom::End(0)).unwrap();
    another.write_all(b"!").expect("one byte");
    let error = writer.finish().expect_err("the sink was written to");
    assert!(error.fault().is_moved(), "{name}: {error}");
    let patch = error.finished().patch().expect("a patch");
    let head = patch.offset() as usize;
    let patch = patch.bytes().to_vec();
    let reserved = patch.len();
    drop(written(open("cut")));

    // FFmpeg takes a stream from the first two frames in a row whose
    // headers agree in all but the bit rate, the padding and the CRC's bit
    // (`MP3_MASK`, `mpegaudiodecheader.h` 33, `mp3dec.c` 425), and skips
    // what is before them as junk. As reserved, the Xing frame's original
    // bit is set against the first frame's, so it is never that frame's
    // like; patched, it is the Xing frame's own header, of no original
    // bit — of the streams alike it, the first frame's like, where only
    // the reservation's bit keeps FFmpeg from decoding it.
    const MP3_MASK: u32 = 0xFFFE_0CCF;
    let word = |bytes: &[u8]| u32::from_be_bytes(*bytes.first_chunk().unwrap());
    let cut = std::fs::read(path("cut")).expect("the file");
    let (as_reserved, as_patched, first_word) =
      (word(&cut[head..]), word(&patch), word(&frames[0]));
    assert_ne!((as_reserved ^ first_word) & MP3_MASK, 0, "{name}");
    assert_eq!(as_patched, as_reserved & !0x04, "{name}");
    assert_eq!(
      (as_patched ^ first_word) & MP3_MASK == 0,
      name.starts_with("alike"),
      "{name}"
    );

    // The frames written whole, as libmpg123 reads them as a stream: by
    // their path, and fed.
    let streamed = corpus.mpg123_streams(&plain);
    let free = first.bit_rate_index() == 0;

    let audio = frames.iter().map(Vec::len).sum::<usize>();
    let offsets: Vec<u64> = frames
      .iter()
      .scan((head + reserved) as u64, |at, frame| {
        let start = *at;
        *at += frame.len() as u64;
        Some(start)
      })
      .collect();
    for (what, len) in [
      ("moved", head + reserved + audio + 1),
      ("cut", head + reserved + audio),
    ] {
      let file = path(what);
      let what = format!("{name}, {what}");
      let held = std::fs::read(&file).expect("the file");
      assert_eq!(held.len(), len, "{what}");
      assert!(
        held[head + reserved..head + reserved + audio] == frames.concat()[..],
        "{what}"
      );

      // libmpg123: the frames written, where they were written, to the
      // same samples, and the length after a scan and after decoding.
      let read = corpus.mpg123_frames(&file);
      assert!(
        support::mpg123_read_right(&read, &offsets),
        "{what}: {read:?}"
      );
      assert_eq!(
        support::mpg123_audio(&read),
        support::mpg123_audio(&heard),
        "{what}"
      );
      let decoded = corpus.mpg123_decoded(&file);
      assert_eq!(decoded.end, support::MPG123_DONE, "{what}");
      assert_eq!(decoded.pcm, pcm, "{what}");
      assert_eq!(decoded.length.scanned, Some(samples), "{what}");
      assert_eq!(decoded.length.decoded, samples, "{what}");
      let tags = corpus.mpg123_tags(&file);
      assert!(tags.v1.is_none(), "{what}");
      assert_eq!(
        tags.v2.and_then(|tag| tag.fields[0].clone()),
        v2.then(|| b"B21 v2".to_vec()),
        "{what}"
      );

      // libmpg123 read as a stream — by its path, and fed, of its default
      // flags but gapless decoding: the frames written, where they were
      // written, to the samples written, and at the track's end, or where
      // the feed is spent, the samples written as the length. Before, fed,
      // it states where it stands, 0; by its path, it guesses by the
      // file's size (printed).
      let read = corpus.mpg123_streams(&file);
      for (how, read, whole, end) in [
        ("path", &read.path, &streamed.path, support::MPG123_DONE),
        (
          "feed",
          &read.feed,
          &streamed.feed,
          support::MPG123_NEED_MORE,
        ),
      ] {
        assert_eq!(
          (read.opened, read.end, read.pcm),
          (0, end, pcm),
          "{what}, {how}"
        );
        assert!(
          support::mpg123_read_right(&read.frames, &offsets),
          "{what}, {how}: {read:?}"
        );
        assert_eq!(
          support::mpg123_audio(&read.frames),
          support::mpg123_audio(&whole.frames),
          "{what}, {how}"
        );
        assert_eq!(read.length.1, samples, "{what}, {how}");
        // And states the kind of bit rate it does of the frames written
        // whole, of no tag frame — a constant one — as an `Info` frame
        // has it; a `Xing` frame has it state a variable one, whatever
        // the frames.
        assert_eq!(read.vbr, whole.vbr, "{what}, {how}");
      }
      assert!(
        [0, samples].contains(&read.feed.length.0),
        "{what}: {:?}",
        read.feed.length
      );
      // And says nothing of it it does not say of the frames written
      // whole: of no Xing frame whose bytes are off the file's.
      let said = &read.warnings;
      assert!(!said.contains("Xing"), "{what}: {said}");
      if !free {
        assert_eq!(*said, streamed.warnings, "{what}");
      }

      // FFmpeg: the same samples, and the ID3v2 tag's title where there is
      // one.
      let mut duration = String::from("none: free format");
      if let (Some(ffmpeg_pcm), Some(plain_read)) = (&ffmpeg_pcm, &plain_read) {
        assert!(corpus.decode(&file) == *ffmpeg_pcm, "{what}");
        let read = corpus.avformat_tags(&file);
        assert_eq!(read.get("title"), v2.then_some(&b"B21 v2"[..]), "{what}");
        let probed = corpus.probe(&["-show_entries", "format=duration"], &file);
        duration = format!(
          "{} s",
          probed["format"]["duration"].as_str().unwrap_or("none")
        );
        // Named with no extension, the file is found by its bytes alone,
        // the reserved frame first of them, to the same samples.
        let bare = corpus.path(&what.replace(", ", "-"));
        std::fs::copy(&file, &bare).expect("a copy");
        assert!(corpus.decode(&bare) == *ffmpeg_pcm, "{what}, no extension");
        // Through its API, of that name, sure of the format by the bytes
        // alone: frame by frame the samples it decodes of the frames
        // written whole.
        let read = corpus.avformat_read(std::slice::from_ref(&bare)).remove(0);
        assert!(read.sure() && read.opened == 0, "{what}, its API: {read:?}");
        assert!(read.frames == plain_read.frames, "{what}, its API");

        // Seeking as an application does, to about a quarter, a half and
        // nine tenths of the stream: by FFmpeg's default seek, through the
        // index it reads from the stream's start, and its fast one
        // (`AVFMT_FLAG_FAST_SEEK`), which places the target by the file's
        // size where no Xing frame states the stream's bytes. The audio
        // decoded after either stands at one place — as the frames of it
        // found at one place only of the audio decoded of the frames
        // written whole place it — and FFmpeg hands over one time with
        // each such frame, less its place. By the default seek, that time
        // is exact, and the audio starts at the start of the frame the
        // target falls in; by the fast one, both stand within less than a
        // frame of where they stand of the frames written whole.
        for fast in [false, true] {
          let mut landed = Vec::new();
          for (index, share) in shares.iter().enumerate() {
            let target = samples * share / 100;
            let seek = corpus.avformat_seek(&file, &plain, fast, target);
            let placed = seek.placed();
            let said = format!("{what}: fast {fast}, to {target}: {seek:?}");
            assert_eq!(seek.seek, 0, "{said}");
            let Some(&(start, off)) = placed.first() else {
              panic!("{said}: no frame decoded stands at one place only")
            };
            assert!(
              placed.iter().all(|&placed| placed == (start, off)),
              "{said}"
            );
            if fast {
              let (plain_start, plain_off) = plain_fast[index];
              assert!(
                (start - target - plain_start).abs() < samples_per_frame
                  && (off - plain_off).abs() < samples_per_frame,
                "{said}: of the frames written whole, {:?}",
                plain_fast[index]
              );
            } else {
              assert_eq!(off, 0, "{said}");
              assert!(
                target - samples_per_frame < start && start <= target,
                "{said}"
              );
            }
            landed.push((start - target, off));
          }
          duration.push_str(&format!(
            "; {} seek, as (landed - target, time - landed): {landed:?}",
            if fast { "fast" } else { "default" }
          ));
        }
      }
      eprintln!(
        "B21 {what}: {samples} samples written; libmpg123 {:?}, as a stream before decoding: \
         by its path {}, fed {}; FFmpeg {duration}",
        decoded.length, read.path.length.0, read.feed.length.0
      );
    }
  }
}

/// **B22 — a file FFmpeg's probe is not sure of is reported, and every
/// other reads back the samples written, by its name and by none; and a
/// count of frames FFmpeg drops is reported.** Before it opens a file,
/// FFmpeg scores it by every format's probe; MPEG audio's is sure — above
/// the 25 FFmpeg asks before the file's end — only of seven frames chained
/// from where the audio starts, the Xing frame among them. Of fewer it
/// scores 25 at most, and FFmpeg picks at the file's end against every
/// format's score: MPEG-TS's 2 of a stream of 26-byte frames before an
/// ID3v1 tag — `0x47` of its `TAG` among the bytes MPEG-TS counts — over
/// MPEG audio's 1, or H.266's 12 of some of LAME's frames, each of which
/// FFmpeg opens as that format, of no sample.
///
/// Of every version and layer, at the least bit rate in one channel at two
/// sample rates and the most in two, of silence; of LAME's layer III frames
/// at four rates and of FFmpeg's layer II at two: one to ten frames, into a
/// sink that seeks and one that does not, with and without an ID3v2 tag and
/// an ID3v1 tag — layers I and II hold neither tag nor a Xing frame, so one
/// stream of each count — read through libavformat's API as an application
/// reads a stream, by its name of `.mp3` or `.mp2`, and by a name of no
/// extension: the report names the probe unsure
/// ([`Uncarried::LowProbeScore`]) of every file FFmpeg's probe is unsure of
/// in either, the frames chained being those a model of FFmpeg's probe
/// finds of whole frames ([`probe_report`]); and here of no other. Every
/// file FFmpeg takes for another format, or opens no stream of, or decodes
/// otherwise than the samples written, is reported: unsure, or of no two
/// frames alike ([`Uncarried::ShortStream`]). Every file reported neither
/// way FFmpeg decodes in both to the samples written — frame by frame, the
/// samples of the first frames of a stream of twelve. libmpg123's API
/// decodes the same samples of every frame of every file — by its path, and
/// fed — but a lone frame of no Xing frame ([`Uncarried::Unsynced`]): its
/// probe takes no part.
///
/// And of layer III into a sink that seeks, of LAME's string, a delay of
/// 576 and a padding of 1105, with an ID3v1 tag and without, of the frames'
/// samples more than those: of each stream whose Xing frame counts its
/// frames, read to its end as FFmpeg opens it as MPEG audio, FFmpeg hands
/// over the samples written and states as many as the duration — but where
/// it drops the count, stating the duration by the bit rate and decoding
/// the padding past the decoder's delay: only of a stream of fewer than
/// 1984 bytes before an ID3v1 tag, which the report names
/// ([`Uncarried::FrameCountUnheeded`]). Of these streams, mpg123 decodes
/// every frame.
#[test]
#[ignore = "requires the ffmpeg CLI, avformat-tags and mpg123-tags"]
fn b22_a_file_ffmpegs_probe_is_unsure_of_is_reported() {
  let corpus = Corpus::new();
  // Each source: its name, its layer, and twelve frames.
  let mut sources: Vec<(String, Layer, Vec<Vec<u8>>)> = Vec::new();
  for version in [Version::Mpeg1, Version::Mpeg2, Version::Mpeg25] {
    for layer in [Layer::I, Layer::II, Layer::III] {
      for (bit_rate, sample_rate, mode) in [
        (1, 0, ChannelMode::Mono),
        (1, 2, ChannelMode::Mono),
        (14, 0, ChannelMode::Stereo),
      ] {
        let frame = silent(header(version, layer, bit_rate, sample_rate, false, mode));
        let name = format!("{version:?}-{layer:?}-{bit_rate}-{sample_rate}");
        sources.push((name, layer, vec![frame; 12]));
      }
    }
  }
  for (name, layer, rate, channels, bit_rate) in [
    ("lame-8000", Layer::III, "8000", "1", "8k"),
    ("lame-24000", Layer::III, "24000", "1", "64k"),
    ("lame-22050", Layer::III, "22050", "1", "32k"),
    ("lame-44100", Layer::III, "44100", "2", "128k"),
    ("mp2-48000", Layer::II, "48000", "1", "64k"),
    ("mp2-22050", Layer::II, "22050", "1", "32k"),
  ] {
    let signal = format!("sine=frequency=440:sample_rate={rate}:duration=2");
    let made = format!("{name}.made");
    let mut args = vec![
      "-f", "lavfi", "-i", &signal, "-ac", channels, "-b:a", bit_rate,
    ];
    args.extend_from_slice(match layer {
      Layer::III => &[
        "-c:a",
        "libmp3lame",
        "-write_xing",
        "0",
        "-id3v2_version",
        "0",
        "-f",
        "mp3",
      ][..],
      _ => &["-c:a", "mp2", "-f", "mp2"],
    });
    args.push(&made);
    corpus.ffmpeg(&args);
    let made = std::fs::read(corpus.path(&made)).expect("the file");
    let frames: Vec<Vec<u8>> = Parsed::read(&made)
      .audio()
      .iter()
      .skip(4)
      .take(12)
      .map(|frame| frame.to_vec())
      .collect();
    assert_eq!(frames.len(), 12, "{name}");
    sources.push((name.to_owned(), layer, frames));
  }

  let text = [TextFrame::new(FrameId::TIT2, "B22")];
  // Each stream: its name; its source, of a stream of a source's frames
  // untrimmed — none of one that states a delay and padding readers trim
  // by; its frames; the samples written, of one whose Xing frame counts
  // its frames; whether they are trimmed by a delay and padding; and its
  // report.
  struct Stream {
    name: String,
    source: Option<usize>,
    count: usize,
    counted: Option<u64>,
    trimmed: bool,
    report: Vec<Uncarried>,
  }
  let mut streams: Vec<Stream> = Vec::new();
  let (mut named, mut bare) = (Vec::new(), Vec::new());
  for (index, (source, layer, frames)) in sources.iter().enumerate() {
    let extension = if *layer == Layer::III { "mp3" } else { "mp2" };
    // Into a sink that seeks or not, with an ID3v2 tag or none and an
    // ID3v1 tag or none.
    let variants: &[(Sink, bool, bool)] = match layer {
      Layer::III => &[
        (Sink::Seekable, false, false),
        (Sink::Seekable, true, false),
        (Sink::Seekable, false, true),
        (Sink::Seekable, true, true),
        (Sink::Unseekable, false, false),
        (Sink::Unseekable, true, false),
        (Sink::Unseekable, false, true),
        (Sink::Unseekable, true, true),
      ],
      _ => &[(Sink::Seekable, false, false)],
    };
    // The stream of twelve, into a sink that cannot seek and of no tag,
    // first: the samples written of each frame.
    let twelve = [(Sink::Unseekable, false, false)];
    for (count, variants) in
      std::iter::once((12, &twelve[..])).chain((1..=10).map(|count| (count, variants)))
    {
      for &(sink, id3v2, id3v1) in variants {
        let mut options = Options::new(*layer).with_sink(sink);
        if id3v2 {
          options = options.with_id3v2(Id3v2::new().with_text(&text));
        }
        if id3v1 {
          options = options.with_id3v1(Id3v1::new().with_title("B22"));
        }
        let (stream, finished) = write(&options, frames[..count].iter().map(Vec::as_slice), |_| {});
        let name = format!("{source}-{count}-{sink:?}-{id3v2}-{id3v1}");
        let report = finished.report().uncarried().to_vec();
        // The frames the report names chained are the model's.
        let unsure: Vec<_> = report
          .iter()
          .filter(|line| matches!(line, Uncarried::LowProbeScore { .. }))
          .copied()
          .collect();
        assert_eq!(unsure, Vec::from_iter(probe_report(&stream)), "{name}");
        named.push(corpus.put(&format!("{name}.{extension}"), &stream));
        bare.push(corpus.put(&name, &stream));
        let counted = finished.patch().map(|_| finished.samples());
        streams.push(Stream {
          name,
          source: Some(index),
          count,
          counted,
          trimmed: false,
          report,
        });
      }
    }
    // Of layer III into a sink that seeks, with LAME's string, a delay of
    // 576 and a padding of 1105, with an ID3v1 tag and without: the
    // samples written are the frames' but those.
    if *layer == Layer::III {
      let lame = Options::new(Layer::III).with_encoder(Encoder::new(b"LAME3.100").expect("a name"));
      let gapless = Gapless::new(576, 1105).expect("in range");
      for count in 1..=10 {
        for id3v1 in [false, true] {
          let options = if id3v1 {
            lame.with_id3v1(Id3v1::new().with_title("B22"))
          } else {
            lame
          };
          let (stream, finished) = write(
            &options,
            frames[..count].iter().map(Vec::as_slice),
            |writer| writer.set_gapless(gapless),
          );
          let samples = finished.samples();
          if samples <= 576 + 1105 {
            continue;
          }
          let name = format!("{source}-{count}-gapless-{id3v1}");
          let report = finished.report().uncarried().to_vec();
          let unsure: Vec<_> = report
            .iter()
            .filter(|line| matches!(line, Uncarried::LowProbeScore { .. }))
            .copied()
            .collect();
          assert_eq!(unsure, Vec::from_iter(probe_report(&stream)), "{name}");
          named.push(corpus.put(&format!("{name}.mp3"), &stream));
          bare.push(corpus.put(&name, &stream));
          streams.push(Stream {
            name,
            source: None,
            count,
            counted: Some(samples - 576 - 1105),
            trimmed: true,
            report,
          });
        }
      }
    }
  }
  let readings: [(&str, Vec<_>); 2] = [
    ("by its name", corpus.avformat_read(&named)),
    ("of no extension", corpus.avformat_read(&bare)),
  ];
  // Each source's stream of twelve: where it is, and as FFmpeg decodes
  // it by its name, and libmpg123 as a stream.
  let twelve = |index: usize| {
    streams
      .iter()
      .position(|stream| stream.source == Some(index) && stream.count == 12)
      .expect("the stream of twelve")
  };
  let decoded: Vec<_> = (0..sources.len())
    .map(|index| {
      let at = twelve(index);
      let read = &readings[0].1[at];
      assert!(
        read.sure() && read.frames.len() == 12,
        "{}: {read:?}",
        streams[at].name
      );
      (read.frames.clone(), corpus.mpg123_streams(&bare[at]))
    })
    .collect();

  let (mut unsure, mut misread) = (0, 0);
  let (mut counted, mut dropped) = (0, 0);
  for (at, stream) in streams.iter().enumerate() {
    let Stream {
      name,
      count,
      report,
      ..
    } = stream;
    let probed_unsure = report
      .iter()
      .any(|line| matches!(line, Uncarried::LowProbeScore { .. }));
    let short = report.contains(&Uncarried::ShortStream {
      frames: *count as u64,
    });
    unsure += usize::from(probed_unsure);
    let source = stream.source.map(|index| &decoded[index]);
    let written = source.map(|(of_twelve, _)| &of_twelve[..*count]);
    // Whether FFmpeg drops the count the Xing frame states, by the report.
    let unheeded = report
      .iter()
      .any(|line| matches!(line, Uncarried::FrameCountUnheeded { .. }));
    for (how, read) in &readings {
      let read = &read[at];
      let what = format!("{name}, {how}: {report:?}, {read:?}, written {written:?}");
      assert_eq!(probed_unsure, !read.sure(), "{what}");
      let opened = read.opened == 0 && read.format == "mp3";
      let right = opened
        && match (written, stream.counted) {
          (Some(written), _) => read.frames == written,
          // Trimmed by the delay and padding: the samples written where
          // FFmpeg takes the count, and where it drops it, as below.
          (None, Some(samples)) if stream.trimmed => unheeded || read.samples() == samples,
          (None, _) => read.frames.len() == *count,
        };
      if !right {
        misread += 1;
        assert!(probed_unsure || short, "{what}");
      }
      if !probed_unsure && !short {
        assert!(right, "{what}");
      }
      // A stream whose Xing frame counts its frames, read to its end as
      // FFmpeg opens it: the samples written, and as many stated as its
      // duration — but where FFmpeg drops the count, which the report
      // names.
      if let (Some(samples), true) = (stream.counted, opened) {
        let held = read.duration == samples as i64 && read.samples() == samples;
        assert_eq!(held, !unheeded, "{what}: {} samples written", samples);
        counted += 1;
        dropped += usize::from(!held);
      }
    }
    // No count is named of a stream whose Xing frame states none.
    assert!(!unheeded || stream.counted.is_some(), "{name}");

    // libmpg123: every frame, by its path, and fed, to the samples it
    // decodes of the stream of twelve — but a lone frame of no Xing frame,
    // reported.
    let streamed = corpus.mpg123_streams(&bare[at]);
    let count = &stream.count;
    for (how, read, of_twelve) in [
      ("path", &streamed.path, source.map(|(_, whole)| &whole.path)),
      ("feed", &streamed.feed, source.map(|(_, whole)| &whole.feed)),
    ] {
      let same = of_twelve.map_or(read.frames.len() == *count, |of_twelve| {
        support::mpg123_audio(&read.frames) == support::mpg123_audio(&of_twelve.frames)[..*count]
      });
      if !same {
        assert!(
          report.contains(&Uncarried::Unsynced) && *count == 1,
          "{name}: libmpg123 {how}: {read:?}"
        );
      }
    }
  }
  eprintln!(
    "B22: {} streams, {unsure} reported unsure; {misread} readings FFmpeg took for another \
     format, opened none of, or decoded otherwise; of {counted} readings of a stream whose \
     Xing frame counts its frames, {dropped} in which FFmpeg dropped the count",
    streams.len()
  );
  assert!(misread > 0 && unsure < streams.len() && dropped > 0 && dropped < counted);
}

/// **B23 — a stream whose end both readers take for an ID3v1 tag is
/// reported, and no other is.** libmpg123 hands over an ID3v1 tag
/// (`mpg123_id3`) of a stream that states none exactly where the report
/// names it ([`Uncarried::AudioReadAsId3v1`]); FFmpeg, where the ID3v2 tag
/// gives it no text, presents metadata nobody stated there and nowhere
/// else. Both decode every frame all the same. Beside a tag the options
/// state, each hands over that tag.
#[test]
#[ignore = "requires avformat-tags and mpg123-tags"]
fn b23_an_end_read_as_an_id3v1_tag_is_reported() {
  let corpus = Corpus::new();
  for case in TaggedEnd::all() {
    let name = case.name;
    case.with(|stream, finished| {
      let report = finished.report().uncarried();
      let named = report.contains(&Uncarried::AudioReadAsId3v1);
      let file = corpus.put("b23.mp3", stream);
      let read = corpus.mpg123_tags(&file);
      assert_eq!(read.v1.is_some(), named || case.id3v1, "{name}: libmpg123");
      if case.id3v1 {
        let v1 = read.v1.as_ref().expect("the tag");
        assert!(v1.fields[0].starts_with(b"stated\0"), "{name}: {v1:?}");
      }
      // FFmpeg opens no stream of three small frames, which is reported
      // (`Uncarried::ShortStream`).
      if report
        .iter()
        .any(|line| matches!(line, Uncarried::ShortStream { .. }))
      {
        return;
      }
      let read = corpus.avformat_tags(&file);
      match (case.id3v2, case.id3v1) {
        (true, _) => {
          assert_eq!(read.get("album"), Some(&b"album"[..]), "{name}");
          assert_eq!(read.get("title"), None, "{name}");
        }
        (false, true) => assert_eq!(read.get("title"), Some(&b"stated"[..]), "{name}"),
        (false, false) => {
          assert_eq!(read.get("genre").is_some(), named, "{name}: {read:?}");
        }
      }
    });
  }
}

/// **B24 — of a sink that held something longer, readers read on past the
/// stream; cut where the account says the stream ends, they read the stream
/// alone.** A file holds a recording of 42 frames and is opened to be
/// updated, not emptied; eight frames are written over its start. `finish`
/// delivers the stream, its account is the one of an empty file's, and
/// [`Finished::len`](mpegoat::Finished::len) is where the file handed back
/// stands. Left as it is, FFmpeg and libmpg123 decode the eight frames and
/// what of the older recording lies whole past them; cut there
/// (`File::set_len`), both decode what they do of the stream written to an
/// empty file.
#[cfg(feature = "std")]
#[test]
#[ignore = "requires avformat-tags, mpg123-tags and the ffmpeg CLI"]
fn b24_a_longer_sink_is_the_callers_to_cut() {
  use mpegoat::io::SinkWriter;
  use std::io::Seek;

  let corpus = Corpus::new();
  let frames = lame_frames(&corpus);
  let options = Options::new(Layer::III);
  let take = |count: usize| frames.iter().cycle().take(count).map(Vec::as_slice);
  let (older, _) = write(&options, take(42), |_| {});
  let (expected, model) = write(&options, take(8), |_| {});
  let empty = corpus.put("empty.mp3", &expected);

  let path = corpus.put("updated.mp3", &older);
  let file = std::fs::OpenOptions::new()
    .write(true)
    .open(&path)
    .expect("a file opened to be updated");
  let mut writer = SinkWriter::open(file, &options).expect("opened");
  for frame in take(8) {
    writer.write_frame(frame).expect("a frame");
  }
  let (mut file, finished) = writer.finish().expect("finished");
  assert_eq!(finished.len(), expected.len() as u64);
  assert_eq!(finished.report(), model.report());
  assert_eq!(file.stream_position().expect("a place"), finished.len());

  let read = |path: &Path| {
    let decoded = corpus.mpg123_frames(path);
    let read = corpus.avformat_read(&[path.to_path_buf()]).remove(0);
    (read.frames.len(), decoded.len())
  };
  assert_eq!(read(&empty), (8, 8));
  let (ffmpeg, mpg123) = read(&path);
  assert!(ffmpeg > 30 && mpg123 > 30, "{ffmpeg} and {mpg123} frames");
  file.set_len(finished.len()).expect("cut");
  assert!(std::fs::read(&path).expect("read") == expected);
  assert_eq!(read(&path), (8, 8));
}

/// **B25 — where a reader drops the decoder's own delay of a stream that
/// gives it none, the report names the reader, and nowhere else.** LAME's
/// 32 frames of 1152 samples, silence of 576 a frame, one frame, and
/// LAME's behind a frame FFmpeg skips; beside no encoder string, one of no
/// encoder FFmpeg knows, and `LAME4.0`; with no delay and padding stated,
/// with zeros stated, and with 576 and 1105, more than the one frame
/// holds; with a Xing frame and with none. Opened by the file's path, each
/// reader decodes the frames' samples, less those it was given to trim —
/// of the encoder's delay and the decoder's 529, and of the padding past
/// them — and where the report names it
/// ([`Uncarried::DecoderDelayTrimmed`]), less 529. Of a free format
/// stream, which FFmpeg decodes none of, mpg123 alone is named and judged.
#[test]
#[ignore = "requires avformat-tags, mpg123-tags and the ffmpeg CLI"]
fn b25_the_decoders_delay_a_reader_drops_unasked_is_reported() {
  const DELAY: u64 = Gapless::DECODER_DELAY as u64;
  let corpus = Corpus::new();
  let lame = lame_frames(&corpus);
  let first = FrameHeader::parse(*lame[0].first_chunk().unwrap()).unwrap();
  assert_eq!(first.samples(), 1152);
  let lame: Vec<Vec<u8>> = lame.into_iter().cycle().take(32).collect();
  // Marked copyright, which FFmpeg holds two frames to.
  let unlike = FrameHeader::from_bits(first.bits() ^ 0x08).unwrap();
  let half = silent(header(
    Version::Mpeg2,
    Layer::III,
    4,
    0,
    false,
    ChannelMode::Mono,
  ));
  let mut free = vec![0u8; 417];
  free[..4].copy_from_slice(&[0xFF, 0xFB, 0x00, 0x00]);
  let skipped = [vec![silent(unlike)], lame.clone()].concat();
  // Each stream's frames, and the samples FFmpeg skips with a frame:
  // none where it decodes no stream.
  let streams = [
    ("LAME", lame.clone(), Some(0)),
    ("MPEG-2", vec![half; 32], Some(0)),
    ("one frame", lame[..1].to_vec(), None),
    ("a frame skipped", skipped, Some(1152)),
    ("free format", vec![free; 32], None),
  ];
  let stated = |delay, padding| Some(Gapless::new(delay, padding).unwrap());
  let (mut named_ffmpeg, mut named_mpg123) = (0, 0);
  for (name, frames, junk) in &streams {
    let first = FrameHeader::parse(*frames[0].first_chunk().unwrap()).unwrap();
    let channels = match first.channel_mode() {
      ChannelMode::Mono => 1,
      _ => 2,
    };
    let coded = frames.len() as u64 * first.samples() as u64;
    for (encoder, known) in [(&b""[..], false), (b"mpegoat", false), (b"LAME4.0", true)] {
      for gapless in [None, stated(0, 0), stated(576, 1105)] {
        for sink in [Sink::Seekable, Sink::Unseekable] {
          let options = Options::new(Layer::III)
            .with_sink(sink)
            .with_encoder(Encoder::new(encoder).unwrap());
          let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |writer| {
            if let Some(gapless) = gapless {
              writer.set_gapless(gapless);
            }
          });
          let encoder = encoder.escape_ascii();
          let what = format!("{name}, {encoder}, {gapless:?}, {sink:?}");
          assert_eq!(finished.samples(), coded, "{what}");
          let report = finished.report().uncarried();
          let named = |reader| report.contains(&Uncarried::DecoderDelayTrimmed { reader });
          // What each reader is given to trim.
          let given = gapless
            .filter(|gapless| gapless.delay() as u64 + gapless.padding() as u64 <= coded)
            .filter(|_| matches!(sink, Sink::Seekable));
          let trimmed = |taken: bool, reader| match given.filter(|_| taken) {
            Some(gapless) => {
              assert!(!named(reader), "{what}: {report:?}");
              let end = (gapless.padding() as u64).saturating_sub(DELAY);
              gapless.delay() as u64 + DELAY + end
            }
            None if named(reader) => DELAY,
            None => 0,
          };
          let file = corpus.put("b25.mp3", &stream);

          let read = corpus.mpg123_decoded(&file);
          let frame_alone = frames.len() == 1 && matches!(sink, Sink::Unseekable);
          let expected = match frame_alone {
            // Which libmpg123 finds no frame after (`Uncarried::Unsynced`).
            true => 0,
            false => coded - trimmed(!options.encoder().is_none(), Reader::Mpg123),
          };
          assert_eq!(read.pcm as u64 / (2 * channels), expected, "{what}: mpg123");
          named_mpg123 += u32::from(named(Reader::Mpg123));

          let Some(junk) = junk else {
            assert!(!named(Reader::Ffmpeg), "{what}: {report:?}");
            continue;
          };
          let read = corpus.avformat_read(std::slice::from_ref(&file)).remove(0);
          let mut left = trimmed(known, Reader::Ffmpeg) + junk;
          // It cuts the end at the sample the count puts it at, which the
          // frames after one skipped do not reach
          // (`Uncarried::FramesSkipped`).
          if let Some(gapless) = given.filter(|_| known && *junk > 0) {
            left -= (gapless.padding() as u64).saturating_sub(DELAY);
          }
          assert_eq!(read.samples(), coded - left, "{what}: FFmpeg");
          named_ffmpeg += u32::from(named(Reader::Ffmpeg));
        }
      }
    }
  }
  // Codex's stream: 36,864 samples, of which FFmpeg hands over all or
  // 36,335, and mpg123 36,335.
  assert!(named_ffmpeg > 0 && named_mpg123 > named_ffmpeg);
  eprintln!("B25: FFmpeg named {named_ffmpeg} times, mpg123 {named_mpg123}");
}

/// **B26 — the kind of bit rate libmpg123 states is the stream's, or the
/// report names the one it states; and so the average rate.** LAME's own
/// three kinds — `-b 128`, `--abr 145`, of no frame header's rate, and `-V
/// 2` — and its `-b 16` of 8 kHz, whose frames are too short for the tag,
/// so that the Xing frame is of a higher rate; and LAME's frames of 128
/// kbit/s with those of 192 after them, whose kind nobody can state. Each
/// beside no encoder string and `LAME4.0`, with a Xing frame and with none,
/// with each kind stated and with none, and with no bit rate stated, 145
/// kbit/s, 145.5 and 280.
///
/// The kind a stream is of: the one stated, but for a constant one of
/// frames of more than one rate, which is none; a constant one of frames
/// of one rate, where none is stated; and none otherwise. Opened by the
/// file's path, and fed, libmpg123 states that kind (`mpg123_info2`'s
/// `vbr`) exactly where the report does not name the one it states in its
/// place ([`Uncarried::BitRateKind`]). Of LAME's own files it states 0, 2
/// and 1, and so of this crate's beside `LAME4.0` with the kind stated.
/// And it states the average LAME was set to, 145, of LAME's file; of this
/// crate's beside `LAME4.0`, with an average kind, the rate stated
/// ([`Options::with_bit_rate`]) exactly where the report does not name it
/// ([`Uncarried::AverageBitRate`]), and where it does, the whole kbit/s
/// below it, and at most LAME's 255; and none otherwise.
#[test]
#[ignore = "requires the lame CLI and mpg123-tags"]
fn b26_the_kind_of_bit_rate_is_handed_back_or_reported() {
  use BitRateKind::{Average, Constant, Variable};

  /// `MPG123_CBR`, `MPG123_VBR` and `MPG123_ABR`.
  const KINDS: [(i64, BitRateKind); 3] = [(0, Constant), (1, Variable), (2, Average)];
  let lame = Lame::new();
  let corpus = Corpus::new();
  let coded = |name: &str, rate: u32, channels: u16, args: &[&str]| {
    let resample = format!("{}", f64::from(rate) / 1000.0);
    let args = [args, &["--resample", &resample]].concat();
    let made = lame.encode(name, &wave(rate, channels, 2), &args);
    let parsed = Parsed::read(&made);
    let frames: Vec<Vec<u8>> = parsed.audio().iter().map(|frame| frame.to_vec()).collect();
    (made.clone(), frames)
  };
  let constant = coded("constant", 44_100, 2, &["-b", "128"]);
  let average = coded("average", 44_100, 2, &["--abr", "145"]);
  let variable = coded("variable", 44_100, 2, &["-V", "2"]);
  let short = coded("short", 8_000, 1, &["-b", "16"]);
  let other = coded("other", 44_100, 2, &["-b", "192"]);
  let joined = [constant.1.clone(), other.1].concat();
  let streams = [
    ("constant", Some((&constant.0, Constant, 0)), &constant.1),
    ("average", Some((&average.0, Average, 2)), &average.1),
    ("variable", Some((&variable.0, Variable, 1)), &variable.1),
    ("short", None, &short.1),
    ("joined", None, &joined),
  ];
  let (mut named, mut silent) = ([0; 3], [0; 3]);
  for (name, own, frames) in streams {
    let rate = |frame: &Vec<u8>| frame[2] >> 4;
    let varied = frames.iter().any(|frame| rate(frame) != rate(&frames[0]));
    assert_eq!(varied, !matches!(name, "constant" | "short"), "{name}");
    if let Some((file, _, kind)) = own {
      let read = corpus.mpg123_streams(&corpus.put("b26.mp3", file)).path;
      let abr = if kind == 2 { 145 } else { 0 };
      assert_eq!((read.vbr, read.abr), (kind, abr), "LAME's own {name}");
    }
    for encoder in [Encoder::NONE, Encoder::new(b"LAME4.0").unwrap()] {
      for sink in [Sink::Seekable, Sink::Unseekable] {
        for stated in [None, Some(Constant), Some(Average), Some(Variable)] {
          for bit_rate in [None, Some(145_000), Some(145_500), Some(280_000)] {
            let mut options = Options::new(Layer::III)
              .with_sink(sink)
              .with_encoder(encoder);
            if let Some(kind) = stated {
              options = options.with_bit_rate_kind(kind);
            }
            if let Some(bit_rate) = bit_rate {
              options = options.with_bit_rate(bit_rate);
            }
            assert_eq!(options.bit_rate_kind(), stated);
            let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
            let what = format!("{name}, {encoder:?}, {sink:?}, {stated:?}, {bit_rate:?}");
            let kind = match (stated, varied) {
              (None, false) => Some(Constant),
              (Some(Constant), true) => None,
              (stated, _) => stated,
            };
            let lines: Vec<BitRateKind> = finished
              .report()
              .uncarried()
              .iter()
              .filter_map(|line| match line {
                Uncarried::BitRateKind { read } => Some(*read),
                _ => None,
              })
              .collect();
            let unheld: Vec<u32> = finished
              .report()
              .uncarried()
              .iter()
              .filter_map(|line| match line {
                Uncarried::AverageBitRate { stated } => Some(*stated),
                _ => None,
              })
              .collect();
            // The rate, where there is a Xing frame to hold it, of an
            // average kind: named where it is no whole kbit/s to 255.
            let written = bit_rate.filter(|_| sink == Sink::Seekable && stated == Some(Average));
            let whole = |rate: u32| rate.is_multiple_of(1000) && rate / 1000 <= 255;
            let unheld_expected = written.filter(|rate| !whole(*rate));
            assert_eq!(unheld, Vec::from_iter(unheld_expected), "{what}");
            let read = corpus.mpg123_streams(&corpus.put("b26.mp3", &stream));
            for (how, read) in [("path", &read.path), ("feed", &read.feed)] {
              assert_eq!(read.frames.len(), frames.len(), "{what}, {how}");
              let (_, states) = KINDS[usize::try_from(read.vbr).expect("a kind")];
              let expected = (kind != Some(states)).then_some(states);
              assert_eq!(lines, Vec::from_iter(expected), "{what}, {how}");
              named[read.vbr as usize] += u32::from(expected.is_some());
              silent[read.vbr as usize] += u32::from(expected.is_none());
              // LAME's own answer, of a file that says as much.
              let told = matches!(sink, Sink::Seekable) && !encoder.is_none();
              if let Some((_, own, code)) = own
                && told
                && stated == Some(own)
              {
                assert_eq!(read.vbr, code, "{what}, {how}");
              }
              // The rate stated, but where it is named; and then what the
              // byte holds of it.
              match written.filter(|_| told) {
                Some(rate) if whole(rate) => {
                  assert_eq!(read.abr * 1000, i64::from(rate), "{what}, {how}")
                }
                Some(rate) => {
                  assert_ne!(read.abr * 1000, i64::from(rate), "{what}, {how}");
                  assert_eq!(read.abr, i64::from(rate / 1000).min(255), "{what}, {how}");
                }
                None => assert_eq!(read.abr, 0, "{what}, {how}"),
              }
            }
          }
        }
      }
    }
  }
  // Each kind handed back, and the two it states in another's place.
  assert!(silent.iter().all(|&count| count > 0), "{silent:?}");
  assert!(named[0] > 0 && named[1] > 0 && named[2] == 0, "{named:?}");
}
