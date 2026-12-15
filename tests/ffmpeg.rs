//! The laws FFmpeg holds the writer to: its demuxer reads back what was
//! written, and its muxer writes the same file from the same frames — but
//! for the differences each law names.
//!
//! Every law here takes its frames from libmp3lame through the `ffmpeg`
//! CLI at run time. The CLI may not be installed, so every law here is
//! `#[ignore]`d: it is counted as ignored where it is not asked for, and
//! where it is asked for (`cargo test -- --include-ignored`) it runs or
//! fails ([`Corpus::new`]). The laws were written against FFmpeg 9.0,
//! which is the one CI builds (`ci/tools.sh`).

// The CLIs cannot be run under Miri.
#![cfg(not(miri))]

mod support;

use std::num::NonZeroU8;

use mpegoat::{
  BitRateKind, ChannelMode, Chapter, Encoder, FrameHeader, FrameId, Gapless, Id3v1, Id3v2,
  Id3v2Refusal, Id3v2Version, Layer, Options, Picture, PictureType, Place, Reader, Sink, TextFrame,
  Uncarried, Version,
};
use serde_json::Value;
use support::{
  ChapterSizes, Corpus, OwnedFrame, OwnedTag, Parsed, SOURCES, Source, Xing, beside_delay, crc16,
  header, silent, write,
};

/// A number FFprobe prints, as a number or as a string of one.
fn number(value: &Value) -> f64 {
  value
    .as_f64()
    .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
    .unwrap_or_else(|| panic!("not a number: {value}"))
}

/// The audio stream of what FFprobe printed.
fn audio(probed: &Value) -> &Value {
  probed["streams"]
    .as_array()
    .expect("streams")
    .iter()
    .find(|stream| stream["codec_type"] == "audio")
    .expect("an audio stream")
}

/// The options that make the stream FFmpeg's muxer made of `source`'s
/// frames: its encoder string, the bit rate it read from the codec
/// parameters, and no tag.
fn like(source: &Source, xing: &Xing) -> Options<'static> {
  Options::new(Layer::III)
    .with_encoder(Encoder::new(&xing.encoder).expect("nine bytes"))
    .with_bit_rate(source.bit_rate)
    .with_bit_rate_kind(match source.vbr {
      true => BitRateKind::Variable,
      false => BitRateKind::Constant,
    })
}

/// The stream written from `reference`'s own audio frames, with its
/// encoder string and its delay and padding, under `options`' tags.
fn rewrite(reference: &Parsed<'_>, options: &Options<'_>) -> Vec<u8> {
  let (stream, report) = rewrite_reported(reference, options);
  assert!(report.is_empty(), "{report:?}");
  stream
}

/// [`rewrite`]'s stream, and what its report names.
fn rewrite_reported(reference: &Parsed<'_>, options: &Options<'_>) -> (Vec<u8>, Vec<Uncarried>) {
  let xing = reference.xing().expect("FFmpeg wrote a Xing frame");
  let gapless = Gapless::new(xing.delay, xing.padding).expect("twelve bits each");
  let (stream, finished) = write(options, reference.audio().iter().copied(), |writer| {
    writer.set_gapless(gapless)
  });
  (stream, beside_delay(&finished))
}

/// **F1 — FFmpeg's demuxer reads back the frames, the duration and the
/// gapless trim that were written.** For each source — every version of
/// the format, one channel and two, constant and variable bit rate —
/// FFprobe counts as many packets as frames were handed in, of the codec,
/// the sample rate and the channels they are; the duration it states is
/// the frames' samples less the delay and padding that were stated, and
/// its start the delay with the decoder's own; and FFmpeg decodes the
/// file to the samples of the source, no more and no fewer, and to the
/// very samples it decodes its own muxer's file to.
#[test]
#[ignore = "requires the ffmpeg and ffprobe CLIs"]
fn f1_ffmpegs_demuxer_reads_back_what_was_written() {
  let corpus = Corpus::new();
  for source in SOURCES {
    let reference = corpus.reference(source, "reference.mp3", &[]);
    let reference = Parsed::read(&reference);
    let xing = reference.xing().expect("FFmpeg wrote a Xing frame");
    let ours = corpus.put("ours.mp3", &rewrite(&reference, &like(source, &xing)));

    let probed = corpus.probe(&["-count_packets", "-show_streams", "-show_format"], &ours);
    let stream = audio(&probed);
    let frames = reference.audio().len() as u64;
    let header = FrameHeader::parse(reference.audio()[0][..4].try_into().unwrap()).unwrap();
    let coded = frames * header.samples() as u64;
    assert_eq!(stream["codec_name"], "mp3", "{}", source.name);
    assert_eq!(number(&stream["sample_rate"]), source.sample_rate as f64);
    assert_eq!(number(&stream["channels"]), source.channels as f64);
    assert_eq!(
      number(&stream["nb_read_packets"]),
      frames as f64,
      "{}",
      source.name
    );
    // The stream's time base is 1/14112000, which every sample rate
    // divides.
    assert_eq!(stream["time_base"], "1/14112000");
    let tick = 14_112_000 / source.sample_rate as u64;
    let heard = coded - xing.delay as u64 - xing.padding as u64;
    assert_eq!(
      number(&stream["duration_ts"]),
      (heard * tick) as f64,
      "{}",
      source.name
    );
    let skipped = xing.delay as u64 + Gapless::DECODER_DELAY as u64;
    assert_eq!(
      number(&stream["start_pts"]),
      (skipped * tick) as f64,
      "{}",
      source.name
    );

    // What a player hears: the source's samples, as from FFmpeg's own file.
    let decoded = corpus.decode(&ours);
    assert_eq!(
      decoded.len() as u64,
      source.samples * source.channels as u64 * 2,
      "{}",
      source.name
    );
    assert_eq!(heard, source.samples, "{}", source.name);
    assert!(
      decoded == corpus.decode(&corpus.path("reference.mp3")),
      "{}: decoded otherwise than FFmpeg's own file",
      source.name
    );
  }
}

/// The metadata the comparison's files carry. ASCII where ID3v1 holds it
/// too, so that tag is FFmpeg's byte for byte; the user-defined frame is
/// not ASCII, so version 2.3 writes it as UTF-16.
const METADATA: &[&str] = &[
  "-metadata",
  "title=Chirp",
  "-metadata",
  "artist=The Sweeps",
  "-metadata",
  "album=Laws of the Writer",
  "-metadata",
  "date=2026",
  "-metadata",
  "track=3",
  "-metadata",
  "genre=Electronic",
  "-metadata",
  "comment=by hand",
  "-metadata",
  MOOD,
];

/// The user-defined frame of [`METADATA`]: past ASCII, and past U+FFFF.
const MOOD: &str = "mood=café ☃ 𝄞";

/// The ID3v1 tag of [`METADATA`], as this crate states it. `Electronic`
/// is genre 52.
fn id3v1() -> Id3v1<'static> {
  Id3v1::new()
    .with_title("Chirp")
    .with_artist("The Sweeps")
    .with_album("Laws of the Writer")
    .with_year("2026")
    .with_comment("by hand")
    .with_track(NonZeroU8::new(3).unwrap())
    .with_genre(52)
}

