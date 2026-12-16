//! The laws two readers that share none of the writer's code hold it to:
//! symphonia's demuxer reads back the frames, the duration and the gapless
//! trim, and the `id3` crate reads back the tags.
//!
//! The frames are made by hand, so these laws need no CLI and run
//! everywhere the crate's tests do.

// The readers are other crates' code, which Miri would spend its hours in.
#![cfg(not(miri))]

mod support;

use std::{io::Cursor, num::NonZeroU8};

use mpegoat::{
  BitRateKind, ChannelMode, Chapter, Encoder, FrameHeader, FrameId, Gapless, Id3v1, Id3v1Field,
  Id3v2, Id3v2Version, Layer, Options, Picture, PictureType, Place, TextFrame, Uncarried, Version,
};
use support::{
  Corpus, Parsed, SOURCES, beside_delay, filled, header, silent, symphonia_seek, write,
};
use symphonia::core::{
  codecs::{
    CodecParameters,
    audio::well_known::{CODEC_ID_MP1, CODEC_ID_MP2, CODEC_ID_MP3},
  },
  formats::{FormatOptions, FormatReader, TrackType, probe::Hint},
  io::{MediaSourceStream, MediaSourceStreamOptions},
  meta::MetadataOptions,
};

/// What symphonia's demuxer read of a stream.
struct Demuxed {
  codec: symphonia::core::codecs::audio::AudioCodecId,
  sample_rate: u32,
  channels: usize,
  /// The samples of the track, the delay and padding taken off.
  num_frames: Option<u64>,
  delay: Option<u32>,
  padding: Option<u32>,
  /// Each packet's bytes.
  packets: Vec<Box<[u8]>>,
}

/// Reads `stream` with symphonia's demuxer, from its first packet to its
/// last.
fn demux(stream: &[u8]) -> Demuxed {
  let source = MediaSourceStream::new(
    Box::new(Cursor::new(stream.to_vec())),
    MediaSourceStreamOptions::default(),
  );
  let mut reader: Box<dyn FormatReader> = symphonia::default::get_probe()
    .probe(
      Hint::new().with_extension("mp3"),
      source,
      FormatOptions::default(),
      MetadataOptions::default(),
    )
    .expect("symphonia takes the stream for MPEG audio");
  let track = reader
    .default_track(TrackType::Audio)
    .expect("an audio track")
    .clone();
  let Some(CodecParameters::Audio(parameters)) = &track.codec_params else {
    panic!("no audio parameters");
  };
  let mut packets = Vec::new();
  while let Some(packet) = reader.next_packet().expect("a packet") {
    packets.push(packet.data);
  }
  Demuxed {
    codec: parameters.codec,
    sample_rate: parameters.sample_rate.expect("a sample rate"),
    channels: parameters.channels.as_ref().expect("channels").count(),
    num_frames: track.num_frames,
    delay: track.delay,
    padding: track.padding,
    packets,
  }
}

/// A stream's frames, made by hand: of one header's version, layer,
/// sample rate and mode, at the bit rates of `rates` in turn, padded
/// every third frame, each told apart by its bytes.
fn frames(
  version: Version,
  layer: Layer,
  sample_rate: u32,
  mode: ChannelMode,
  rates: &[u32],
  count: usize,
) -> Vec<Vec<u8>> {
  (0..count)
    .map(|index| {
      let rate = rates[index % rates.len()];
      let header = header(version, layer, rate, sample_rate, index % 3 == 2, mode);
      filled(header, index as u64 + 1)
    })
    .collect()
}