/// Holds this crate's ID3v2 tag to FFmpeg's of the same frames: the same
/// version, the same frames in the same order with the same strings,
/// pictures and chapters, and the same padding — FFmpeg's longer by the
/// terminator it writes after each text frame's last string, and by
/// nothing else.
fn same_tag(ours: &[u8], theirs: &[u8], what: &str) {
  let mine = OwnedTag::read(ours, ChapterSizes::Synchsafe);
  let reference = OwnedTag::read(theirs, ChapterSizes::Plain);
  assert!(
    mine.same(&reference),
    "{what}: {mine:?} is not {reference:?}"
  );
  assert_eq!(mine.terminators, 0, "{what}");
  // Byte for byte: FFmpeg's tag with the named differences undone — and
  // no other byte touched — is this crate's: its header's version,
  // revision and flags, each frame's identifier, flags and content, the
  // encoding bytes, the byte order marks, the strings, the padding.
  let (format, taken) = as_the_format(theirs);
  assert_eq!(taken, reference.terminators, "{what}");
  assert!(taken > 0, "{what}");
  if let Some(at) = (0..ours.len().max(format.len())).find(|&at| ours.get(at) != format.get(at)) {
    panic!(
      "{what}: the tags differ at byte {at}: ours {:02X?}, FFmpeg's {:02X?}",
      &ours[at.saturating_sub(8)..(at + 8).min(ours.len())],
      &format[at.saturating_sub(8)..(at + 8).min(format.len())],
    );
  }
}

/// FFmpeg's ID3v2 tag with the differences F2 and F3 name undone, and no
/// other byte touched: each text frame's last terminator taken off — one
/// zero, or two after UTF-16 — every size counted again, and a version 2.4
/// `CHAP`'s and `CTOC`'s size written synchsafe, as FFmpeg's are not; and
/// the bytes taken off.
fn as_the_format(theirs: &[u8]) -> (Vec<u8>, usize) {
  let version = theirs[3];
  let len = support::unsafe_size(&theirs[6..10]);
  let (body, taken) = frames_as_the_format(&theirs[10..10 + len], version, true);
  let mut tag = theirs[..6].to_vec();
  tag.extend_from_slice(&synchsafe(body.len()));
  tag.extend_from_slice(&body);
  (tag, taken)
}

/// Twenty-eight bits as four of seven.
fn synchsafe(len: usize) -> [u8; 4] {
  assert!(len < 1 << 28);
  [
    (len >> 21) as u8,
    (len >> 14 & 0x7F) as u8,
    (len >> 7 & 0x7F) as u8,
    (len & 0x7F) as u8,
  ]
}

/// The frames of `body` as [`as_the_format`] has them, where `top` with
/// the padding after them.
fn frames_as_the_format(body: &[u8], version: u8, top: bool) -> (Vec<u8>, usize) {
  let (mut out, mut taken, mut at) = (Vec::new(), 0, 0);
  while at < body.len() && body[at] != 0 {
    let id: [u8; 4] = body[at..at + 4].try_into().unwrap();
    let plain = version == 3 || (top && matches!(&id, b"CHAP" | b"CTOC"));
    let size = if plain {
      u32::from_be_bytes(body[at + 4..at + 8].try_into().unwrap()) as usize
    } else {
      support::unsafe_size(&body[at + 4..at + 8])
    };
    let flags = &body[at + 8..at + 10];
    let content = &body[at + 10..at + 10 + size];
    at += 10 + size;
    let content = match &id {
      b"CHAP" => {
        // Its element identifier and its four times, then its frames.
        let head = content.iter().position(|&byte| byte == 0).unwrap() + 1 + 16;
        let (inner, inner_taken) = frames_as_the_format(&content[head..], version, false);
        taken += inner_taken;
        [&content[..head], &inner[..]].concat()
      }
      [b'T', ..] => {
        let terminator = if content[0] == 1 { 2 } else { 1 };
        assert!(
          content.len() > terminator
            && content[content.len() - terminator..]
              .iter()
              .all(|&byte| byte == 0),
          "FFmpeg ends {} with a terminator",
          id.escape_ascii()
        );
        taken += terminator;
        content[..content.len() - terminator].to_vec()
      }
      _ => content.to_vec(),
    };
    out.extend_from_slice(&id);
    out.extend_from_slice(&match version {
      3 => (content.len() as u32).to_be_bytes(),
      _ => synchsafe(content.len()),
    });
    out.extend_from_slice(flags);
    out.extend_from_slice(&content);
  }
  assert!(top || at == body.len());
  out.extend_from_slice(&body[at..]);
  (out, taken)
}

/// Where `ours` and `theirs` differ, as runs of bytes.
fn differences(ours: &[u8], theirs: &[u8]) -> Vec<std::ops::Range<usize>> {
  assert_eq!(ours.len(), theirs.len(), "the files differ in length");
  let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
  for at in (0..ours.len()).filter(|&at| ours[at] != theirs[at]) {
    match runs.last_mut() {
      Some(run) if run.end == at => run.end = at + 1,
      _ => runs.push(at..at + 1),
    }
  }
  runs
}