/// **R1 — an independent demuxer reads back each frame as it was handed
/// in, and the Xing frame as none of them.** For streams made by hand of
/// every layer and version, one channel and two, constant and variable
/// bit rate, symphonia names the codec, the sample rate and the channels,
/// and its packets are the frames that were handed in, byte for byte and
/// in order — the reserved frame, filled in, is not among them. Where
/// there is a Xing frame it takes the track's length from it: the frames'
/// samples, less the delay and padding that were stated.
#[test]
fn r1_an_independent_demuxer_reads_back_each_frame() {
  let streams = [
    (
      Version::Mpeg1,
      Layer::III,
      0,
      ChannelMode::JointStereo,
      &[9u32][..],
    ),
    (
      Version::Mpeg1,
      Layer::III,
      1,
      ChannelMode::Stereo,
      &[5, 9, 14, 1, 7][..],
    ),
    (
      Version::Mpeg1,
      Layer::III,
      2,
      ChannelMode::Mono,
      &[3, 6][..],
    ),
    (
      Version::Mpeg2,
      Layer::III,
      0,
      ChannelMode::DualChannel,
      &[8][..],
    ),
    (
      Version::Mpeg2,
      Layer::III,
      1,
      ChannelMode::Mono,
      &[1, 4, 14][..],
    ),
    (
      Version::Mpeg25,
      Layer::III,
      2,
      ChannelMode::Stereo,
      &[2, 3][..],
    ),
    (Version::Mpeg25, Layer::III, 0, ChannelMode::Mono, &[1][..]),
    (Version::Mpeg1, Layer::II, 0, ChannelMode::Stereo, &[10][..]),
    (Version::Mpeg2, Layer::II, 1, ChannelMode::Mono, &[4, 6][..]),
    (
      Version::Mpeg1,
      Layer::I,
      1,
      ChannelMode::Stereo,
      &[6, 9][..],
    ),
    (Version::Mpeg2, Layer::I, 2, ChannelMode::Mono, &[3][..]),
  ];
  for (version, layer, sample_rate, mode, rates) in streams {
    let made = frames(version, layer, sample_rate, mode, rates, 150);
    let first = FrameHeader::parse(made[0][..4].try_into().unwrap()).unwrap();
    let what = format!("{version:?} {layer:?} {mode:?} {rates:?}");
    let options = Options::new(layer).with_encoder(Encoder::new(b"LAME3.100").unwrap());
    let gapless = Gapless::new(576, 1200).unwrap();
    let (stream, finished) = write(&options, made.iter().map(Vec::as_slice), |writer| {
      writer.set_gapless(gapless)
    });
    assert_eq!(finished.frames(), 150);
    assert_eq!(finished.header(), Some(first));

    let read = demux(&stream);
    let codec = match layer {
      Layer::I => CODEC_ID_MP1,
      Layer::II => CODEC_ID_MP2,
      Layer::III => CODEC_ID_MP3,
    };
    assert_eq!(read.codec, codec, "{what}");
    assert_eq!(read.sample_rate, first.sample_rate(), "{what}");
    assert_eq!(read.channels, first.channels() as usize, "{what}");
    assert_eq!(read.packets.len(), made.len(), "{what}");
    for (index, (packet, frame)) in read.packets.iter().zip(&made).enumerate() {
      assert!(
        **packet == **frame,
        "{what}: packet {index} is not frame {index}"
      );
    }

    let coded = 150 * first.samples() as u64;
    assert_eq!(finished.samples(), coded);
    if layer == Layer::III {
      // The decoder's own delay comes off the start, and is part of the
      // padding at the end.
      assert_eq!(read.delay, Some(576 + 529), "{what}");
      assert_eq!(read.padding, Some(1200 - 529), "{what}");
      assert_eq!(read.num_frames, Some(coded - 576 - 1200), "{what}");
    } else {
      // Frames alone: nothing states a trim, and a reader takes the
      // length from the frames it counts.
      assert_eq!((read.delay, read.padding), (None, None), "{what}");
      // Of frames of more than one bit rate, nobody stated the kind.
      let kind = (rates.len() > 1).then_some(Uncarried::BitRateKind {
        read: BitRateKind::Constant,
      });
      let expected: Vec<Uncarried> = [Uncarried::FrameCount, Uncarried::Encoder]
        .into_iter()
        .chain(kind)
        .chain([Uncarried::Gapless {
          delay: 576,
          padding: 1200,
        }])
        .collect();
      assert_eq!(finished.report().uncarried(), expected, "{what}");
    }
  }
}