/// **F2 — the file is the file FFmpeg's muxer writes from the same frames
/// and tags, but for five things, each named.** For each source and each
/// ID3v2 version, FFmpeg's own MP3 — its ID3v2 tag of text frames, its
/// Xing frame, libmp3lame's frames, its ID3v1 tag — is read apart, and
/// written again by this crate from those frames, those tag frames, that
/// encoder string, that bit rate and its kind, and that delay and padding.
/// Every field of the two Xing frames is the same but the three named below: the
/// flags, the frame and byte counts, the hundred entries of the table of
/// contents, the encoder, the delay and padding, the music length and
/// the music CRC; so is the reserved frame's header; and from the Xing
/// frame's first byte to the ID3v1 tag's last the two files are the same
/// bytes, but for the five below; and the report names one line, the
/// ID3v1 tag FFmpeg's demuxer reads none of beside the ID3v2 tag
/// ([`Uncarried::Id3v1Unread`]) — of FFmpeg's own file as of this one:
///
/// 1. **the `Info` of a constant bit rate stream whose frames are too
///    short for the tag.** FFmpeg's Xing frame is then of a higher bit
///    rate than every audio frame, and FFmpeg signs it `Info`
///    (`mp3enc.c` 194–220, 400–404): a reader that takes an `Info`
///    stream's rate from its first frame takes the Xing frame's, and
///    states a duration as much too short. This crate signs `Info` only
///    where every frame, the Xing frame among them, is of one rate
///    ([`Options::with_bit_rate_kind`]), so its four letters are `Xing`;
/// 2. **the recording method of a constant bit rate stream.** FFmpeg
///    writes zero, unknown, of every stream (`mp3enc.c` 262), which
///    libmpg123 takes for a variable bit rate beside FFmpeg's encoder
///    string; this crate writes 1, constant;
/// 3. **the Xing tag's own CRC.** FFmpeg takes it over the frame's first
///    190 bytes (`mp3enc.c` 465), which end at the CRC only where the tag
///    lies 36 bytes in — MPEG-1 with two channels — and on every other
///    stream run on past the CRC's own place, and past the end of a frame
///    shorter than that. This crate takes it over every byte before the
///    CRC, as LAME does and as FFmpeg's own reader checks it (`mp3dec.c`
///    289–296), so the two bytes are FFmpeg's for MPEG-1 with two
///    channels and differ for every other stream;
/// 4. **a text frame's last terminator.** The ID3v2 tags hold the same
///    frames in the same order, with the same strings in the same
///    encodings and the same padding; FFmpeg's is longer by the
///    terminator it writes after each text frame's last string
///    (`id3v2enc.c` 62–72), which the format ends with the frame
///    ([`mpegoat::id3v2`]). Every other byte of the two tags is the same —
///    the encoding bytes, the byte order marks, the flags — compared as
///    bytes, the terminators taken off FFmpeg's and nothing else;
/// 5. **a character past U+FFFF in a version 2.3 tag.** FFmpeg writes it
///    as UTF-16's surrogate pair (`id3v2enc.c` 75–79), two code units a
///    reader of version 2.3's UCS-2 (ID3v2.3 §3.3) does not make it of;
///    this crate refuses the tag by name ([`Id3v2Refusal::Supplementary`]),
///    and the comparison is of the same metadata without it.
#[test]
#[ignore = "requires the ffmpeg and ffprobe CLIs"]
fn f2_the_file_is_the_one_ffmpegs_muxer_writes() {
  let corpus = Corpus::new();
  for source in SOURCES {
    for version in ["3", "4"] {
      let mut more = METADATA.to_vec();
      more.extend_from_slice(&["-id3v2_version", version, "-write_id3v1", "1"]);
      if version == "3" {
        // Difference 5: FFmpeg's surrogate pair, refused here by name.
        let theirs = corpus.reference(source, "reference.mp3", &more);
        let id3v2 = Parsed::read(&theirs).id3v2;
        assert!(
          id3v2
            .windows(4)
            .any(|units| units == [0x34, 0xD8, 0x1E, 0xDD]),
          "FFmpeg writes U+1D11E as its surrogate pair"
        );
        let tag = OwnedTag::read(id3v2, ChapterSizes::Plain);
        let mood = tag
          .frames
          .iter()
          .position(|frame| matches!(frame, OwnedFrame::Text { description: Some(key), .. } if key == "mood"))
          .expect("the mood");
        assert_eq!(
          tag.with(|tag| tag.encode().map(|head| head.len()).unwrap_err()),
          Id3v2Refusal::Supplementary {
            at: Place::Text(mood)
          }
        );
        for arg in &mut more {
          if *arg == MOOD {
            *arg = "mood=café ☃";
          }
        }
      }
      let theirs = corpus.reference(source, "reference.mp3", &more);
      let reference = Parsed::read(&theirs);
      let xing = reference.xing().expect("FFmpeg wrote a Xing frame");
      let tag = OwnedTag::read(reference.id3v2, ChapterSizes::Plain);
      assert_eq!(tag.version, version.as_bytes()[0] - b'0');
      assert_eq!(
        tag.padding,
        Id3v2::PADDING,
        "FFmpeg's padding is this crate's default"
      );
      // One terminator a frame: two bytes of the one version 2.3 frame
      // that is not ASCII, one of each other.
      let utf16 = (tag.version == 3) as usize;
      assert_eq!(tag.terminators, tag.frames.len() + utf16);
      let (ours, report) = tag.with(|tag| {
        rewrite_reported(
          &reference,
          &like(source, &xing).with_id3v2(tag).with_id3v1(id3v1()),
        )
      });
      let written = Parsed::read(&ours);
      let what = format!("{}, ID3v2.{version}", source.name);
      // FFmpeg's demuxer reads no ID3v1 tag beside an ID3v2 tag that gave
      // it a tag — its own muxer's file as this one.
      assert_eq!(report, [Uncarried::Id3v1Unread], "{what}");

      // The tags.
      same_tag(written.id3v2, reference.id3v2, &what);
      assert_eq!(written.id3v1, reference.id3v1, "{what}");
      // The Xing frame, field by field: all but the tag's CRC, the method
      // of a constant bit rate, and the four letters where the Xing frame
      // is of a higher rate than the frames of one.
      let mine = written.xing().expect("a Xing frame");
      let rate = |frame: &[u8]| frame[2] >> 4;
      let raised = !source.vbr
        && reference
          .audio()
          .iter()
          .any(|frame| rate(frame) != rate(reference.frames[0]));
      assert_eq!(&xing.id, if source.vbr { b"Xing" } else { b"Info" });
      assert_eq!(
        &mine.id,
        if source.vbr || raised {
          b"Xing"
        } else {
          b"Info"
        },
        "{what}"
      );
      assert_eq!(
        Xing {
          tag_crc: 0,
          id: xing.id,
          revision: 0,
          ..mine.clone()
        },
        Xing {
          tag_crc: 0,
          ..xing.clone()
        },
        "{what}"
      );
      assert_eq!(
        written.frames[0][..4],
        reference.frames[0][..4],
        "{what}: the frame's header"
      );
      assert_eq!(written.frames[0].len(), reference.frames[0].len(), "{what}");
      assert_eq!(mine.revision, u8::from(!source.vbr), "{what}");
      // What the counts are of.
      assert_eq!(mine.frames as usize, reference.audio().len(), "{what}");
      let audio: usize = reference.audio().iter().map(|frame| frame.len()).sum();
      assert_eq!(
        mine.bytes as usize,
        written.frames[0].len() + audio,
        "{what}"
      );
      assert_eq!(mine.music_len, mine.bytes, "{what}");
      assert_eq!(mine.music_crc, crc16(&reference.audio().concat()), "{what}");

      // The tag's CRC: this crate's over all that lies before it, FFmpeg's
      // over 190 bytes wherever the tag lies.
      let before = mine.at + 154;
      let method = mine.at + 129;
      assert_eq!(mine.tag_crc, crc16(&written.frames[0][..before]), "{what}");
      // FFmpeg's 190 bytes run past the field itself on every other
      // stream — it takes them while the field is still zero — and past
      // the end of a frame shorter than 190 bytes, into the zeros its
      // buffer is padded with.
      let mut theirs_190 = reference.frames[0].to_vec();
      theirs_190.resize(190, 0);
      if let Some(field) = theirs_190.get_mut(before..before + 2) {
        field.fill(0);
      }
      assert_eq!(xing.tag_crc, crc16(&theirs_190), "{what}");

      // And so the files, from the Xing frame's first byte on.
      let header = FrameHeader::parse(reference.frames[0][..4].try_into().unwrap()).unwrap();
      let whole = header.version() == Version::Mpeg1 && header.channels() == 2;
      assert_eq!(whole, before == 190);
      // The method is under the CRC, so the CRC differs with it there too.
      let crc = (!whole || !source.vbr).then(|| before..before + 2);
      let signature = raised.then(|| mine.at..mine.at + 4);
      let method = (!source.vbr).then(|| method..method + 1);
      let named: Vec<_> = [signature, method, crc].into_iter().flatten().collect();
      let found = differences(
        &ours[written.id3v2.len()..],
        &theirs[reference.id3v2.len()..],
      );
      assert_eq!(
        found, named,
        "{what}: where the files differ after their tags"
      );
    }
  }
}

/// A picture for the laws: a PNG FFmpeg makes, large enough to pass the
/// head's buffer many times.
fn cover(corpus: &Corpus) -> Vec<u8> {
  corpus.ffmpeg(&[
    "-f",
    "lavfi",
    "-i",
    "testsrc2=size=160x120:rate=1,noise=alls=40",
    "-frames:v",
    "1",
    "-c:v",
    "png",
    "cover.png",
  ]);
  std::fs::read(corpus.path("cover.png")).expect("the cover")
}

/// The chapters of the comparison's files, as an FFmpeg metadata file.
const CHAPTERS: &str = "\
;FFMETADATA1
[CHAPTER]
TIMEBASE=1/1000
START=0
END=1000
title=Opening
[CHAPTER]
TIMEBASE=1/1000
START=1000
END=2500
title=Zwischenspiel — entr’acte
[CHAPTER]
TIMEBASE=1/1000
START=2500
END=3000
title=End
";