/// **R2 — the Xing tag's CRC is the one a reader checks, wherever the tag
/// lies; and the reader's gate on the encoder is the one the report goes
/// by.** symphonia checks the tag's CRC of a frame LAME names, over every
/// byte before it, and drops the delay and padding of a tag that fails.
/// It takes them from this crate's frame at each of the tag's four places
/// — MPEG-1 and the lower sampling frequencies, one channel and two — and
/// drops them once a bit of the frame is flipped; so the CRC written is
/// the one checked.
///
/// And it takes them only beside an encoder string that opens with
/// `LAME`, `Lavf` or `Lavc`, as FFmpeg does (the law F9): beside any
/// other, and beside none, the frame states the trim all the same and
/// the reader takes none of it. That is [`Encoder::is_heeded`], string
/// for string — and what the report said of each stream before a reader
/// did ([`Uncarried::GaplessUnheeded`]).
#[test]
fn r2_the_tags_crc_is_the_one_a_reader_checks() {
  for (version, mode) in [
    (Version::Mpeg1, ChannelMode::Stereo),
    (Version::Mpeg1, ChannelMode::Mono),
    (Version::Mpeg2, ChannelMode::JointStereo),
    (Version::Mpeg25, ChannelMode::Mono),
  ] {
    let made = frames(version, Layer::III, 0, mode, &[6, 9, 12], 60);
    let gapless = Gapless::new(1000, 2000).unwrap();
    let stream = |encoder: Encoder| {
      let options = Options::new(Layer::III)
        .with_encoder(encoder)
        .with_bit_rate_kind(BitRateKind::Variable);
      let (stream, finished) = write(&options, made.iter().map(Vec::as_slice), |writer| {
        writer.set_gapless(gapless)
      });
      (stream, beside_delay(&finished))
    };
    let what = format!("{version:?} {mode:?}");

    let (named, _) = stream(Encoder::new(b"LAME3.100").unwrap());
    let read = demux(&named);
    assert_eq!(
      (read.delay, read.padding),
      (Some(1529), Some(2000 - 529)),
      "{what}"
    );
    // One bit of the table of contents flipped: the CRC no longer holds,
    // and the reader takes no trim from the frame.
    let parsed = Parsed::read(&named);
    let at = parsed.xing().expect("a Xing frame").at + 60;
    let mut flipped = named.clone();
    flipped[at] ^= 0x10;
    let read = demux(&flipped);
    assert_eq!(
      (read.delay, read.padding),
      (None, None),
      "{what}: a failed CRC"
    );
    assert_eq!(read.packets.len(), 60, "{what}");

    // The reader's gate, string for string: stated in the frame whoever
    // is named, taken beside the names `is_heeded` knows, and reported
    // beside the others — none among them, the options' default.
    for name in [
      &b"LAME3.100"[..],
      b"LAME",
      b"Lavf",
      b"Lavf lame",
      b"Lavc62.11",
      b"",
      b"lame3.100",
      b"LAM",
      b"Lav",
      b"mpegoat",
      b"XLAME",
    ] {
      let what = format!("{what} beside {:?}", String::from_utf8_lossy(name));
      let encoder = Encoder::new(name).unwrap();
      let (stream, report) = stream(encoder);
      let xing = Parsed::read(&stream).xing().expect("a Xing frame");
      assert_eq!((xing.delay, xing.padding), (1000, 2000), "{what}");
      let read = demux(&stream);
      if encoder.is_heeded() {
        assert_eq!(
          (read.delay, read.padding),
          (Some(1529), Some(2000 - 529)),
          "{what}"
        );
        assert!(report.is_empty(), "{what}: {report:?}");
      } else {
        assert_eq!(
          (read.delay, read.padding),
          (Some(0), Some(0)),
          "{what}: the reader's gate"
        );
        assert_eq!(
          report,
          [Uncarried::GaplessUnheeded {
            delay: 1000,
            padding: 2000
          }],
          "{what}"
        );
      }
    }
    assert!(!Encoder::NONE.is_heeded());
  }
}

/// **R3 — an independent demuxer hears libmp3lame's audio at the source's
/// length.** For each of the corpus's sources, the stream written from
/// libmp3lame's frames with the delay and padding FFmpeg's muxer wrote is
/// read by symphonia as the source's samples, no more and no fewer.
/// `#[ignore]`d, for the `ffmpeg` CLI may not be installed.
#[test]
#[ignore = "requires the ffmpeg and ffprobe CLIs"]
fn r3_an_independent_demuxer_hears_the_sources_length() {
  let corpus = Corpus::new();
  for source in SOURCES {
    let reference = corpus.reference(source, "reference.mp3", &[]);
    let reference = Parsed::read(&reference);
    let xing = reference.xing().expect("FFmpeg wrote a Xing frame");
    let options = Options::new(Layer::III).with_encoder(Encoder::new(&xing.encoder).unwrap());
    let (stream, _) = write(&options, reference.audio().iter().copied(), |writer| {
      writer.set_gapless(Gapless::new(xing.delay, xing.padding).unwrap())
    });
    let read = demux(&stream);
    assert_eq!(
      read.packets.len(),
      reference.audio().len(),
      "{}",
      source.name
    );
    assert_eq!(read.sample_rate, source.sample_rate, "{}", source.name);
    assert_eq!(read.channels, source.channels as usize, "{}", source.name);
    assert_eq!(read.num_frames, Some(source.samples), "{}", source.name);
    // The trim it takes that length by: the delay with the decoder's own.
    assert_eq!(read.delay, Some(xing.delay + 529), "{}", source.name);
  }
}