/// **F3 — the pictures and chapters are FFmpeg's too, but for the size
/// of a version 2.4 chapter frame of 128 bytes or more.** FFmpeg's own
/// MP3 with an attached picture and three chapters is read apart and
/// written again by this crate: the `APIC` frame, the `CTOC` and each
/// `CHAP` hold what FFmpeg's hold, in FFmpeg's order — the text frames,
/// the table, the chapters, the pictures — and the picture's bytes are
/// the file's that was attached.
///
/// **The deliberate difference:** a version 2.4 `CHAP` or `CTOC` of 128
/// bytes or more. FFmpeg writes its size in 32 plain bits
/// (`id3v2enc.c` 283, 321), which a reader of the format takes for
/// another number; this crate writes 28 synchsafe bits, as for every
/// version 2.4 frame. (And a text frame's last terminator, law F2: a
/// chapter's own text frames are text frames.) FFmpeg's reader reads a
/// chapter's own frames' sizes as plain in either version
/// (`read_chapter`, `id3v2.c` 737), and so misreads a version 2.4
/// chapter's title of 128 bytes or more, in its own file as in this
/// crate's: the report names it. The report names, too, the chapters
/// libmpg123's API hands over none of ([`Uncarried::Id3v2ChaptersUnread`]).
#[test]
#[ignore = "requires the ffmpeg and ffprobe CLIs"]
fn f3_the_pictures_and_chapters_are_ffmpegs() {
  let corpus = Corpus::new();
  let picture = cover(&corpus);
  assert!(picture.len() > 4 * mpegoat::Head::BUFFER);
  let source = &SOURCES[0];
  let long = "a title long enough that its chapter's frame passes 127 bytes, where the two \
              sizes part ways: one hundred and twenty-eight is 0x80 plain and 0x0100 synchsafe";
  for version in ["3", "4"] {
    for long_title in [false, true] {
      let chapters = if long_title {
        CHAPTERS.replace("Opening", long)
      } else {
        CHAPTERS.to_owned()
      };
      corpus.put("chapters.txt", chapters.as_bytes());
      let theirs = corpus.reference(
        source,
        "reference.mp3",
        &[
          "-i",
          "cover.png",
          "-f",
          "ffmetadata",
          "-i",
          "chapters.txt",
          "-map",
          "0:a",
          "-map",
          "1:v",
          "-map_metadata",
          "2",
          "-map_chapters",
          "2",
          "-c:v",
          "copy",
          "-disposition:v",
          "attached_pic",
          "-metadata:s:v",
          "title=Front",
          "-metadata:s:v",
          "comment=Cover (front)",
          "-metadata",
          "title=Chirp",
          "-id3v2_version",
          version,
        ],
      );
      let reference = Parsed::read(&theirs);
      let xing = reference.xing().expect("FFmpeg wrote a Xing frame");
      let tag = OwnedTag::read(reference.id3v2, ChapterSizes::Plain);
      let kinds: Vec<&str> = tag
        .frames
        .iter()
        .map(|frame| match frame {
          support::OwnedFrame::Text { .. } => "text",
          support::OwnedFrame::Contents { .. } => "CTOC",
          support::OwnedFrame::Chapter { .. } => "CHAP",
          support::OwnedFrame::Picture { .. } => "APIC",
        })
        .collect();
      assert_eq!(
        kinds,
        ["text", "text", "CTOC", "CHAP", "CHAP", "CHAP", "APIC"]
      );
      let Some(support::OwnedFrame::Picture {
        mime_type,
        kind,
        description,
        data,
      }) = tag.frames.last()
      else {
        unreachable!()
      };
      assert_eq!(
        (mime_type.as_str(), *kind, description.as_str()),
        ("image/png", 3, "Front")
      );
      assert!(*data == picture);

      let (ours, report) =
        tag.with(|tag| rewrite_reported(&reference, &like(source, &xing).with_id3v2(tag)));
      let written = Parsed::read(&ours);
      let what = format!("ID3v2.{version}, long title: {long_title}");
      let misread = Uncarried::Id3v2ChapterMisread {
        at: Place::ChapterText {
          chapter: 0,
          frame: 0,
        },
      };
      // And libmpg123 hands over no chapter.
      let expected: &[Uncarried] = if version == "4" && long_title {
        &[misread, Uncarried::Id3v2ChaptersUnread]
      } else {
        &[Uncarried::Id3v2ChaptersUnread]
      };
      assert_eq!(report, expected, "{what}");
      same_tag(written.id3v2, reference.id3v2, &what);
      // MPEG-1 with two channels: after the tags, the same bytes but the
      // method, constant here, and the tag's CRC over it (F2).
      let found = differences(
        &ours[written.id3v2.len()..],
        &theirs[reference.id3v2.len()..],
      );
      assert_eq!(
        found,
        [36 + 129..36 + 130, 190..192],
        "{what}: where the files differ after their tags"
      );

      // The first chapter's size, as each wrote it: 16 bytes of times,
      // `ch0` and its NUL, and a `TIT2` of the title — its ten bytes of
      // header and its encoding, and in FFmpeg's its terminator.
      let title = if long_title { long } else { "Opening" };
      let field = |tag: &[u8]| -> [u8; 4] {
        let chap = tag
          .windows(4)
          .position(|id| id == b"CHAP")
          .expect("a chapter frame");
        tag[chap + 4..chap + 8].try_into().unwrap()
      };
      let size = 4 + 16 + 10 + 1 + title.len();
      assert_eq!(size >= 128, long_title);
      let synchsafe = [0, 0, (size >> 7) as u8, (size & 0x7F) as u8];
      let plain = (size as u32).to_be_bytes();
      match version {
        "3" => assert_eq!(field(written.id3v2), plain, "{what}"),
        _ => assert_eq!(field(written.id3v2), synchsafe, "{what}"),
      }
      // FFmpeg's, plain in either version: the same bytes as synchsafe
      // below 128, and another number from there on.
      let theirs_size = (size as u32 + 1).to_be_bytes();
      assert_eq!(field(reference.id3v2), theirs_size, "{what}");
      assert_eq!(
        theirs_size[2] == 0 && theirs_size[3] < 0x80,
        !long_title,
        "{what}"
      );
    }
  }
}