/// A frame identifier's four characters.
fn name(id: FrameId) -> String {
  String::from_utf8(id.as_bytes().to_vec()).expect("four characters")
}

/// What the `id3` crate read of a text frame: its identifier and text,
/// or `TXXX`, its description and its value — a list's values with a NUL
/// between each two, and `TMCL`'s and `TIPL`'s pairs so too.
fn texts(frames: &[id3::Frame]) -> Vec<(String, Option<String>, String)> {
  frames
    .iter()
    .filter(|frame| frame.id().starts_with('T'))
    .map(|frame| {
      let content = frame.content();
      match (content.extended_text(), content.involved_people_list()) {
        (Some(user), _) => (
          frame.id().to_owned(),
          Some(user.description.clone()),
          user.value.clone(),
        ),
        (None, Some(people)) => (
          frame.id().to_owned(),
          None,
          people
            .items
            .iter()
            .flat_map(|item| [item.involvement.as_str(), item.involvee.as_str()])
            .collect::<Vec<&str>>()
            .join("\0"),
        ),
        (None, None) => (
          frame.id().to_owned(),
          None,
          content
            .text_values()
            .expect("a text frame")
            .collect::<Vec<&str>>()
            .join("\0"),
        ),
      }
    })
    .collect()
}

/// A text frame's values as [`texts`] has them.
fn values(frame: &TextFrame<'_>) -> String {
  frame.values().join("\0")
}