/// **F4 — FFmpeg's demuxer reads back the tags, the chapters and the
/// picture, in either version, unsynchronised or not.** A file of text
/// frames, a user-defined frame, a picture whose bytes are rich in `0xFF`
/// and three chapters: FFprobe states each tag under FFmpeg's name for
/// its frame, each chapter's span and title, and the picture as an
/// attached one of its codec, title and type — and FFmpeg hands the
/// picture's bytes back as they were. The report names the chapters
/// alone, which libmpg123's API hands over none of
/// ([`Uncarried::Id3v2ChaptersUnread`]).
///
/// **Named: FFmpeg misreads a version 2.3 tag that unsynchronisation
/// changed, and the writer says so at open.** The format unsynchronises
/// a version 2.3 tag whole, its frames' sizes counting the bytes before
/// the zeros went in; FFmpeg's reader takes each size as the bytes in the
/// file (`id3v2.c` 955, 1002–1019), so it loses a frame's end to every
/// zero put in, and the frames after it with it. The same tag written so
/// is reported ([`Uncarried::Id3v2Unsynchronised`], and as mpg123 skips
/// it whole, [`Uncarried::Id3v2Skipped`]) — and no other of the four is
/// — and FFmpeg does not read it back whole: were it ever to,
/// this law fails, and the report's line has had its day. The `id3` crate
/// reads such a tag as the format says (the laws in `tests/readers.rs`).
///
/// **Not named for FFmpeg: a zero after the last frame.** A version 2.3
/// tag whose last frame ends on `0xFF`, and has no other byte the scheme
/// changes, takes a zero after that frame — before the padding, or at
/// the tag's end — which FFmpeg takes for padding: it reads the tag
/// right, and the report names the tag for mpg123 alone, which skips it
/// ([`Uncarried::Id3v2Skipped`]).
#[test]
#[ignore = "requires the ffmpeg and ffprobe CLIs"]
fn f4_ffmpegs_demuxer_reads_back_the_tags() {
  let corpus = Corpus::new();
  let picture = cover(&corpus);
  let source = &SOURCES[0];
  let reference = corpus.reference(source, "reference.mp3", &[]);
  let reference = Parsed::read(&reference);
  let xing = reference.xing().expect("FFmpeg wrote a Xing frame");

  let titles = [
    [TextFrame::new(FrameId::TIT2, "Opening")],
    [TextFrame::new(FrameId::TIT2, "Zwischenspiel — entr’acte")],
    [TextFrame::new(FrameId::TIT2, "End")],
  ];
  let chapters = [
    Chapter::new(0, 1000, &titles[0]),
    Chapter::new(1000, 2500, &titles[1]),
    Chapter::new(2500, 3000, &titles[2]),
  ];
  let pictures = [Picture::new(&picture)
    .with_kind(PictureType::FrontCover)
    .with_description("Front")];
  for (version, unsynchronisation) in [
    (Id3v2Version::V3, false),
    (Id3v2Version::V3, true),
    (Id3v2Version::V4, false),
    (Id3v2Version::V4, true),
  ] {
    let year = match version {
      Id3v2Version::V3 => FrameId::TYER,
      Id3v2Version::V4 => FrameId::TDRC,
    };
    // Version 2.3's UCS-2 holds nothing past U+FFFF.
    let mood = match version {
      Id3v2Version::V3 => "café ☃ \u{FFFD}",
      Id3v2Version::V4 => "café ☃ 𝄞",
    };
    let text = [
      TextFrame::new(FrameId::TIT2, "Chirp ÿ\u{FFE0}"),
      TextFrame::new(FrameId::TPE1, "The Sweeps"),
      TextFrame::new(FrameId::TALB, "Laws of the Writer"),
      TextFrame::new(year, "2026"),
      TextFrame::new(FrameId::TRCK, "3/12"),
      TextFrame::new(FrameId::TCON, "Electronic"),
      TextFrame::user("mood", mood),
    ];
    let tag = Id3v2::new()
      .with_version(version)
      .with_unsynchronisation(unsynchronisation)
      .with_text(&text)
      .with_pictures(&pictures)
      .with_chapters(&chapters);
    let what = format!("{version:?}, unsynchronised: {unsynchronisation}");
    let options = like(source, &xing).with_id3v2(tag);
    let gapless = Gapless::new(xing.delay, xing.padding).expect("twelve bits each");
    let (stream, finished) = write(&options, reference.audio().iter().copied(), |writer| {
      writer.set_gapless(gapless)
    });
    let ours = corpus.put("ours.mp3", &stream);

    let probed = corpus.probe(&["-show_format", "-show_streams", "-show_chapters"], &ours);
    let tags = &probed["format"]["tags"];
    if matches!(version, Id3v2Version::V3) && unsynchronisation {
      // Named by the writer, and misread by FFmpeg — and skipped by
      // mpg123 (B6).
      assert_eq!(
        beside_delay(&finished),
        [Uncarried::Id3v2Unsynchronised, Uncarried::Id3v2Skipped],
        "{what}"
      );
      let chapters = probed["chapters"].as_array().map_or(0, Vec::len);
      assert!(
        tags["title"] != "Chirp ÿ\u{FFE0}" || chapters != 3,
        "{what}: FFmpeg reads the tag whole, and the report still names it"
      );
      continue;
    }
    // libmpg123 hands over no chapter.
    assert_eq!(
      beside_delay(&finished),
      [Uncarried::Id3v2ChaptersUnread],
      "{what}"
    );
    for (name, value) in [
      ("title", "Chirp ÿ\u{FFE0}"),
      ("artist", "The Sweeps"),
      ("album", "Laws of the Writer"),
      ("date", "2026"),
      ("track", "3/12"),
      ("genre", "Electronic"),
      ("mood", mood),
    ] {
      assert_eq!(tags[name], value, "{what}: {name}");
    }
    let read: Vec<(f64, f64, &str)> = probed["chapters"]
      .as_array()
      .expect("chapters")
      .iter()
      .map(|chapter| {
        (
          number(&chapter["start_time"]),
          number(&chapter["end_time"]),
          chapter["tags"]["title"].as_str().expect("a title"),
        )
      })
      .collect();
    assert_eq!(
      read,
      [
        (0.0, 1.0, "Opening"),
        (1.0, 2.5, "Zwischenspiel — entr’acte"),
        (2.5, 3.0, "End"),
      ],
      "{what}"
    );
    let attached = probed["streams"]
      .as_array()
      .expect("streams")
      .iter()
      .find(|stream| stream["codec_type"] == "video")
      .unwrap_or_else(|| panic!("{what}: no picture"));
    assert_eq!(attached["codec_name"], "png", "{what}");
    assert_eq!(attached["disposition"]["attached_pic"], 1, "{what}");
    assert_eq!(attached["tags"]["title"], "Front", "{what}");
    assert_eq!(attached["tags"]["comment"], "Cover (front)", "{what}");
    let handed_back = corpus.ffmpeg(&[
      "-i", "ours.mp3", "-map", "0:v:0", "-c", "copy", "-f", "data", "-",
    ]);
    assert!(handed_back == picture, "{what}: the picture's bytes");
    // And the audio behind the tag is all there.
    let counted = corpus.probe(&["-count_packets", "-show_streams"], &ours);
    assert_eq!(
      number(&audio(&counted)["nb_read_packets"]),
      reference.audio().len() as f64,
      "{what}"
    );
  }

  // A zero after the last frame, and none before: read right by FFmpeg,
  // and named for mpg123 alone, which skips it.
  let text = [TextFrame::new(FrameId::TIT2, "Chirp")];
  // A bitmap of one pixel, its row padded to four bytes with `0xFF`: no
  // other `0xFF` in it.
  let mut data = Vec::new();
  data.extend_from_slice(b"BM");
  for field in [58u32, 0, 54, 40, 1, 1] {
    data.extend_from_slice(&field.to_le_bytes());
  }
  data.extend_from_slice(&[1, 0, 24, 0]);
  for field in [0u32, 4, 2835, 2835, 0, 0] {
    data.extend_from_slice(&field.to_le_bytes());
  }
  data.extend_from_slice(&[0x40, 0x80, 0xC0, 0xFF]);
  assert_eq!(data.len(), 58);
  let pictures = [Picture::new(&data).with_kind(PictureType::FrontCover)];
  for padding in [0, 10] {
    let tag = Id3v2::new()
      .with_version(Id3v2Version::V3)
      .with_unsynchronisation(true)
      .with_text(&text)
      .with_pictures(&pictures)
      .with_padding(padding);
    let plain = tag.with_unsynchronisation(false).encode().unwrap().len();
    assert_eq!(tag.encode().unwrap().len(), plain + 1, "a zero went in");
    let options = like(source, &xing).with_id3v2(tag);
    let gapless = Gapless::new(xing.delay, xing.padding).expect("twelve bits each");
    let (stream, finished) = write(&options, reference.audio().iter().copied(), |writer| {
      writer.set_gapless(gapless)
    });
    assert_eq!(
      beside_delay(&finished),
      [Uncarried::Id3v2Skipped],
      "padding {padding}"
    );
    corpus.put("ours.mp3", &stream);
    let probed = corpus.probe(&["-show_format"], &corpus.path("ours.mp3"));
    assert_eq!(
      probed["format"]["tags"]["title"], "Chirp",
      "padding {padding}"
    );
    let handed_back = corpus.ffmpeg(&[
      "-i", "ours.mp3", "-map", "0:v:0", "-c", "copy", "-f", "data", "-",
    ]);
    assert_eq!(handed_back, data, "padding {padding}: the picture's bytes");
  }

  // The ID3v1 tag, which FFmpeg reads where no ID3v2 tag gave it a tag.
  let ours = corpus.put(
    "ours.mp3",
    &rewrite(&reference, &like(source, &xing).with_id3v1(id3v1())),
  );
  let probed = corpus.probe(&["-show_format"], &ours);
  let tags = &probed["format"]["tags"];
  for (name, value) in [
    ("title", "Chirp"),
    ("artist", "The Sweeps"),
    ("album", "Laws of the Writer"),
    ("date", "2026"),
    ("comment", "by hand"),
    ("track", "3"),
    ("genre", "Electronic"),
  ] {
    assert_eq!(tags[name], value, "ID3v1: {name}");
  }
}

/// **F5 — FFmpeg's demuxer seeks by the table of contents to a frame of
/// the stream, near the time asked for, and the frame the table's bytes
/// name; symphonia, which seeks without the table, lands beside it.** In
/// a variable bit rate file of libmp3lame's frames, asked for a time with
/// `-usetoc 1`, FFmpeg's demuxer lands on the first byte of one of the
/// frames that were handed in, and states the time of the table's entry
/// it took. That frame is the last to start at or before the byte the
/// entry names, read from the table's bytes and the frames' places alone
/// (`Parsed::toc_frame`), as FFprobe seeks back; its
/// own time is within a 64th of the stream of the time asked for; and
/// FFmpeg lands in its own muxer's file on the same frame, the table
/// being FFmpeg's entry for entry (law F2). symphonia's sample-accurate
/// seek on the same file to the entry's time — found by reading the
/// frames, not the table — hands out the frame that holds that time or
/// one of the three before it, which its decoder takes the bit reservoir
/// from. A picture of 1 MiB before the stream moves no landing.
#[test]
#[ignore = "requires the ffmpeg and ffprobe CLIs"]
fn f5_ffmpegs_demuxer_seeks_by_the_table_of_contents() {
  let corpus = Corpus::new();
  let source = SOURCES
    .iter()
    .find(|source| source.vbr)
    .expect("a variable bit rate source");
  let theirs = corpus.reference(source, "reference.mp3", &[]);
  let reference = Parsed::read(&theirs);
  let xing = reference.xing().expect("FFmpeg wrote a Xing frame");
  let mut picture = vec![0x5Au8; 1 << 20];
  picture[..3].copy_from_slice(&[0xFF, 0xD8, 0xFF]);
  let pictures = [Picture::new(&picture).with_kind(PictureType::FrontCover)];
  let header = FrameHeader::parse(reference.audio()[0][..4].try_into().unwrap()).unwrap();
  let spf = header.samples() as u64;
  let frames = reference.audio().len() as u64;
  // FFmpeg's time base, 1/14112000, which every sample rate divides.
  let tick = 14_112_000 / source.sample_rate as u64;
  let duration = frames * spf * tick;

  // Where FFmpeg lands in `file`, asked for `seconds`: the frame, by its
  // first byte, and the time it states.
  let landing = |file: &str, starts: &[usize], seconds: f64| {
    let interval = format!("{seconds}%+#1");
    let probed = corpus.probe(
      &[
        "-usetoc",
        "1",
        "-select_streams",
        "a:0",
        "-read_intervals",
        &interval,
        "-show_entries",
        "packet=pos,pts",
      ],
      &corpus.path(file),
    );
    let pos = number(&probed["packets"][0]["pos"]) as usize;
    let frame = starts
      .binary_search(&pos)
      .unwrap_or_else(|_| panic!("{file}, {seconds:.3} s: byte {pos} is no frame's first"));
    (frame, number(&probed["packets"][0]["pts"]) as u64)
  };
  let reference_starts = reference.audio_starts();
  let mut seen = Vec::new();
  for tagged in [false, true] {
    let mut options = like(source, &xing);
    if tagged {
      options = options.with_id3v2(Id3v2::new().with_pictures(&pictures));
    }
    let ours = rewrite(&reference, &options);
    corpus.put("ours.mp3", &ours);
    let written = Parsed::read(&ours);
    let starts = written.audio_starts();
    let mut landings = Vec::new();
    for percent in [10, 25, 40, 50, 65, 75, 80, 90, 95] {
      let what = format!("{percent}%, tagged: {tagged}");
      let asked = (duration * percent / 100) as f64 / 14_112_000.0;
      let (frame, pts) = landing("ours.mp3", &starts, asked);
      // The entry FFmpeg took, by the time it states (`av_rescale`), and
      // the frame its byte names.
      let entry = (0..100u64)
        .find(|&entry| (entry * duration + 50) / 100 == pts)
        .unwrap_or_else(|| panic!("{what}: {pts} is no entry's time"));
      assert_eq!(frame, written.toc_frame(entry as usize), "{what}");
      let found = (frame as u64 * spf * tick) as f64 / 14_112_000.0;
      let stream = (duration as f64) / 14_112_000.0;
      assert!(
        (found - asked).abs() <= stream / 64.0,
        "{what}: asked for {asked:.3} s, landed at {found:.3} s"
      );
      if !tagged {
        assert_eq!(
          frame,
          landing("reference.mp3", &reference_starts, asked).0,
          "{what}"
        );
      }
      // symphonia, to the entry's time, by the frames.
      let held = entry * frames / 100;
      let seek = support::symphonia_seek(&ours, held, spf);
      let landed = reference
        .audio()
        .iter()
        .position(|audio| **audio == *seek.packet)
        .unwrap_or_else(|| panic!("{what}: symphonia hands out no frame handed in"));
      assert!(
        (held.saturating_sub(3)..=held).contains(&(landed as u64)),
        "{what}: frame {held} asked, symphonia lands on {landed}"
      );
      eprintln!(
        "{what}: entry {entry}, frame {held}; FFmpeg lands on {frame}, symphonia on {landed}"
      );
      landings.push((frame, landed));
    }
    seen.push(landings);
  }
  assert_eq!(seen[0], seen[1], "a 1 MiB tag moves a landing");
}