/// **R4 — an independent reader reads back every frame of the tag, in
/// either version, unsynchronised or not.** The `id3` crate reads the
/// text frames with their strings — ASCII, ISO-8859-1's range, the rest
/// of the basic plane, past it in version 2.4, whose UTF-8 holds it, and
/// the characters whose UTF-16 holds an `0xFF` — version 2.4's lists,
/// each value, and `TMCL`'s pairs, the user-defined frames, the pictures
/// with their MIME type, type, description and bytes, the table of
/// contents — top-level, ordered, listing every chapter — and each
/// chapter with its span and its own frames. The report names what
/// FFmpeg reads otherwise — the empty text and the lists — and the
/// chapters libmpg123 reads none of. A version 2.3 tag unsynchronised whole, which
/// FFmpeg's reader does not read as the format says (law F4), is read
/// here. And the frames behind the tag are all found: the tag's size is
/// the size it states.
#[test]
fn r4_an_independent_reader_reads_back_the_tag() {
  // Bytes rich in what unsynchronisation turns on.
  let jpeg: Vec<u8> = [0xFF, 0xD8, 0xFF]
    .into_iter()
    .chain((0..5000u32).map(|index| match index % 7 {
      0 | 1 => 0xFF,
      2 => 0xE0 | (index as u8 & 0x1F),
      3 => 0x00,
      _ => (index * 31) as u8,
    }))
    .collect();
  let png = *b"\x89PNG\r\n\x1a\n\xFF\xFF\x00\xFF";
  let artists = ["Alice", "Bob ÿ"];
  let musicians = ["piano", "Alice", "drums", "Bob"];
  let made = frames(
    Version::Mpeg1,
    Layer::III,
    0,
    ChannelMode::JointStereo,
    &[9],
    40,
  );
  for version in [Id3v2Version::V3, Id3v2Version::V4] {
    // Version 2.3's UCS-2 has no character past U+FFFF.
    let strings = [
      "plain",
      "café au lait ÿ",
      "\u{FFE0}\u{E0FF}\u{FF00} — snowman ☃",
      match version {
        Id3v2Version::V3 => "the basic plane's last: \u{FFFD} \u{FFFF}",
        Id3v2Version::V4 => "past the basic plane: 𝄞 🎵",
      },
      "",
    ];
    for unsynchronisation in [false, true] {
      let year = match version {
        Id3v2Version::V3 => FrameId::TYER,
        Id3v2Version::V4 => FrameId::TDRC,
      };
      let mut text = vec![
        TextFrame::new(FrameId::TIT2, strings[0]),
        TextFrame::new(FrameId::TPE1, strings[1]),
        TextFrame::new(FrameId::TALB, strings[2]),
        TextFrame::new(FrameId::TCOM, strings[3]),
        TextFrame::new(FrameId::TPUB, strings[4]),
        TextFrame::new(year, "2026"),
        TextFrame::user("mood", strings[1]),
        TextFrame::user(strings[2], strings[3]),
        TextFrame::user("", "no description"),
      ];
      // Version 2.4's lists.
      if version == Id3v2Version::V4 {
        text.extend([
          TextFrame::list(FrameId::TPE2, &artists),
          TextFrame::list(FrameId::new(*b"TMCL"), &musicians),
          TextFrame::user_list("artists", &artists),
        ]);
      }
      let pictures = [
        Picture::new(&jpeg)
          .with_kind(PictureType::FrontCover)
          .with_description(strings[1]),
        Picture::new(&png).with_kind(PictureType::Artist),
        Picture::new(b"GIF89a").with_description("six bytes"),
      ];
      let inner = [
        [
          TextFrame::new(FrameId::TIT2, strings[0]),
          TextFrame::new(FrameId::TIT3, strings[2]),
        ],
        [
          TextFrame::new(FrameId::TIT2, strings[3]),
          TextFrame::new(FrameId::TIT3, ""),
        ],
      ];
      let chapters = [
        Chapter::new(0, 61_000, &inner[0]),
        Chapter::new(61_000, u32::MAX, &inner[1]),
        Chapter::new(u32::MAX, u32::MAX, &[]),
      ];
      let tag = Id3v2::new()
        .with_version(version)
        .with_unsynchronisation(unsynchronisation)
        .with_padding(333)
        .with_text(&text)
        .with_pictures(&pictures)
        .with_chapters(&chapters);
      let options = Options::new(Layer::III).with_id3v2(tag);
      let (stream, finished) = write(&options, made.iter().map(Vec::as_slice), |_| {});
      let what = format!("{version:?}, unsynchronised: {unsynchronisation}");
      // A version 2.3 tag the scheme changed is one FFmpeg misreads, and the
      // report names it (W8). This reader is not FFmpeg: it reads the tag
      // as it is written, which is what holds the bytes to the format.
      // FFmpeg and mutagen read the empty `TPUB` as no frame, and FFmpeg
      // a list's first value alone, and titles the last chapter, of no
      // title, `ch2`: named — but in the version 2.3 tag it misreads, whose
      // artist takes the first zero, and of whose frames from there on
      // FFmpeg hands back what the line of the tag says (I23).
      let mut expected = Vec::new();
      let misread = matches!(version, Id3v2Version::V3) && unsynchronisation;
      if misread {
        expected.push(Uncarried::Id3v2Unsynchronised);
        expected.push(Uncarried::Id3v2Skipped);
      }
      if !misread {
        expected.push(Uncarried::Id3v2EmptyText { at: Place::Text(4) });
      }
      if matches!(version, Id3v2Version::V4) {
        expected.push(Uncarried::Id3v2ValuesUnread { at: Place::Text(9) });
      }
      if !misread {
        expected.push(Uncarried::Id3v2ChapterUntitled { chapter: 2 });
        // And libmpg123, which skips the misread tag whole, reads no
        // chapter of any other.
        expected.push(Uncarried::Id3v2ChaptersUnread);
      }
      assert_eq!(beside_delay(&finished), expected, "{what}");

      let read = id3::Tag::read_from2(Cursor::new(&stream))
        .unwrap_or_else(|error| panic!("{what}: the id3 crate does not read the tag: {error}"));
      assert_eq!(
        read.version(),
        match version {
          Id3v2Version::V3 => id3::Version::Id3v23,
          Id3v2Version::V4 => id3::Version::Id3v24,
        },
        "{what}"
      );
      let all: Vec<id3::Frame> = read.frames().cloned().collect();
      // The frames, in the order they were written.
      let ids: Vec<&str> = all.iter().map(|frame| frame.id()).collect();
      let mut expected: Vec<String> = text.iter().map(|frame| name(frame.id())).collect();
      expected.extend(["CTOC", "CHAP", "CHAP", "CHAP", "APIC", "APIC", "APIC"].map(String::from));
      assert_eq!(ids, expected, "{what}");

      let expected: Vec<(String, Option<String>, String)> = text
        .iter()
        .map(|frame| {
          (
            name(frame.id()),
            frame.description().map(str::to_owned),
            values(frame),
          )
        })
        .collect();
      assert_eq!(texts(&all), expected, "{what}");

      let read_pictures: Vec<&id3::frame::Picture> = read.pictures().collect();
      assert_eq!(read_pictures.len(), pictures.len(), "{what}");
      for (theirs, ours) in read_pictures.iter().zip(&pictures) {
        assert_eq!(Some(theirs.mime_type.as_str()), ours.mime_type(), "{what}");
        assert_eq!(u8::from(theirs.picture_type), ours.kind().byte(), "{what}");
        assert_eq!(theirs.description, ours.description(), "{what}");
        assert!(
          theirs.data == ours.data(),
          "{what}: {:?}'s bytes",
          ours.mime_type()
        );
      }

      let contents: Vec<&id3::frame::TableOfContents> = read.tables_of_contents().collect();
      assert_eq!(contents.len(), 1, "{what}");
      assert_eq!(contents[0].element_id, "toc", "{what}");
      assert!(contents[0].top_level && contents[0].ordered, "{what}");
      assert_eq!(contents[0].elements, ["ch0", "ch1", "ch2"], "{what}");
      assert!(contents[0].frames.is_empty(), "{what}");

      let read_chapters: Vec<&id3::frame::Chapter> = read.chapters().collect();
      assert_eq!(read_chapters.len(), chapters.len(), "{what}");
      for (index, (theirs, ours)) in read_chapters.iter().zip(&chapters).enumerate() {
        assert_eq!(theirs.element_id, format!("ch{index}"), "{what}");
        assert_eq!(
          (theirs.start_time, theirs.end_time),
          (ours.start_ms(), ours.end_ms()),
          "{what}"
        );
        assert_eq!(
          (theirs.start_offset, theirs.end_offset),
          (u32::MAX, u32::MAX),
          "{what}"
        );
        let expected: Vec<(String, Option<String>, String)> = ours
          .text()
          .iter()
          .map(|frame| (name(frame.id()), None, values(frame)))
          .collect();
        assert_eq!(texts(&theirs.frames), expected, "{what}: chapter {index}");
      }

      // The stream behind the tag: every frame, found where the tag's
      // size says the tag ends.
      let parsed = Parsed::read(&stream);
      assert_eq!(parsed.audio().len(), made.len(), "{what}");
      let demuxed = demux(&stream);
      assert_eq!(demuxed.packets.len(), made.len(), "{what}");
      assert!(*demuxed.packets[0] == *made[0], "{what}");
    }
  }
}