/// **F6 — a sink that cannot seek gets FFmpeg's stream too: no Xing
/// frame.** Written to a pipe, FFmpeg's muxer writes its ID3v2 tag, the
/// frames and its ID3v1 tag, and no Xing frame (`mp3enc.c` 162–163); this
/// crate's stream for [`Sink::Unseekable`] is that stream — the same tag
/// (law F2), and after it byte for byte — and its report names what the
/// missing frame would have held, and the ID3v1 tag FFmpeg's demuxer
/// reads none of beside the ID3v2 tag. FFmpeg's demuxer still reads
/// every frame back.
#[test]
#[ignore = "requires the ffmpeg and ffprobe CLIs"]
fn f6_a_sink_that_cannot_seek_gets_ffmpegs_stream() {
  let corpus = Corpus::new();
  for source in [&SOURCES[0], &SOURCES[1]] {
    let mut args = vec!["-f", "lavfi", "-i", source.signal];
    args.extend_from_slice(METADATA);
    args.extend_from_slice(&["-c:a", "libmp3lame"]);
    args.extend_from_slice(source.coding);
    args.extend_from_slice(&["-write_id3v1", "1", "-f", "mp3", "pipe:1"]);
    let theirs = corpus.ffmpeg(&args);
    let reference = Parsed::read(&theirs);
    assert!(
      reference.xing().is_none(),
      "FFmpeg wrote a Xing frame to a pipe"
    );
    let tag = OwnedTag::read(reference.id3v2, ChapterSizes::Plain);

    let (ours, finished) = tag.with(|tag| {
      let options = Options::new(Layer::III)
        .with_sink(Sink::Unseekable)
        .with_encoder(Encoder::LAVF)
        .with_id3v2(tag)
        .with_id3v1(id3v1());
      write(&options, reference.frames.iter().copied(), |writer| {
        writer.set_gapless(Gapless::new(576, 1000).unwrap())
      })
    });
    assert!(finished.patch().is_none());
    // Of the frames of more than one bit rate, nobody stated the kind.
    let kind = source.vbr.then_some(Uncarried::BitRateKind {
      read: BitRateKind::Constant,
    });
    let expected: Vec<Uncarried> = [
      Uncarried::Id3v1Unread,
      Uncarried::FrameCount,
      Uncarried::SeekTable,
      Uncarried::AudioChecksum,
      Uncarried::Encoder,
    ]
    .into_iter()
    .chain(kind)
    .chain([Uncarried::Gapless {
      delay: 576,
      padding: 1000,
    }])
    .collect();
    assert_eq!(beside_delay(&finished), expected, "{}", source.name);
    let written = Parsed::read(&ours);
    assert!(written.xing().is_none());
    same_tag(written.id3v2, reference.id3v2, source.name);
    assert!(
      ours[written.id3v2.len()..] == theirs[reference.id3v2.len()..],
      "{}: not FFmpeg's stream after the tag",
      source.name
    );

    let path = corpus.put("ours.mp3", &ours);
    let probed = corpus.probe(&["-count_packets", "-show_streams"], &path);
    assert_eq!(
      number(&audio(&probed)["nb_read_packets"]),
      reference.frames.len() as f64,
      "{}",
      source.name
    );
  }
}

/// **F7 — a layer II stream is FFmpeg's raw stream: the frames, and
/// nothing else.** FFmpeg's MP2 encoder's frames, written by its raw
/// muxer (`ff_mp2_muxer`, `rawenc.c`), are the file this crate writes of
/// them; tags offered to such a stream are reported, not written, as is
/// the count of its frames; and FFmpeg's demuxer reads the frames back as layer II.
#[test]
#[ignore = "requires the ffmpeg and ffprobe CLIs"]
fn f7_a_layer_two_stream_is_ffmpegs_raw_stream() {
  let corpus = Corpus::new();
  for (rate, coding) in [
    ("44100", ["-ac", "2", "-b:a", "192k"]),
    ("24000", ["-ac", "1", "-b:a", "64k"]),
  ] {
    let signal = format!("sine=frequency=440:sample_rate={rate}:duration=2");
    let mut args = vec!["-f", "lavfi", "-i", signal.as_str(), "-c:a", "mp2"];
    args.extend_from_slice(&coding);
    args.extend_from_slice(&["-f", "mp2", "reference.mp2"]);
    corpus.ffmpeg(&args);
    let theirs = std::fs::read(corpus.path("reference.mp2")).unwrap();
    let reference = Parsed::read(&theirs);
    assert!(reference.id3v2.is_empty() && reference.id3v1.is_none());

    let text = [TextFrame::new(FrameId::TIT2, "Chirp")];
    let options = Options::new(Layer::II)
      .with_id3v2(Id3v2::new().with_text(&text))
      .with_id3v1(id3v1());
    let (ours, finished) = write(&options, reference.frames.iter().copied(), |_| {});
    assert!(ours == theirs, "{rate} Hz: not FFmpeg's stream");
    assert_eq!(
      beside_delay(&finished),
      [Uncarried::Id3v2, Uncarried::Id3v1, Uncarried::FrameCount]
    );
    assert_eq!(finished.frames(), reference.frames.len() as u64);
    assert_eq!(finished.samples(), reference.frames.len() as u64 * 1152);

    let path = corpus.put("ours.mp2", &ours);
    let probed = corpus.probe(&["-count_packets", "-show_streams"], &path);
    let stream = audio(&probed);
    assert_eq!(stream["codec_name"], "mp2", "{rate} Hz");
    assert_eq!(number(&stream["sample_rate"]), rate.parse::<f64>().unwrap());
    assert_eq!(
      number(&stream["nb_read_packets"]),
      reference.frames.len() as f64,
      "{rate} Hz"
    );
  }
}

/// **F8 — FFmpeg's demuxer reads back a layer I stream.** FFmpeg has no
/// layer I encoder, so the frames are silence made by hand; its demuxer
/// counts them, and names the codec.
#[test]
#[ignore = "requires the ffmpeg and ffprobe CLIs"]
fn f8_ffmpegs_demuxer_reads_back_a_layer_one_stream() {
  let corpus = Corpus::new();
  // MPEG-1 layer I at 192 kbit/s and 44.1 kHz, padded every other frame.
  let frames: Vec<Vec<u8>> = (0..200)
    .map(|index| {
      support::silent(support::header(
        Version::Mpeg1,
        Layer::I,
        6,
        0,
        index % 2 == 1,
        mpegoat::ChannelMode::Stereo,
      ))
    })
    .collect();
  let (ours, finished) = write(
    &Options::new(Layer::I),
    frames.iter().map(Vec::as_slice),
    |_| {},
  );
  assert!(ours == frames.concat());
  assert_eq!(beside_delay(&finished), [Uncarried::FrameCount]);
  assert_eq!(finished.samples(), 200 * 384);
  let path = corpus.put("ours.mp1", &ours);
  let probed = corpus.probe(&["-count_packets", "-show_streams"], &path);
  let stream = audio(&probed);
  assert_eq!(stream["codec_name"], "mp1");
  assert_eq!(number(&stream["sample_rate"]), 44_100.0);
  assert_eq!(number(&stream["channels"]), 2.0);
  assert_eq!(number(&stream["nb_read_packets"]), 200.0);
  // And decodes them: 384 samples a frame.
  assert_eq!(corpus.decode(&path).len(), 200 * 384 * 2 * 2);
}

/// **F9 — FFmpeg takes the delay and padding beside an encoder it knows,
/// and beside no other; and the report says so before FFmpeg does.** The
/// same frames and the same delay and padding, under one encoder string
/// after another. Beside a string that opens with `LAME`, `Lavf` or
/// `Lavc`, FFmpeg decodes the source's samples, no more and no fewer, and
/// the report is empty. Beside any other, and beside none — the options'
/// default — the two numbers are in the file and FFmpeg trims nothing: it
/// decodes every sample the frames code, and the report names the delay
/// and padding as not heeded ([`Uncarried::GaplessUnheeded`]).
///
/// And a string it knows is acted on alone: beside one, with no delay
/// stated, FFmpeg drops the decoder's own 529 samples from the start, and
/// the report names it ([`Uncarried::DecoderDelayTrimmed`]); beside none
/// it drops nothing. A delay and padding of zero stated on purpose is the
/// same file as none stated, and FFmpeg decodes it the same: it starts
/// where that states, and ends 529 samples before, as of any padding below
/// the decoder's delay, which the report names
/// ([`Uncarried::PaddingBelowDecoderDelay`]); and beside a string FFmpeg
/// does not heed, as it names any delay stated there.
#[test]
#[ignore = "requires the ffmpeg and ffprobe CLIs"]
fn f9_ffmpeg_takes_the_trim_beside_an_encoder_it_knows() {
  let corpus = Corpus::new();
  for source in SOURCES {
    let reference = corpus.reference(source, "reference.mp3", &[]);
    let reference = Parsed::read(&reference);
    let xing = reference.xing().expect("FFmpeg wrote a Xing frame");
    let stated = Gapless::new(xing.delay, xing.padding).expect("twelve bits each");
    assert!(!stated.is_none(), "{}", source.name);
    let header = FrameHeader::parse(reference.audio()[0][..4].try_into().unwrap()).unwrap();
    let coded = reference.audio().len() as u64 * header.samples() as u64;
    // The samples FFmpeg decodes of the frames under `encoder` and
    // `gapless` — stated, or not — per channel, and what the writer
    // reported of FFmpeg.
    let heard = |encoder: Encoder, gapless: Option<Gapless>| {
      let options = like(source, &xing).with_encoder(encoder);
      let (stream, finished) = write(&options, reference.audio().iter().copied(), |writer| {
        if let Some(gapless) = gapless {
          writer.set_gapless(gapless)
        }
      });
      let ours = corpus.put("ours.mp3", &stream);
      let decoded = corpus.decode(&ours).len() as u64;
      let mut report = finished.report().uncarried().to_vec();
      report.retain(|line| {
        !matches!(
          line,
          Uncarried::DecoderDelayTrimmed {
            reader: Reader::Mpg123
          }
        )
      });
      (decoded / (source.channels as u64 * 2), report)
    };

    for name in [&b"LAME3.100"[..], b"Lavf", b"Lavf lame", b"Lavc62.11"] {
      let what = format!("{} beside {:?}", source.name, String::from_utf8_lossy(name));
      let encoder = Encoder::new(name).unwrap();
      let (samples, report) = heard(encoder, Some(stated));
      assert_eq!(samples, source.samples, "{what}");
      assert!(report.is_empty(), "{what}: {report:?}");
      // Zeros stated, or nothing, and trimmed by the decoder's delay all
      // the same: named as the end zeros state, and as the start nothing
      // stated.
      let dropped = vec![Uncarried::DecoderDelayTrimmed {
        reader: Reader::Ffmpeg,
      }];
      let below = vec![Uncarried::PaddingBelowDecoderDelay { padding: 0 }];
      for (gapless, named) in [(Some(Gapless::NONE), below), (None, dropped)] {
        let (samples, report) = heard(encoder, gapless);
        assert_eq!(samples, coded - Gapless::DECODER_DELAY as u64, "{what}");
        assert_eq!(report, named, "{what}, {gapless:?}");
      }
    }
    // A Xing frame of a higher rate than its constant frames, signed
    // `Xing`: of a variable one to libmpg123, beside no encoder string.
    let rate = |frame: &[u8]| frame[2] >> 4;
    let raised = !source.vbr && rate(reference.audio()[0]) != rate(reference.frames[0]);
    for name in [&b""[..], b"mpegoat", b"lame3.100", b"Lav"] {
      let what = format!("{} beside {:?}", source.name, String::from_utf8_lossy(name));
      let encoder = Encoder::new(name).unwrap();
      let kind = (raised && name.is_empty()).then_some(Uncarried::BitRateKind {
        read: BitRateKind::Variable,
      });
      for gapless in [stated, Gapless::NONE] {
        let (samples, report) = heard(encoder, Some(gapless));
        assert_eq!(samples, coded, "{what}, {gapless:?}: nothing trimmed");
        let unheeded = Uncarried::GaplessUnheeded {
          delay: gapless.delay(),
          padding: gapless.padding(),
        };
        let below =
          (gapless == Gapless::NONE).then_some(Uncarried::PaddingBelowDecoderDelay { padding: 0 });
        let expected: Vec<Uncarried> = below.into_iter().chain(kind).chain([unheeded]).collect();
        assert_eq!(report, expected, "{what}");
      }
      // Nothing stated: nothing trimmed, and nothing to say of the trim.
      let (samples, report) = heard(encoder, None);
      assert_eq!(samples, coded, "{what}");
      assert_eq!(report, Vec::from_iter(kind), "{what}");
    }
  }
}

/// **F10 — FFmpeg drops the count of a stream so short that the ID3v1
/// tag after it is over a sixteenth of it, and the report says so before
/// FFmpeg does.** Three frames of silence, 1983 bytes with the Xing
/// frame, and the same with a byte of padding more, 1984: each with
/// LAME's string, a delay of 576 and a padding of 1000, and with an
/// ID3v1 tag and without. Read by the file's path, FFmpeg warns of a
/// concatenated file exactly where the report names the count as dropped
/// ([`Uncarried::FrameCountUnheeded`]): there it takes the delay, and
/// decodes what the count would have cut off; elsewhere it takes both.
#[test]
#[ignore = "requires the ffmpeg and ffprobe CLIs"]
fn f10_ffmpeg_drops_the_count_where_the_report_says() {
  let corpus = Corpus::new();
  let at = |bit_rate, padding| {
    silent(header(
      Version::Mpeg1,
      Layer::III,
      bit_rate,
      0,
      padding,
      ChannelMode::Stereo,
    ))
  };
  let gapless = Gapless::new(576, 1000).unwrap();
  let options = Options::new(Layer::III).with_encoder(Encoder::new(b"LAME3.100").unwrap());
  let tagged = options.with_id3v1(Id3v1::new().with_title("F10"));
  let coded = 3 * 1152;
  let trimmed = coded - 576 - 1000;
  let uncut = coded - 576 - Gapless::DECODER_DELAY as usize;
  for (padded, bytes) in [(false, 1983), (true, 1984)] {
    let frames = [at(9, false), at(14, padded), at(1, true)];
    for (options, tag) in [(&tagged, true), (&options, false)] {
      let what = format!("{bytes} bytes, tag: {tag}");
      let (stream, finished) = write(options, frames.iter().map(Vec::as_slice), |writer| {
        writer.set_gapless(gapless)
      });
      assert_eq!(Parsed::read(&stream).xing().unwrap().bytes, bytes);
      let file = corpus.put("ours.mp3", &stream);
      let warned = corpus
        .warnings(&file)
        .contains("invalid concatenated file detected");
      let named = finished
        .report()
        .uncarried()
        .contains(&Uncarried::FrameCountUnheeded { bytes });
      assert_eq!(warned, named, "{what}");
      assert_eq!(named, tag && bytes == 1983, "{what}");
      let samples = corpus.decode(&file).len() / (2 * 2);
      assert_eq!(samples, if named { uncut } else { trimmed }, "{what}");
    }
  }
}

/// The sources are told apart by what the laws need of them.
#[test]
#[ignore = "requires the ffmpeg and ffprobe CLIs"]
fn the_sources_meet_every_place_a_xing_tag_lies_at() {
  let corpus = Corpus::new();
  let mut places: Vec<usize> = SOURCES
    .iter()
    .map(|source: &Source| {
      let reference = corpus.reference(source, "reference.mp3", &[]);
      let parsed = Parsed::read(&reference);
      let xing = parsed.xing().expect("a Xing frame");
      // A source is of a variable bit rate where its frames say so.
      let rates: std::collections::BTreeSet<Option<u32>> = parsed
        .audio()
        .iter()
        .map(|frame| {
          FrameHeader::parse(frame[..4].try_into().unwrap())
            .unwrap()
            .bit_rate()
        })
        .collect();
      assert_eq!(rates.len() > 1, source.vbr, "{}", source.name);
      xing.at
    })
    .collect();
  places.sort_unstable();
  places.dedup();
  assert_eq!(places, [4 + 9, 4 + 17, 4 + 32]);
}