/// **R5 — an independent reader reads back the ID3v1 tag, and the report
/// names what it could not hold.** The `id3` crate reads each field as
/// it was stated, ISO-8859-1's characters among them, with the track and
/// the genre; a field longer than its place is read cut where it was cut,
/// a character outside ISO-8859-1 as the `?` it was written as, and the
/// report names both by the field — and, as no ID3v2 tag gives FFmpeg
/// text, each field FFmpeg reads otherwise: one past ASCII (law F8).
#[test]
fn r5_an_independent_reader_reads_back_the_id3v1_tag() {
  let made = frames(Version::Mpeg1, Layer::III, 0, ChannelMode::Stereo, &[9], 30);
  let read = |tag: Id3v1<'_>| {
    let options = Options::new(Layer::III).with_id3v1(tag);
    let (stream, finished) = write(&options, made.iter().map(Vec::as_slice), |_| {});
    assert_eq!(&stream[stream.len() - 128..], finished.tail());
    let read = id3::v1::Tag::read_from(Cursor::new(&stream)).expect("an ID3v1 tag");
    // The tag is behind the frames, which are all there.
    assert_eq!(demux(&stream).packets.len(), made.len());
    (read, finished)
  };

  let (tag, finished) = read(
    Id3v1::new()
      .with_title("Déjà vu")
      .with_artist("Motörhead ÿ")
      .with_album("exactly thirty bytes long, yes")
      .with_year("1999")
      .with_comment("twenty-eight bytes, with a #")
      .with_track(NonZeroU8::new(7).unwrap())
      .with_genre(17),
  );
  assert_eq!(
    beside_delay(&finished),
    [
      Uncarried::Id3v1Misread {
        field: Id3v1Field::Title
      },
      Uncarried::Id3v1Misread {
        field: Id3v1Field::Artist
      },
    ]
  );
  assert_eq!(tag.title, "Déjà vu");
  assert_eq!(tag.artist, "Motörhead ÿ");
  assert_eq!(tag.album, "exactly thirty bytes long, yes");
  assert_eq!(tag.year, "1999");
  assert_eq!(tag.comment, "twenty-eight bytes, with a #");
  assert_eq!((tag.track, tag.genre_id), (Some(7), 17));

  // No track: the comment has thirty bytes, and the genre is unknown.
  let (tag, finished) = read(Id3v1::new().with_comment("thirty bytes of a comment here"));
  assert!(beside_delay(&finished).is_empty());
  assert_eq!(tag.comment, "thirty bytes of a comment here");
  assert_eq!((tag.track, tag.genre_id), (None, 0xFF));
  assert_eq!((tag.title.as_str(), tag.year.as_str()), ("", ""));

  let (tag, finished) = read(
    Id3v1::new()
      .with_title("a title of more than thirty bytes in all")
      .with_artist("Sigur Rós ☃ 𝄞")
      .with_year("20260")
      .with_comment("twenty-nine bytes, with a no.")
      .with_track(NonZeroU8::new(1).unwrap()),
  );
  assert_eq!(tag.title, "a title of more than thirty by");
  assert_eq!(tag.artist, "Sigur Rós ? ?");
  assert_eq!(tag.year, "2026");
  assert_eq!(tag.comment, "twenty-nine bytes, with a no");
  assert_eq!(
    beside_delay(&finished),
    [
      Uncarried::Id3v1Cut {
        field: Id3v1Field::Title
      },
      Uncarried::Id3v1Respelled {
        field: Id3v1Field::Artist
      },
      Uncarried::Id3v1Misread {
        field: Id3v1Field::Artist
      },
      Uncarried::Id3v1Cut {
        field: Id3v1Field::Year
      },
      Uncarried::Id3v1Cut {
        field: Id3v1Field::Comment
      },
    ]
  );
}

/// **R6 — a stream never patched decodes as the frames written, and the
/// reserved frame is a frame of silence.** A layer III stream of silent
/// frames, its Xing frame as reserved — what a stream cut short before
/// its patch holds: symphonia's demuxer takes the reserved frame, an
/// `Info` frame of no count whose header's original bit is set against
/// the first frame's, for the tag frame it is, and hands out the frames
/// written, no more and no fewer, each of
/// which its decoder decodes as silence. And the reserved frame, handed
/// to the decoder as a reader that knows no Xing frame would hand it, is
/// a frame of silence like them: its side information is of zeros.
#[test]
fn r6_a_stream_never_patched_decodes_as_the_frames_written() {
  use symphonia::core::codecs::audio::AudioDecoderOptions;

  let first = header(
    Version::Mpeg1,
    Layer::III,
    9,
    0,
    false,
    ChannelMode::JointStereo,
  );
  let made: Vec<Vec<u8>> = (0..20).map(|_| silent(first)).collect();
  let (mut writer, _) = mpegoat::Writer::open(&Options::new(Layer::III)).unwrap();
  let reserved = writer.frame(&made[0]).unwrap().reserved().to_vec();
  for frame in &made[1..] {
    writer.frame(frame).unwrap();
  }
  let finished = writer.finish();
  let patch = finished.patch().expect("a patch").bytes();
  assert_eq!(reserved.len(), 417);
  assert_eq!(reserved[..4], [0xFF, 0xFB, 0x90, 0x04]);
  assert_eq!(reserved, support::reserved(patch, &made[0]));

  // A stream of the reserved frame as it stands before the patch, and
  // the silent frames after it: what a stream cut short would hold.
  let mut stream = reserved.clone();
  stream.extend(made.iter().flatten());
  let source = MediaSourceStream::new(
    Box::new(Cursor::new(stream)),
    MediaSourceStreamOptions::default(),
  );
  let mut reader = symphonia::default::get_probe()
    .probe(
      Hint::new().with_extension("mp3"),
      source,
      FormatOptions::default(),
      MetadataOptions::default(),
    )
    .expect("a stream");
  let track = reader
    .default_track(TrackType::Audio)
    .expect("a track")
    .clone();
  let Some(CodecParameters::Audio(parameters)) = &track.codec_params else {
    panic!("no audio parameters");
  };
  let mut decoder = symphonia::default::get_codecs()
    .make_audio_decoder(parameters, &AudioDecoderOptions::default())
    .expect("a decoder");
  let mut packets = 0;
  while let Some(packet) = reader.next_packet().expect("a packet") {
    let decoded = decoder.decode(&packet).expect("the frame decodes");
    assert_eq!(decoded.frames(), 1152);
    let mut samples: Vec<f32> = Vec::new();
    decoded.copy_to_vec_interleaved(&mut samples);
    assert_eq!(samples.len(), 2 * 1152);
    assert!(
      samples.iter().all(|&sample| sample == 0.0),
      "packet {packets} is not silence"
    );
    packets += 1;
  }
  // The reserved frame is none of the packets.
  assert_eq!(packets, 20);

  let packet = symphonia::core::packet::Packet::new(
    track.id,
    symphonia::core::units::Timestamp::ZERO,
    symphonia::core::units::Duration::from(1152u32),
    reserved,
  );
  let decoded = decoder.decode(&packet).expect("the reserved frame decodes");
  assert_eq!(decoded.frames(), 1152);
  let mut samples: Vec<f32> = Vec::new();
  decoded.copy_to_vec_interleaved(&mut samples);
  assert_eq!(samples.len(), 2 * 1152);
  assert!(samples.iter().all(|&sample| sample == 0.0));
}

/// **R7 — an independent reader seeks to the frame that holds the time
/// asked for, and the table of contents names a frame near it.** A
/// variable bit rate stream of 576 frames made by hand, each told apart
/// by its bytes. symphonia's sample-accurate seek — which finds its
/// place by reading the frames' headers from the first, not by the table
/// — to the first sample of the frame at 10, 25, 50, 75 and 90% of the
/// stream states that sample, and hands out a packet that is byte for
/// byte one of the frames handed in, at most three frames before the one
/// asked for: the frames its decoder takes the bit reservoir from
/// (`main_data_begin`; symphonia 0.6.1 keeps four frames back). The
/// table's entry for the same percentage, read as FFmpeg reads it
/// (`Parsed::toc_frame`), names a frame within a 64th of the stream of
/// the one asked for, as FFmpeg's own muxer's does (F5, where FFmpeg's
/// demuxer seeks by it). And a picture of 1 MiB before the stream moves
/// every byte and no landing: the table's bytes are the same, and so is
/// where both readers land.
#[test]
fn r7_an_independent_reader_seeks_to_the_frame_asked_for() {
  let made = frames(
    Version::Mpeg1,
    Layer::III,
    0,
    ChannelMode::JointStereo,
    &[9, 1, 14, 5, 11, 3],
    576,
  );
  let mut picture = vec![0x5Au8; 1 << 20];
  picture[..3].copy_from_slice(&[0xFF, 0xD8, 0xFF]);
  let pictures = [Picture::new(&picture).with_kind(PictureType::FrontCover)];
  let mut seen = Vec::new();
  for tagged in [false, true] {
    let mut options = Options::new(Layer::III).with_bit_rate_kind(BitRateKind::Variable);
    if tagged {
      options = options.with_id3v2(Id3v2::new().with_pictures(&pictures));
    }
    let (stream, finished) = write(&options, made.iter().map(Vec::as_slice), |_| {});
    assert!(beside_delay(&finished).is_empty());
    let parsed = Parsed::read(&stream);
    let toc = parsed.xing().expect("a Xing frame").toc;
    let mut landings = Vec::new();
    for percent in [10u64, 25, 50, 75, 90] {
      let asked = percent * made.len() as u64 / 100;
      let what = format!("{percent}%, tagged: {tagged}");
      let seek = symphonia_seek(&stream, asked, 1152);
      let landed = made
        .iter()
        .position(|frame| **frame == *seek.packet)
        .unwrap_or_else(|| panic!("{what}: symphonia hands out no frame handed in"));
      assert_eq!(seek.actual - seek.start, landed as i64 * 1152, "{what}");
      assert!(
        (asked.saturating_sub(3)..=asked).contains(&(landed as u64)),
        "{what}: asked for frame {asked}, symphonia lands on {landed}"
      );
      let by_table = parsed.toc_frame(percent as usize);
      assert!(
        by_table.abs_diff(asked as usize) <= made.len() / 64,
        "{what}: the table names frame {by_table} for frame {asked}"
      );
      eprintln!(
        "{what}: frame {asked} asked, symphonia lands on {landed}, the table names {by_table}"
      );
      landings.push((landed, by_table));
    }
    seen.push((toc, landings));
  }
  assert_eq!(seen[0], seen[1], "a 1 MiB tag moves a landing");
}
