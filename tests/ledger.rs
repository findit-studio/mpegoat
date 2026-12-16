//! The ledger: every value a caller can hand this crate, what the file
//! holds of it, what FFmpeg 9.0.1's libavformat and mpg123 1.34.1's
//! libmpg123 hand an application of it, and the verdict — handed back as
//! given, refused by name, or reported by name — each by a law that runs.
//!
//! The table is [`LEDGER`]. Law L1 holds it to the crate's source: every
//! parameter of every public function that takes a value of a stream is in
//! a row, every refusal, report line and stage of a fault is some row's
//! verdict, every law a row cites is one, and the table less any one row
//! is not whole. Laws L2 to L4 hold the tags' rows to both readers, of
//! tags made at random from the strings that readers are known to take for
//! something else: what the report does not name is handed back as given,
//! and what it names is not. Laws L5 and L6 hold every identifier the
//! crate names to a table written out by hand: its bytes on disk, and the
//! key FFmpeg hands its text back under.

// The CLIs cannot be run under Miri, nor the sources read.
#![cfg(not(miri))]

mod support;

use std::{collections::BTreeSet, num::NonZeroU8};

use mpegoat::{
  ChannelMode, Chapter, FrameId, Id3v1, Id3v2, Id3v2Refusal, Id3v2Version, Layer, OpenError,
  Options, Picture, PictureType, Place, TextFrame, Uncarried, Version, Writer,
};
use support::{
  AvTags, ChapterSizes, Corpus, Mpg123Tags, OwnedFrame, OwnedTag, Parsed, header, silent, write,
};

/// A row of the ledger.
struct Row {
  /// The value, as a caller names it.
  value: &'static str,
  /// The parameters of the public functions that take it:
  /// `Type::function(parameter)`, or no parameter of a function whose call
  /// alone is the value.
  by: &'static [&'static str],
  /// What the file holds of it.
  file: &'static str,
  /// What libavformat's API hands back.
  ffmpeg: &'static str,
  /// What libmpg123's API hands back.
  mpg123: &'static str,
  /// The laws by which it is handed back as given where nothing names it.
  same: &'static [&'static str],
  /// The refusals it meets, each with its law.
  refused: &'static [(&'static str, &'static str)],
  /// The report lines and faults that name it, each with its law.
  reported: &'static [(&'static str, &'static str)],
}

/// Every value a caller can supply.
const LEDGER: [Row; 35] = [
  // The options.
  Row {
    value: "the layer",
    by: &["Options::new(layer)"],
    file: "each frame's header",
    ffmpeg: "the codec: mp1, mp2 or mp3; of layers I and II a duration \
             it estimates",
    mpg123: "the layer it decodes; of layers I and II a length it guesses \
             at open",
    same: &["F1", "F7", "F8", "S1"],
    refused: &[("FrameRefusal::Layer", "W6")],
    reported: &[("Uncarried::FrameCount", "W5")],
  },
  Row {
    value: "whether the sink seeks",
    by: &["Options::with_sink(sink)"],
    file: "a Xing frame, or none",
    ffmpeg: "the count's duration, or one by the bit rate",
    mpg123: "the count's length, or one it scans",
    same: &["A1", "F1", "B20", "S1"],
    refused: &[],
    reported: &[
      ("Uncarried::FrameCount", "W5"),
      ("Uncarried::SeekTable", "W5"),
      ("Uncarried::AudioChecksum", "W5"),
    ],
  },
  Row {
    value: "the ID3v2 tag",
    by: &["Options::with_id3v2(tag)"],
    file: "the tag, before the first frame; none in layers I and II",
    ffmpeg: "the rows below",
    mpg123: "the rows below",
    same: &["F4", "B9", "L2"],
    refused: &[("Id3v2Refusal::Empty", "I6"), ("OpenError::Id3v2", "A4")],
    reported: &[("Uncarried::Id3v2", "W5")],
  },
  Row {
    value: "the ID3v1 tag",
    by: &["Options::with_id3v1(tag)"],
    file: "128 bytes after the last frame; none in layers I and II",
    ffmpeg: "its fields, where the ID3v2 tag gave no text",
    mpg123: "its fields",
    same: &["B6", "B9", "L2"],
    refused: &[],
    reported: &[
      ("Uncarried::Id3v1", "W5"),
      ("Uncarried::Id3v1Unread", "B13"),
      ("Uncarried::FrameCountUnheeded", "W9"),
    ],
  },
  Row {
    value: "the encoder string",
    by: &[
      "Options::with_encoder(encoder)",
      "Encoder::new(name)",
      "Encoder::truncated(name)",
    ],
    file: "nine bytes of the LAME extension",
    ffmpeg: "the audio stream's `encoder`",
    mpg123: "nothing; a string before LAME 3.95 raises the gain",
    same: &["B16", "E1"],
    refused: &[
      ("LameRefusal::EncoderLen", "X4"),
      ("LameRefusal::EncoderNul", "B16"),
    ],
    reported: &[
      ("Uncarried::Encoder", "W5"),
      ("Uncarried::DecoderDelayTrimmed", "W7"),
    ],
  },
  Row {
    value: "the encoder's bit rate",
    by: &["Options::with_bit_rate(bit_rate)"],
    file: "the Xing frame's own length; beside an average kind, its byte of \
           kbit/s, at most 255",
    ffmpeg: "nothing: the file is its own muxer's of that rate",
    mpg123: "beside an average kind and an encoder string, the average the \
             encoder was set to (`abr_rate`)",
    same: &["F2", "X1", "B26", "P1", "S1"],
    refused: &[],
    reported: &[("Uncarried::AverageBitRate", "B26")],
  },
  Row {
    value: "the kind of bit rate",
    by: &["Options::with_bit_rate_kind(kind)"],
    file: "the recording method, 1 constant, 2 average, 0 unknown; and the \
           Xing frame's letters, `Info` of a constant rate that is its own",
    ffmpeg: "nothing; the bit rate of a `Xing` stream by its counts",
    mpg123: "the kind (`mpg123_info2`'s `vbr`): the method's beside an \
             encoder string, zero a variable one; by the letters beside \
             none; a constant one of no Xing frame",
    same: &["E1", "E5", "B26", "P1", "S1"],
    refused: &[],
    reported: &[("Uncarried::BitRateKind", "B26")],
  },
  // The ID3v2 tag.
  Row {
    value: "the tag's version",
    by: &["Id3v2::with_version(version)"],
    file: "its byte, and each frame's size and encoding by it",
    ffmpeg: "nothing of it: the same text of either",
    mpg123: "3 or 4 (`mpg123_id3v2`'s `version`), and the same text of either",
    same: &["I1", "L2"],
    refused: &[("Id3v2Refusal::Supplementary", "I9")],
    reported: &[],
  },
  Row {
    value: "unsynchronisation",
    by: &["Id3v2::with_unsynchronisation(on)"],
    file: "a zero after each `FF` that needs one, and its flags",
    ffmpeg: "the same text, of version 2.4",
    mpg123: "the same text, of version 2.4",
    same: &["I3", "F4", "L2"],
    refused: &[],
    reported: &[
      ("Uncarried::Id3v2Unsynchronised", "B6"),
      ("Uncarried::Id3v2Skipped", "B9"),
    ],
  },
  Row {
    value: "the padding",
    by: &["Id3v2::with_padding(padding)"],
    file: "as many zeros after the last frame",
    ffmpeg: "nothing: skipped",
    mpg123: "nothing: skipped",
    same: &["I1", "L2"],
    refused: &[("Id3v2Refusal::TooLarge", "I7")],
    reported: &[("Uncarried::LowProbeScore", "W15")],
  },
  Row {
    value: "the text frames",
    by: &["Id3v2::with_text(text)"],
    file: "each, in the order given",
    ffmpeg: "an entry of the metadata each",
    mpg123: "a text each, or an extra",
    same: &["B6", "B9", "L2"],
    refused: &[("Id3v2Refusal::Repeated", "I6")],
    reported: &[("Uncarried::Id3v2KeyShared", "B6")],
  },
  Row {
    value: "a text frame's identifier",
    by: &[
      "FrameId::new(id)",
      "TextFrame::new(id)",
      "TextFrame::list(id)",
    ],
    file: "its four bytes",
    ffmpeg: "the key: its name for that frame, or the identifier",
    mpg123: "the identifier",
    same: &["B6", "L2", "L5", "L6"],
    refused: &[
      ("Id3v2Refusal::FrameId", "I6"),
      ("Id3v2Refusal::NotText", "I6"),
    ],
    reported: &[("Uncarried::Id3v2KeyRenamed", "L4")],
  },
  Row {
    value: "a text frame's text",
    by: &["TextFrame::new(text)", "TextFrame::user(text)"],
    file: "its characters, in the version's encoding",
    ffmpeg: "the value, in UTF-8",
    mpg123: "the text, in UTF-8",
    same: &["B6", "B9", "L2"],
    refused: &[
      ("Id3v2Refusal::Nul", "I6"),
      ("Id3v2Refusal::Newline", "I9"),
      ("Id3v2Refusal::Supplementary", "I9"),
    ],
    reported: &[
      ("Uncarried::Id3v2EmptyText", "B6"),
      ("Uncarried::Id3v2GenreRenamed", "B12"),
      ("Uncarried::Id3v2ValuesUnread", "L7"),
      ("Uncarried::Id3v2ByteOrderMark", "B9"),
      ("Uncarried::Id3v2EmptyValuesDropped", "B14"),
    ],
  },
  Row {
    value: "a `TXXX`'s description",
    by: &[
      "TextFrame::user(description)",
      "TextFrame::user_list(description)",
    ],
    file: "its characters, before the text",
    ffmpeg: "the key",
    mpg123: "the extra's description",
    same: &["B6", "B9", "L4"],
    refused: &[
      ("Id3v2Refusal::Nul", "I6"),
      ("Id3v2Refusal::Newline", "I9"),
      ("Id3v2Refusal::Repeated", "I6"),
    ],
    reported: &[
      ("Uncarried::Id3v2KeyRenamed", "L4"),
      ("Uncarried::Id3v2KeyShared", "B6"),
      ("Uncarried::Id3v2ByteOrderMark", "B9"),
    ],
  },
  Row {
    value: "a list of values",
    by: &["TextFrame::list(values)", "TextFrame::user_list(values)"],
    file: "each, parted by zeros, in version 2.4",
    ffmpeg: "the first value",
    mpg123: "each, parted by zeros",
    same: &["B9", "L2"],
    refused: &[
      ("Id3v2Refusal::ValueCount", "I9"),
      ("Id3v2Refusal::EmptyValue", "I9"),
    ],
    reported: &[
      ("Uncarried::Id3v2ValuesUnread", "B6"),
      ("Uncarried::Id3v2EmptyValuesDropped", "B14"),
    ],
  },
  Row {
    value: "the pictures",
    by: &["Id3v2::with_pictures(pictures)"],
    file: "an `APIC` frame each",
    ffmpeg: "a stream each",
    mpg123: "a picture each",
    same: &["B7", "L3"],
    refused: &[
      ("Id3v2Refusal::PictureCount", "L3"),
      ("Id3v2Refusal::Repeated", "I9"),
    ],
    reported: &[],
  },
  Row {
    value: "a picture's bytes, and the MIME type by them",
    by: &["Picture::new(data)"],
    file: "the bytes, and the MIME type of their signature",
    ffmpeg: "the packet, and the codec",
    mpg123: "the data, and the MIME type",
    same: &["B11", "B7", "L2"],
    refused: &[("Id3v2Refusal::PictureFormat", "I21")],
    reported: &[],
  },
  Row {
    value: "what a picture shows",
    by: &["Picture::with_kind(kind)"],
    file: "its byte",
    ffmpeg: "the picture's `comment`: the format's name of it",
    mpg123: "its byte",
    same: &["B10", "L2"],
    refused: &[
      ("Id3v2Refusal::FileIcon", "I19"),
      ("Id3v2Refusal::Repeated", "I9"),
    ],
    reported: &[],
  },
  Row {
    value: "a picture's description",
    by: &["Picture::with_description(description)"],
    file: "its characters, in the version's encoding",
    ffmpeg: "the picture's `title`; none of an empty one",
    mpg123: "the description",
    same: &["B7", "B11", "L2"],
    refused: &[
      ("Id3v2Refusal::Nul", "I6"),
      ("Id3v2Refusal::Newline", "I9"),
      ("Id3v2Refusal::Supplementary", "I9"),
      ("Id3v2Refusal::DescriptionLen", "I9"),
      ("Id3v2Refusal::Repeated", "I9"),
    ],
    reported: &[
      ("Uncarried::Id3v2DescriptionTrimmed", "B11"),
      ("Uncarried::Id3v2ByteOrderMark", "B9"),
    ],
  },
  Row {
    value: "the chapters",
    by: &["Id3v2::with_chapters(chapters)"],
    file: "a `CHAP` frame each, and the `CTOC` that lists them",
    ffmpeg: "a chapter each",
    mpg123: "nothing",
    same: &["F4", "L2"],
    refused: &[("Id3v2Refusal::ChapterCount", "I7")],
    reported: &[("Uncarried::Id3v2ChaptersUnread", "B15")],
  },
  Row {
    value: "a chapter's times",
    by: &["Chapter::new(start_ms)", "Chapter::new(end_ms)"],
    file: "two counts of milliseconds",
    ffmpeg: "the same two, in a time base of 1/1000",
    mpg123: "nothing: the row above",
    same: &["F4", "L2"],
    refused: &[("Id3v2Refusal::ChapterSpan", "I6")],
    reported: &[],
  },
  Row {
    value: "a chapter's text frames",
    by: &["Chapter::new(text)"],
    file: "each, within the `CHAP` frame",
    ffmpeg: "an entry of the chapter's metadata each",
    mpg123: "nothing: the row above",
    same: &["B6", "L2"],
    refused: &[("Id3v2Refusal::Repeated", "I6")],
    reported: &[
      ("Uncarried::Id3v2ChapterMisread", "L7"),
      ("Uncarried::Id3v2ChapterUntitled", "B6"),
      ("Uncarried::Id3v2KeyRenamed", "L4"),
    ],
  },
  // The ID3v1 tag.
  Row {
    value: "the ID3v1 title, artist, album and comment",
    by: &[
      "Id3v1::with_title(title)",
      "Id3v1::with_artist(artist)",
      "Id3v1::with_album(album)",
      "Id3v1::with_comment(comment)",
    ],
    file: "thirty bytes of ISO-8859-1 each; the comment 28 beside a track",
    ffmpeg: "the field's bytes to its first zero",
    mpg123: "the field's bytes",
    same: &["T1", "B6", "L2"],
    refused: &[],
    reported: &[
      ("Uncarried::Id3v1Cut", "T2"),
      ("Uncarried::Id3v1Respelled", "T2"),
      ("Uncarried::Id3v1Misread", "B6"),
    ],
  },
  Row {
    value: "the ID3v1 year",
    by: &["Id3v1::with_year(year)"],
    file: "four bytes of ISO-8859-1",
    ffmpeg: "`date`",
    mpg123: "the field's bytes",
    same: &["T1", "B6", "L2"],
    refused: &[],
    reported: &[
      ("Uncarried::Id3v1Cut", "T2"),
      ("Uncarried::Id3v1Respelled", "T2"),
      ("Uncarried::Id3v1Misread", "B6"),
    ],
  },
  Row {
    value: "the ID3v1 track and genre",
    by: &["Id3v1::with_track(track)", "Id3v1::with_genre(genre)"],
    file: "a byte each",
    ffmpeg: "`track`, the number; `genre`, the list's name",
    mpg123: "the comment's last byte; the genre's byte",
    same: &["T1", "B9", "L2"],
    refused: &[],
    reported: &[("Uncarried::Id3v1Misread", "B6")],
  },
  // The Xing frame's statements.
  Row {
    value: "the encoder's delay and padding",
    by: &[
      "Gapless::new(delay)",
      "Gapless::new(padding)",
      "Gapless::from_skip_samples(skip)",
      "Gapless::from_skip_samples(discard)",
      "Writer::set_gapless(gapless)",
      "SinkWriter::set_gapless(gapless)",
    ],
    file: "twelve bits each",
    ffmpeg: "the samples it skips and discards",
    mpg123: "the samples it leaves out",
    same: &["B2", "B3", "F9", "B25", "S1"],
    refused: &[
      ("LameRefusal::Delay", "X4"),
      ("LameRefusal::Padding", "X4"),
      ("LameRefusal::Skip", "X4"),
    ],
    reported: &[
      ("Uncarried::Gapless", "W5"),
      ("Uncarried::GaplessUnheeded", "F9"),
      ("Uncarried::GaplessPastStream", "B2"),
      ("Uncarried::PaddingBelowDecoderDelay", "B2"),
      ("Uncarried::DecoderDelayTrimmed", "B25"),
    ],
  },
  Row {
    value: "a cut or a join",
    by: &[
      "Seam::new(padding)",
      "Seam::new(delay)",
      "Writer::splice(seam)",
      "SinkWriter::splice(seam)",
    ],
    file: "nothing: the frames as given, and no field of where a piece \
           begins",
    ffmpeg: "the samples, as of frames of one recording: the padding and \
             delay at a join among them",
    mpg123: "the samples, as of frames of one recording: the padding and \
             delay at a join among them",
    same: &["W18", "A10", "S1", "S2"],
    refused: &[],
    reported: &[
      ("Uncarried::CutHistory", "S2"),
      ("Uncarried::JoinTrim", "S1"),
      ("Uncarried::JoinHistory", "S1"),
    ],
  },
  Row {
    value: "the track's and the album's gain",
    by: &[
      "Gain::from_tenths(tenths)",
      "Gain::from_microbels(microbels)",
      "ReplayGain::with_track(gain)",
      "ReplayGain::with_album(gain)",
      "Writer::set_replay_gain(replay_gain)",
      "SinkWriter::set_replay_gain(replay_gain)",
    ],
    file: "tenths of a decibel, nine bits and a sign",
    ffmpeg: "`AVReplayGain`'s gains",
    mpg123: "the volume it applies",
    same: &["B4", "B16"],
    refused: &[
      ("LameRefusal::Gain", "X4"),
      ("LameRefusal::GainMicrobels", "B16"),
    ],
    reported: &[
      ("Uncarried::ReplayGain", "W5"),
      ("Uncarried::ReplayGainUnheeded", "B4"),
      ("Uncarried::ReplayGainOverridden", "B4"),
      ("Uncarried::ReplayGainCut", "B16"),
    ],
  },
  Row {
    value: "who set a gain",
    by: &["Gain::with_originator(originator)"],
    file: "three bits",
    ffmpeg: "nothing",
    mpg123: "nothing; whether it applies the gain, and by how much",
    same: &["X5", "B4"],
    refused: &[],
    reported: &[
      ("Uncarried::ReplayGainUnheeded", "B4"),
      ("Uncarried::ReplayGainRaised", "B4"),
    ],
  },
  Row {
    value: "the peak",
    by: &["ReplayGain::with_peak(peak)"],
    file: "32 bits, in 2⁻²³ of full scale",
    ffmpeg: "`AVReplayGain`'s peaks, in its 10⁻⁵ of full scale",
    mpg123: "nothing",
    same: &["B16"],
    refused: &[],
    reported: &[("Uncarried::ReplayGainPeakUnread", "B16")],
  },
  // The frames.
  Row {
    value: "a frame's header",
    by: &["Writer::frame(frame)", "SinkWriter::write_frame(frame)"],
    file: "as given",
    ffmpeg: "the packet's first bytes",
    mpg123: "the frame it decodes",
    same: &["F1", "R1", "H4"],
    refused: &[
      ("HeaderRefusal::Sync", "H2"),
      ("HeaderRefusal::Version", "H2"),
      ("HeaderRefusal::Layer", "H2"),
      ("HeaderRefusal::BitRate", "H2"),
      ("HeaderRefusal::SampleRate", "H2"),
      ("FrameRefusal::Header", "W6"),
      ("FrameRefusal::Mode", "B1"),
      ("FrameRefusal::Stream", "W6"),
      ("FrameRefusal::FreeFormat", "W12"),
    ],
    reported: &[
      ("Uncarried::FreeFormat", "W12"),
      ("Uncarried::FramesSkipped", "B5"),
    ],
  },
  Row {
    value: "a frame's bytes",
    by: &["Writer::frame(frame)", "SinkWriter::write_frame(frame)"],
    file: "as given",
    ffmpeg: "the packet",
    mpg123: "the samples it decodes",
    same: &["F1", "R1", "W2", "S1", "S2"],
    refused: &[
      ("FrameRefusal::Truncated", "W6"),
      ("FrameRefusal::Length", "W12"),
      ("FrameRefusal::Slots", "W12"),
      ("FrameRefusal::XingFrame", "W13"),
    ],
    reported: &[
      ("Uncarried::Unsynced", "E6"),
      ("Uncarried::LowProbeScore", "B22"),
      ("Uncarried::AudioReadAsId3v1", "B23"),
      ("Uncarried::ReservoirCut", "W17"),
    ],
  },
  Row {
    value: "how many frames",
    by: &["Writer::frame(frame)", "SinkWriter::write_frame(frame)"],
    file: "the Xing frame's count of frames and of bytes",
    ffmpeg: "the packets, and the duration",
    mpg123: "the samples, and the length",
    same: &["F1", "W3", "B20"],
    refused: &[("FrameRefusal::StreamTooLong", "V1")],
    reported: &[
      ("Uncarried::DecoderDelayTrimmed", "B25"),
      ("Uncarried::ShortStream", "B5"),
      ("Uncarried::LowProbeScore", "B22"),
      ("Uncarried::Unsynced", "E6"),
    ],
  },
  // The end.
  Row {
    value: "the stream's end",
    by: &["Writer::finish()", "SinkWriter::finish()"],
    file: "the ID3v1 tag, and the Xing frame filled in",
    ffmpeg: "the duration, the table's seeks and the trim",
    mpg123: "the length, the seeks and the trim",
    same: &["F5", "R2", "B21"],
    refused: &[],
    reported: &[
      ("Uncarried::FrameCountUnheeded", "F10"),
      ("Stage::BeforePatch", "A3"),
      ("Stage::Patch", "A3"),
      ("Stage::AfterPatch", "A3"),
      ("Stage::Tail", "A3"),
      ("Stage::Flush", "A3"),
    ],
  },
  Row {
    value: "the sink",
    by: &[
      "SinkWriter::open(sink)",
      "SinkWriter::open_unseekable(sink)",
    ],
    file: "the stream, from where the sink stands; past its end, what a \
           longer sink held",
    ffmpeg: "the stream, where the sink keeps the contract of `open` and \
             the caller cuts a longer one at the stream's end",
    mpg123: "the stream, where the sink keeps the contract of `open` and \
             the caller cuts a longer one at the stream's end",
    same: &["A1", "A2", "A7", "A8", "B24"],
    refused: &[
      ("SinkOpenError::Refused", "A4"),
      ("WriteError::Refused", "A4"),
    ],
    reported: &[
      ("SinkOpenError::Fault", "A3"),
      ("WriteError::Fault", "A3"),
      ("Stage::Open", "A3"),
      ("Stage::Head", "A3"),
      ("Stage::Frame", "A3"),
    ],
  },
];

/// The parameters of the public functions that take no value of a stream,
/// and why.
const ASIDE: [(&str, &str); 11] = [
  ("crc16(crc)", "a checksum, of bytes a caller has"),
  ("crc16(bytes)", "a checksum, of bytes a caller has"),
  ("bytewise(crc)", "the benchmark's baseline of it"),
  ("bytewise(bytes)", "the benchmark's baseline of it"),
  (
    "FrameHeader::parse(bytes)",
    "reads a header; the frame is the value",
  ),
  (
    "FrameHeader::from_bits(bits)",
    "reads a header; the frame is the value",
  ),
  (
    "PictureType::from_byte(byte)",
    "reads a kind; `Picture::with_kind` takes it",
  ),
  ("Writer::open(options)", "takes the options, each a row"),
  ("SinkWriter::open(options)", "takes the options, each a row"),
  (
    "SinkWriter::open_unseekable(options)",
    "takes the options, each a row",
  ),
  (
    "Report::most_added(step)",
    "the most lines a step adds; of no stream",
  ),
];

/// The crate's modules that hold its public functions and names.
const SOURCES: [&str; 9] = [
  include_str!("../src/crc.rs"),
  include_str!("../src/header.rs"),
  include_str!("../src/id3v1.rs"),
  include_str!("../src/id3v2.rs"),
  include_str!("../src/io.rs"),
  include_str!("../src/report.rs"),
  include_str!("../src/seam.rs"),
  include_str!("../src/writer.rs"),
  include_str!("../src/xing.rs"),
];

/// Where its laws are.
const LAWS: [&str; 10] = [
  include_str!("alloc.rs"),
  include_str!("ffmpeg.rs"),
  include_str!("io.rs"),
  include_str!("lame.rs"),
  include_str!("ledger.rs"),
  include_str!("pairs.rs"),
  include_str!("readback.rs"),
  include_str!("readers.rs"),
  include_str!("truth.rs"),
  include_str!("writer.rs"),
];

/// The parameters of the public functions of `source`, outside its tests,
/// that take a value: every argument besides `self`, by its name behind the
/// function's; and the function alone, of none, where its call is the value
/// — a builder's of `self` by value, answering `Self`, and `finish`. Each
/// behind its type's name where it is a method.
fn takers(source: &str) -> Vec<String> {
  let source = source
    .split_once("\nmod tests {")
    .map_or(source, |(code, _)| code);
  let mut of = String::new();
  let mut found = Vec::new();
  for (index, _) in source.match_indices('\n') {
    let line = &source[index + 1..];
    if let Some(rest) = line.strip_prefix("impl") {
      let head = rest.split('{').next().expect("a head");
      // The type: after `for`, or after the parameters.
      let name = head.rsplit(" for ").next().expect("a type");
      let name = match name.strip_prefix('<') {
        Some(generic) => generic.split_once("> ").map_or(generic, |(_, name)| name),
        None => name,
      };
      of = name.trim().split('<').next().expect("a name").to_owned();
      continue;
    }
    let method = line.starts_with("  pub ");
    let Some(rest) = line
      .trim_start_matches("  ")
      .strip_prefix("pub const fn ")
      .or_else(|| line.trim_start_matches("  ").strip_prefix("pub fn "))
    else {
      continue;
    };
    let name: String = rest
      .chars()
      .take_while(|char| char.is_alphanumeric() || *char == '_')
      .collect();
    let (_, after) = rest.split_once('(').expect("arguments");
    let (arguments, after) = after.split_once(')').expect("their end");
    let arguments: Vec<&str> = arguments
      .split(',')
      .map(str::trim)
      .filter(|argument| !argument.is_empty())
      .collect();
    let function = match method {
      true => format!("{of}::{name}"),
      false => name.clone(),
    };
    let builds =
      matches!(arguments[..], ["self" | "mut self"]) && after.trim_start().starts_with("-> Self");
    if builds || name == "finish" {
      found.push(format!("{function}()"));
    }
    for argument in arguments {
      if argument.ends_with("self") {
        continue;
      }
      // Its name, before its type. A type's own comma would part it.
      let (parameter, _) = argument
        .split_once(':')
        .unwrap_or_else(|| panic!("{function}: no parameter in {argument:?}"));
      let parameter = parameter.trim().trim_start_matches("mut ");
      found.push(format!("{function}({parameter})"));
    }
  }
  found
}

/// The variants of the public enum `name` of `sources`.
fn variants(sources: &[&str], name: &str) -> Vec<String> {
  let opening = format!("\npub enum {name} {{\n");
  let body = sources
    .iter()
    .find_map(|source| source.split_once(&opening))
    .unwrap_or_else(|| panic!("no enum {name}"))
    .1
    .split("\n}\n")
    .next()
    .expect("a body");
  body
    .lines()
    .filter_map(|line| line.strip_prefix("  "))
    .filter(|line| line.starts_with(|char: char| char.is_ascii_uppercase()))
    .map(|line| {
      let variant: String = line
        .chars()
        .take_while(|char| char.is_alphanumeric())
        .collect();
      format!("{name}::{variant}")
    })
    .collect()
}

/// The text of the law `law` of `sources`: from its statement, or its
/// attributes, to the end of its function.
fn text_of<'s>(sources: &[&'s str], law: &str) -> &'s str {
  let opening = format!("fn {}_", law.to_lowercase());
  let mut found = sources.iter().flat_map(|source| {
    let opening = &opening;
    source
      .match_indices(opening.as_str())
      .filter_map(move |(at, _)| {
        let start = source[..at].rfind('\n').map_or(0, |line| line + 1);
        let indent = &source[start..at];
        if !indent.trim().is_empty() {
          return None;
        }
        // The statement's first line: the doc comment before the function
        // and the attributes between them.
        let from = source[..start]
          .rfind("\n\n")
          .map_or(0, |paragraph| paragraph + 2);
        let end = source[at..].find(&format!("\n{indent}}}\n"))?;
        Some(&source[from..at + end])
      })
  });
  let text = found.next().unwrap_or_else(|| panic!("no law {law}"));
  assert!(found.next().is_none(), "two laws {law}");
  text
}

/// What `rows` leave out of the crate's `takers` and `names`, or hold that
/// is neither: the parameters no row takes, the refusals, lines and stages
/// no row answers, and those gone from the source.
fn holes(rows: &[&Row], takers: &BTreeSet<String>, names: &BTreeSet<String>) -> Vec<String> {
  let listed: BTreeSet<String> = rows
    .iter()
    .flat_map(|row| row.by)
    .chain(ASIDE.iter().map(|(name, _)| name))
    .map(|name| name.to_string())
    .collect();
  let verdicts: BTreeSet<String> = rows
    .iter()
    .flat_map(|row| row.refused.iter().chain(row.reported))
    .map(|(name, _)| name.to_string())
    .collect();
  let mut holes = Vec::new();
  for (what, name) in [
    ("no row takes", takers.difference(&listed)),
    ("no such parameter:", listed.difference(takers)),
    ("no row's verdict:", names.difference(&verdicts)),
    ("no such name:", verdicts.difference(names)),
  ]
  .into_iter()
  .flat_map(|(what, names)| names.map(move |name| (what, name)))
  {
    holes.push(format!("{what} {name}"));
  }
  holes
}

/// **L1 — the ledger is whole: every parameter of every public function
/// that takes a value of a stream is in a row, every refusal, report line,
/// and stage of a fault is some row's verdict, and every law cited is one
/// that runs, and holds the name it is cited for; and no row can be left
/// out.** Read from the crate's source, so a value, a refusal or a line
/// added without its row fails here, as does a row whose law is gone, or no
/// longer speaks of what it is cited for. A value is a parameter, not a
/// function: `TextFrame::user` takes two, a description and a text, and a
/// row each. The table less any one of its rows has a hole, which is said
/// of every row. Every row cites a law for what is handed back, and for
/// each name one of its own.
#[test]
fn l1_the_ledger_is_whole() {
  // A checkout may end its lines with a carriage return, as Windows' do.
  let plain = |file: &str| file.replace("\r\n", "\n");
  let (code, laws) = (SOURCES.map(plain), LAWS.map(plain));
  let (code, laws) = (
    code.each_ref().map(String::as_str),
    laws.each_ref().map(String::as_str),
  );
  let laws = [&code[..], &laws].concat();

  let takers: BTreeSet<String> = code.iter().flat_map(|source| takers(source)).collect();
  let names: BTreeSet<String> = [
    "HeaderRefusal",
    "FrameRefusal",
    "Id3v2Refusal",
    "LameRefusal",
    "OpenError",
    "SinkOpenError",
    "WriteError",
    "Stage",
    "Uncarried",
  ]
  .iter()
  .flat_map(|name| variants(&code, name))
  .collect();
  let rows: Vec<&Row> = LEDGER.iter().collect();
  let found = holes(&rows, &takers, &names);
  assert!(found.is_empty(), "{found:#?}");
  // No row is there for nothing: without it, the table has a hole.
  for left_out in &rows {
    let others: Vec<&Row> = rows
      .iter()
      .copied()
      .filter(|row| row.value != left_out.value)
      .collect();
    assert_eq!(others.len() + 1, rows.len(), "two rows: {}", left_out.value);
    assert!(
      !holes(&others, &takers, &names).is_empty(),
      "left out, and not missed: {}",
      left_out.value
    );
  }

  let mut unnamed = Vec::new();
  for row in &LEDGER {
    assert!(!row.same.is_empty(), "{}: no law", row.value);
    for law in row.same {
      text_of(&laws, law);
    }
    for (name, law) in row.refused.iter().chain(row.reported) {
      let (_, variant) = name.split_once("::").expect("a variant");
      if !text_of(&laws, law).contains(&format!("::{variant}")) {
        unnamed.push(format!("{}: {law} names no {name}", row.value));
      }
    }
  }
  assert!(unnamed.is_empty(), "{unnamed:#?}");

  // The table, for a reader (`--nocapture`).
  println!("| value | by | the file holds | libavformat | libmpg123 | same | refused | reported |");
  println!("|---|---|---|---|---|---|---|---|");
  for row in &LEDGER {
    let names = |names: &[(&str, &str)]| {
      let names: Vec<String> = names
        .iter()
        .map(|(name, law)| format!("`{name}` ({law})"))
        .collect();
      names.join(", ")
    };
    println!(
      "| {} | `{}` | {} | {} | {} | {} | {} | {} |",
      row.value,
      row.by.join("`, `"),
      row.file,
      row.ffmpeg,
      row.mpg123,
      row.same.join(", "),
      names(row.refused),
      names(row.reported)
    );
  }
}

/// A dictionary: keys and values, in UTF-8.
type Entries = Vec<(Vec<u8>, Vec<u8>)>;

/// The key FFmpeg gives the frame `id`, its name in FFmpeg's documentation
/// of the format; any other frame's is its identifier.
fn ffmpeg_key(id: &str) -> &str {
  match id {
    "TIT2" => "title",
    "TPE1" => "artist",
    "TALB" => "album",
    "TCON" => "genre",
    "TDRC" => "date",
    "TCMP" => "compilation",
    "TSSE" => "encoder",
    "TLAN" => "language",
    other => other,
  }
}

/// Four digits, a date's part.
fn four(value: Option<&str>) -> Option<&str> {
  value.filter(|value| value.len() == 4 && value.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The metadata an application is to find of the text frames `frames`,
/// were every one handed over as given: each value under its frame's name
/// — a list's as one, parted by zeros — and in the tag (`tag`) version
/// 2.3's year, day and time, which are one date in three frames (ID3v2.3
/// §4.2.1), as the date they make.
fn entries(frames: &[TextFrame<'_>], tag: bool) -> Entries {
  let value = |id: &[u8; 4]| {
    frames
      .iter()
      .find(|frame| frame.id() == FrameId::new(*id))
      .and_then(|frame| match frame.values() {
        [value] => Some(*value),
        _ => None,
      })
  };
  let (mut date, mut merged) = (None, Vec::new());
  if let Some(year) = four(value(b"TYER")).filter(|_| tag) {
    let mut text = year.to_owned();
    merged.push(FrameId::TYER);
    if let Some(day) = four(value(b"TDAT")) {
      text.push_str(&format!("-{}-{}", &day[2..], &day[..2]));
      merged.push(FrameId::TDAT);
      if let Some(time) = four(value(b"TIME")) {
        text.push_str(&format!(" {}:{}", &time[..2], &time[2..]));
        merged.push(FrameId::new(*b"TIME"));
      }
    }
    date = Some((b"date".to_vec(), text.into_bytes()));
  }
  let id = |frame: &TextFrame<'_>| String::from_utf8(frame.id().as_bytes().to_vec()).unwrap();
  frames
    .iter()
    .filter(|frame| !merged.contains(&frame.id()))
    .map(|frame| {
      let key = match frame.description() {
        Some(description) => description.to_owned(),
        None => ffmpeg_key(&id(frame)).to_owned(),
      };
      (key.into_bytes(), frame.values().join("\0").into_bytes())
    })
    .chain(date)
    .collect()
}

/// Whether the dictionary `held` is the entries `given`, in whatever
/// order, and each found by its key: no two of one key, case aside, as
/// `av_dict_get` looks one up.
fn found(held: &Entries, given: &Entries) -> bool {
  let sorted = |entries: &Entries| {
    let mut entries = entries.clone();
    entries.sort();
    entries
  };
  let keys: BTreeSet<Vec<u8>> = given
    .iter()
    .map(|(key, _)| key.to_ascii_lowercase())
    .collect();
  keys.len() == given.len() && sorted(held) == sorted(given)
}

/// The fields of an ID3v1 tag, as the laws make them.
#[derive(Debug, Clone, Copy)]
struct V1<'a> {
  text: [&'a str; 5],
  track: u8,
  genre: (u8, Option<&'a str>),
}

impl V1<'_> {
  fn tag(&self) -> Id3v1<'_> {
    let [title, artist, album, year, comment] = self.text;
    let tag = Id3v1::new()
      .with_title(title)
      .with_artist(artist)
      .with_album(album)
      .with_year(year)
      .with_comment(comment)
      .with_genre(self.genre.0);
    match NonZeroU8::new(self.track) {
      Some(track) => tag.with_track(track),
      None => tag,
    }
  }

  /// What FFmpeg is to hand over: the fields that hold anything.
  fn entries(&self) -> Entries {
    let names = ["title", "artist", "album", "date", "comment"];
    let mut entries: Entries = names
      .iter()
      .zip(self.text)
      .filter(|(_, text)| !text.is_empty())
      .map(|(name, text)| (name.as_bytes().to_vec(), text.as_bytes().to_vec()))
      .collect();
    if self.track != 0 {
      entries.push((b"track".to_vec(), self.track.to_string().into_bytes()));
    }
    if let (_, Some(name)) = self.genre {
      entries.push((b"genre".to_vec(), name.as_bytes().to_vec()));
    }
    entries
  }

  /// What libmpg123 is to hand over: each field's bytes, zeros after the
  /// text, the track the comment's last — `None` of a text ISO-8859-1 or
  /// the field does not hold.
  fn fields(&self) -> Option<[Vec<u8>; 5]> {
    let mut fields = [(); 5].map(|()| Vec::new());
    for (index, (field, text)) in fields.iter_mut().zip(self.text).enumerate() {
      let len = if index == 3 { 4 } else { 30 };
      for char in text.chars() {
        field.push(u8::try_from(u32::from(char)).ok()?);
      }
      let room = if index == 4 && self.track != 0 {
        28
      } else {
        len
      };
      if field.len() > room {
        return None;
      }
      field.resize(len, 0);
    }
    if self.track != 0 {
      fields[4][29] = self.track;
    }
    Some(fields)
  }
}

/// A file's tags as both readers hand them over.
#[derive(Debug)]
struct Read {
  ffmpeg: AvTags,
  mpg123: Mpg123Tags,
}

/// Seven frames of silence, and one: enough for FFmpeg's probe.
fn frames() -> Vec<Vec<u8>> {
  let header = header(Version::Mpeg1, Layer::III, 9, 0, false, ChannelMode::Stereo);
  vec![silent(header); 8]
}

/// Whether both readers hand over the tags of `options` as given, FFmpeg
/// and libmpg123 each: every text frame, chapter and picture, and every
/// field of the ID3v1 tag `v1`; and to libmpg123 the version of `tag`,
/// where the file has the tag: 0 where it has none.
fn as_given(tag: &Id3v2<'_>, v1: Option<V1<'_>>, read: &Read) -> (bool, bool) {
  let given = tag.text();
  let both: Entries = entries(given, true)
    .into_iter()
    .chain(v1.iter().flat_map(V1::entries))
    .collect();
  let text = found(&read.ffmpeg.metadata, &both);
  let chapters = read.ffmpeg.chapters.len() == tag.chapters().len()
    && read
      .ffmpeg
      .chapters
      .iter()
      .zip(tag.chapters())
      .all(|(held, given)| {
        held.time_base == (1, 1000)
          && (held.start, held.end) == (given.start_ms().into(), given.end_ms().into())
          && found(&held.metadata, &entries(given.text(), false))
      });
  let pictures: Vec<_> = read
    .ffmpeg
    .pictures()
    .map(|held| (held.get("title").unwrap_or(b""), &held.picture[..]))
    .collect();
  let given_pictures: Vec<_> = tag
    .pictures()
    .iter()
    .map(|given| (given.description().as_bytes(), given.data()))
    .collect();
  let ffmpeg = text && chapters && pictures == given_pictures;

  let c_string = |bytes: &[u8]| bytes.split(|&byte| byte == 0).next().unwrap().to_vec();
  let joined = |frame: &TextFrame<'_>| frame.values().join("\0").into_bytes();
  let (mut texts, mut extras, mut pictures) = (Vec::new(), Vec::new(), Vec::new());
  if let Some(v2) = &read.mpg123.v2 {
    texts = v2.text.clone();
    extras = v2
      .extra
      .iter()
      .map(|(description, text)| (c_string(description), text.clone()))
      .collect();
    pictures = v2
      .pictures
      .iter()
      .map(|held| {
        (
          held.kind,
          c_string(&held.mime_type),
          c_string(&held.description),
          held.data.clone(),
        )
      })
      .collect();
  }
  let given_version = match tag.version() {
    _ if given.is_empty() && tag.chapters().is_empty() && tag.pictures().is_empty() => 0,
    Id3v2Version::V3 => 3,
    Id3v2Version::V4 => 4,
  };
  let version = read.mpg123.v2.as_ref().map_or(0, |v2| v2.version);
  let given_texts: Vec<([u8; 4], Vec<u8>)> = given
    .iter()
    .filter(|frame| frame.description().is_none())
    .map(|frame| (*frame.id().as_bytes(), joined(frame)))
    .collect();
  let given_extras: Vec<(Vec<u8>, Vec<u8>)> = given
    .iter()
    .filter_map(|frame| Some((frame.description()?.as_bytes().to_vec(), joined(frame))))
    .collect();
  let given_pictures: Vec<_> = tag
    .pictures()
    .iter()
    .map(|given| {
      (
        given.kind().byte(),
        given.mime_type().expect("a format").as_bytes().to_vec(),
        given.description().as_bytes().to_vec(),
        given.data().to_vec(),
      )
    })
    .collect();
  let held_v1 = read
    .mpg123
    .v1
    .as_ref()
    .map(|v1| (Some(v1.fields.clone()), v1.genre));
  let given_v1 = v1.map(|v1| (v1.fields(), v1.genre.0));
  let mpg123 = version == given_version
    && texts == given_texts
    && extras == given_extras
    && pictures == given_pictures
    && tag.chapters().is_empty()
    && held_v1 == given_v1;
  (ffmpeg, mpg123)
}

/// Whether `line` names a value of a tag FFmpeg hands over otherwise, and
/// libmpg123; of the audio, neither.
fn named(line: &Uncarried) -> (bool, bool) {
  match line {
    Uncarried::Id3v2Unsynchronised
    | Uncarried::Id3v2EmptyText { .. }
    | Uncarried::Id3v2ValuesUnread { .. }
    | Uncarried::Id3v2GenreRenamed { .. }
    | Uncarried::Id3v2KeyShared { .. }
    | Uncarried::Id3v2KeyRenamed { .. }
    | Uncarried::Id3v2ChapterMisread { .. }
    | Uncarried::Id3v2ChapterUntitled { .. }
    | Uncarried::Id3v2DescriptionTrimmed { .. }
    | Uncarried::Id3v1Misread { .. }
    | Uncarried::Id3v1Unread => (true, false),
    Uncarried::Id3v2Skipped
    | Uncarried::Id3v2ByteOrderMark { .. }
    | Uncarried::Id3v2EmptyValuesDropped { .. }
    | Uncarried::Id3v2ChaptersUnread => (false, true),
    Uncarried::Id3v1Cut { .. } | Uncarried::Id3v1Respelled { .. } => (true, true),
    Uncarried::DecoderDelayTrimmed { .. } => (false, false),
    other => panic!("a line of no tag: {other:?}"),
  }
}

/// The lines that name a frame, a chapter or a picture FFmpeg hands back
/// changed, one of a kind at most: an empty text, a list, a genre, a key, a
/// title, a description.
type Placed = [Option<Uncarried>; 6];

/// Those of `report`.
fn placed(report: &[Uncarried]) -> Placed {
  let kind = |line: &Uncarried| match line {
    Uncarried::Id3v2EmptyText { .. } => Some(0),
    Uncarried::Id3v2ValuesUnread { .. } => Some(1),
    Uncarried::Id3v2GenreRenamed { .. } => Some(2),
    Uncarried::Id3v2KeyRenamed { .. } => Some(3),
    Uncarried::Id3v2ChapterUntitled { .. } => Some(4),
    Uncarried::Id3v2DescriptionTrimmed { .. } => Some(5),
    _ => None,
  };
  let mut placed = [None; 6];
  for line in report {
    if let Some(kind) = kind(line) {
      assert!(placed[kind].replace(*line).is_none(), "{report:?}");
    }
  }
  placed
}

/// The lines `read` calls for, of what libavformat handed back of `tag` and
/// nothing the writer says: each kind at the first place FFmpeg handed
/// something back of, changed. What it handed nothing back of is no place:
/// a chapter it dropped, or a frame it dropped for one before it of its
/// key; nor is a chapter it misread, of a version 2.4 text frame of 128
/// bytes or more, or of a list before another frame. Every other chapter it
/// must have handed back, and none of those as it was given.
///
/// A chapter is the one of its place: the one FFmpeg hands back after the
/// chapters before it, whatever its times, which are compared as the rest
/// of it is. A chapter it misreads it may drop, which of two is no
/// guess: `alone` asks it of the chapter in a tag of its own, as FFmpeg
/// reads nothing past a chapter's own frame.
fn changed(tag: &Id3v2<'_>, read: &AvTags, alone: impl Fn(&Chapter<'_>) -> bool) -> Placed {
  let name = |frame: &TextFrame<'_>| match frame.description() {
    Some(description) => description.to_owned(),
    None => String::from_utf8(frame.id().as_bytes().to_vec()).unwrap(),
  };
  let gives = |frame: &TextFrame<'_>| {
    frame.description().is_some() || frame.values() != [""] && !frame.values()[0].is_empty()
  };
  let is_astray = |chapter: &Chapter<'_>| {
    let frames = chapter.text();
    tag.version() == Id3v2Version::V4
      && frames.iter().enumerate().any(|(index, frame)| {
        let description = frame.description().map_or(0, |text| text.len() + 1);
        let len = 1 + description + frame.values().join("\0").len();
        len >= 128 || (frame.values().len() > 1 && index + 1 < frames.len())
      })
  };
  let mut lists = vec![(None, tag.text(), &read.metadata)];
  let mut handed = read.chapters.iter();
  let mut untitled = None;
  for (index, chapter) in tag.chapters().iter().enumerate() {
    if is_astray(chapter) && !alone(chapter) {
      continue;
    }
    let held = handed
      .next()
      .unwrap_or_else(|| panic!("chapter {index} is not handed back: {tag:?}\n{read:?}"));
    assert_eq!(
      (held.start, held.end),
      (chapter.start_ms().into(), chapter.end_ms().into()),
      "chapter {index}: {tag:?}\n{read:?}"
    );
    if is_astray(chapter) {
      let whole = found(&held.metadata, &entries(chapter.text(), false));
      assert!(!whole, "chapter {index} is read right: {tag:?}\n{read:?}");
      continue;
    }
    if held.get("title") == Some(format!("ch{index}").as_bytes()) {
      untitled = untitled.or(Some(Uncarried::Id3v2ChapterUntitled { chapter: index }));
    }
    lists.push((Some(index), chapter.text(), &held.metadata));
  }
  assert!(handed.next().is_none(), "a chapter of no one's: {read:?}");

  let mut lines = [None; 6];
  for (chapter, frames, held) in lists {
    for (index, frame) in frames.iter().enumerate() {
      let at = match chapter {
        None => Place::Text(index),
        Some(chapter) => Place::ChapterText {
          chapter,
          frame: index,
        },
      };
      let own = name(frame);
      let dropped = frames[..index]
        .iter()
        .any(|other| gives(other) && name(other).eq_ignore_ascii_case(&own));
      let key = match frame.description() {
        Some(_) => &own,
        None => ffmpeg_key(&own),
      };
      let values = frame.values();
      let holds =
        |value: &str| held.contains(&(key.as_bytes().to_vec(), value.as_bytes().to_vec()));
      let mut line = |kind: usize, line: Uncarried| lines[kind] = lines[kind].or(Some(line));
      if !gives(frame) {
        line(0, Uncarried::Id3v2EmptyText { at });
      }
      if dropped {
        continue;
      }
      if values.len() > 1 {
        assert!(!holds(&values.join("\0")), "a list handed over: {read:?}");
        line(1, Uncarried::Id3v2ValuesUnread { at });
      }
      if !gives(frame) {
        continue;
      }
      if frame.id() == FrameId::TCON && !holds(values[0]) {
        line(2, Uncarried::Id3v2GenreRenamed { at });
      }
      let is_named = frame.description().is_some() || own == "TDRL";
      if is_named && !held.iter().any(|(held, _)| held == own.as_bytes()) {
        line(3, Uncarried::Id3v2KeyRenamed { at });
      }
    }
  }
  lines[4] = untitled;
  lines[5] = read
    .pictures()
    .zip(tag.pictures())
    .position(|(held, given)| held.get("title").unwrap_or(b"") != given.description().as_bytes())
    .map(|picture| Uncarried::Id3v2DescriptionTrimmed { picture });
  lines
}

/// Holds the chapters of `stream`'s tag, as its bytes hold them, to
/// `tag`'s: at each place the one given there, its times and its text,
/// under the element identifier of that place. Of a tag the parser takes:
/// of no unsynchronisation and no list.
fn holds_each_chapter(tag: &Id3v2<'_>, stream: &[u8]) {
  let chapters = tag.chapters();
  let mut texts = chapters.iter().flat_map(Chapter::text).chain(tag.text());
  if tag.unsynchronisation() || texts.any(|frame| frame.values().len() > 1) {
    return;
  }
  let written = OwnedTag::read(Parsed::read(stream).id3v2, ChapterSizes::Synchsafe);
  let held: Vec<OwnedFrame> = written
    .frames
    .into_iter()
    .filter(|frame| matches!(frame, OwnedFrame::Chapter { .. }))
    .collect();
  let given: Vec<OwnedFrame> = chapters
    .iter()
    .enumerate()
    .map(|(index, chapter)| OwnedFrame::Chapter {
      element: format!("ch{index}"),
      start_ms: chapter.start_ms(),
      end_ms: chapter.end_ms(),
      text: chapter
        .text()
        .iter()
        .map(|frame| OwnedFrame::Text {
          id: *frame.id().as_bytes(),
          description: frame.description().map(str::to_owned),
          text: frame.values()[0].to_owned(),
        })
        .collect(),
    })
    .collect();
  assert_eq!(held, given, "{tag:?}");
}

/// Whether FFmpeg hands back `chapter`, alone in a tag of the kind of
/// `tag`.
fn taken_alone(corpus: &Corpus, tag: &Id3v2<'_>, chapter: &Chapter<'_>) -> bool {
  let alone = [*chapter];
  let tag = tag.with_text(&[]).with_pictures(&[]).with_chapters(&alone);
  let (read, _) = read(corpus, Some(tag), None).expect("a chapter of a tag taken");
  match read.ffmpeg.chapters.len() {
    0 => false,
    1 => true,
    more => panic!("{more} chapters of one: {tag:?}"),
  }
}

/// Opens, writes and reads back a stream of `tag` and `v1`; `None` where
/// the tag is refused.
fn read(
  corpus: &Corpus,
  tag: Option<Id3v2<'_>>,
  v1: Option<V1<'_>>,
) -> Option<(Read, Vec<Uncarried>)> {
  let mut options = Options::new(Layer::III);
  if let Some(tag) = tag {
    options = options.with_id3v2(tag);
  }
  let v1 = v1.as_ref().map(V1::tag);
  if let Some(v1) = v1 {
    options = options.with_id3v1(v1);
  }
  Writer::open(&options).ok()?;
  let frames = frames();
  let (stream, finished) = write(&options, frames.iter().map(Vec::as_slice), |_| {});
  if let Some(tag) = tag.filter(|tag| !tag.chapters().is_empty()) {
    holds_each_chapter(&tag, &stream);
  }
  let file = corpus.put("ledger.mp3", &stream);
  let read = Read {
    ffmpeg: corpus.avformat_tags(&file),
    mpg123: corpus.mpg123_tags(&file),
  };
  assert_eq!(read.ffmpeg.open, 0, "{tag:?} {v1:?}");
  Some((read, finished.report().uncarried().to_vec()))
}

/// **L2 — what a report does not name, each reader hands back as given;
/// what it names, it does not.** Tags made at random of every part: text
/// frames and `TXXX` of either version, lists, chapters with text of
/// their own, pictures, unsynchronisation and padding, and an ID3v1 tag
/// beside or alone — of the strings readers take for something else:
/// numbers, genres of numbers, dates, the names of other frames and of
/// FFmpeg's keys, a replay gain, white space at either end, control
/// characters, byte order marks, text past ASCII and past U+FFFF, and
/// text long enough for a version 2.4 size to read otherwise; and two
/// chapters of one span, told apart by their places and their titles, and
/// two pictures of one description, by their types. Of
/// each tag
/// libavformat's API hands back every entry, chapter and picture as given
/// exactly where the report holds no line that names FFmpeg's reading, and
/// libmpg123's exactly where it holds none that names its own. And a line
/// names the place: of every kind that names a frame, a chapter or a
/// picture to FFmpeg, the report holds the line of the first place the
/// reader's own answer shows changed, and no line where it shows none
/// ([`changed`]) — and the file holds each chapter at its own place, under
/// that place's element identifier ([`holds_each_chapter`]) — but of a version 2.3 tag with zeros in its frames, of
/// which FFmpeg hands back an unknown part (I23).
#[test]
#[ignore = "requires avformat-tags and mpg123-tags"]
fn l2_what_no_report_names_is_handed_back_as_given() {
  let corpus = Corpus::new();
  let mut state = 0x9E37_79B9_7F4A_7C15u64;
  let mut next = |bound: usize| {
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    (state >> 33) as usize % bound
  };
  let (long, wide) = ("a".repeat(130), "é".repeat(300));
  let strings = [
    "",
    " ",
    "a",
    "b",
    "a ",
    " a",
    "two words",
    "17",
    "(17)",
    "(4)x",
    "80s Pop",
    "200",
    "2024",
    "0105",
    "1230",
    "2024 x",
    "\u{FEFF}a",
    "\u{FFFE}b",
    "a\u{FEFF}",
    "a\rb",
    "a\tb",
    "\u{1}",
    "\u{7F}",
    "é",
    "☃",
    "𝄞",
    "TIT2",
    "title",
    "-3.5 dB",
    "Rock",
    "=;#",
    &long,
    &wide,
  ];
  let ids = [
    *b"TIT2", *b"TPE1", *b"TALB", *b"TCON", *b"TDRC", *b"TDRL", *b"TYER", *b"TDAT", *b"TIME",
    *b"TCMP", *b"TLEN", *b"TSSE", *b"TIT3", *b"T000",
  ];
  let descriptions = [
    "",
    "k",
    "K",
    "k ",
    "TIT2",
    "title",
    "artist",
    "TYER",
    "TDAT",
    "TIME",
    "TDRC",
    "date",
    "TT2",
    "REPLAYGAIN_TRACK_GAIN",
    "é",
    "\u{FEFF}k",
    "comment",
  ];
  let data: [&[u8]; 4] = [
    b"\xFF\xD8\xFF\xE0\xFF\xFF\0",
    b"\x89PNG\r\n\x1a\n",
    b"BM\xFF\xE0\xFF\0TIT2",
    b"GIF89a",
  ];
  let kinds = [
    PictureType::Other,
    PictureType::FrontCover,
    PictureType::Artist,
  ];
  let genres = [
    (255, None),
    (17, Some("Rock")),
    (0, Some("Blues")),
    (191, Some("Psybient")),
    (200, Some("a genre of no name")),
  ];

  let (mut read_whole, mut read_otherwise, mut refused, mut places) = ([0; 2], [0; 2], 0, 0);
  let (mut twins, mut alike) = ([0; 2], 0);
  let mut lines = BTreeSet::new();
  for _ in 0..600 {
    let version = [Id3v2Version::V3, Id3v2Version::V4][next(2)];
    // Half the tags of strings every reader hands back, so that a tag read
    // whole is no rarity.
    let plain = next(2) == 0;
    let string = |next: &mut dyn FnMut(usize) -> usize| match plain {
      true => ["a", "b", " a", "two words", "a\tb", "é", "☃", "Rock", "=;#"][next(9)],
      false => strings[next(strings.len())],
    };
    // The frames of a tag or a chapter: each of an identifier or a
    // description of its own, and its values.
    let text = |next: &mut dyn FnMut(usize) -> usize, most: usize| {
      let mut held: Vec<(Option<&str>, [u8; 4], Vec<&str>)> = Vec::new();
      for _ in 0..next(most + 1) {
        let (description, id) = match next(3) {
          0 if plain => (Some(["", "k", "title", "é"][next(4)]), *b"TXXX"),
          0 => (Some(descriptions[next(descriptions.len())]), *b"TXXX"),
          _ if plain => (None, ids[next(4)]),
          _ => (None, ids[next(ids.len())]),
        };
        if held
          .iter()
          .any(|(other, held, _)| (*other, *held) == (description, id))
        {
          continue;
        }
        let values = match (version, next(6)) {
          (Id3v2Version::V4, 0) if !plain => 1 + next(3),
          _ => 1,
        };
        held.push((description, id, (0..values).map(|_| string(next)).collect()));
      }
      held
    };
    let own = text(&mut next, 4);
    // Of a second chapter, half of the first's times: the two are told
    // apart by their places alone, and by their titles.
    let mut inner: Vec<(u32, u32, Vec<_>)> = Vec::new();
    for place in 0..next(5).saturating_sub(2) {
      let start = [0, 1, 1000, u32::MAX, next(1 << 30) as u32][next(5)];
      let end = start.saturating_add([0, 1, 5000, u32::MAX][next(4)]);
      let mut frames = text(&mut next, 2);
      if next(4) != 0 && !frames.iter().any(|(_, id, _)| id == b"TIT2") {
        frames.push((None, *b"TIT2", vec![["English", "Deutsch"][place]]));
      }
      let (start, end) = match inner.first() {
        Some(&(start, end, _)) if next(2) == 0 => (start, end),
        _ => (start, end),
      };
      inner.push((start, end, frames));
    }
    fn made<'a>(held: &'a [(Option<&'a str>, [u8; 4], Vec<&'a str>)]) -> Vec<TextFrame<'a>> {
      held
        .iter()
        .map(|(description, id, values)| match description {
          Some(description) => TextFrame::user_list(description, values),
          None => TextFrame::list(FrameId::new(*id), values),
        })
        .collect()
    }
    let own = made(&own);
    let inner: Vec<(u32, u32, Vec<TextFrame<'_>>)> = inner
      .iter()
      .map(|(start, end, frames)| (*start, *end, made(frames)))
      .collect();
    let chapters: Vec<Chapter<'_>> = inner
      .iter()
      .map(|(start, end, frames)| Chapter::new(*start, *end, frames))
      .collect();
    let mut pictures: Vec<Picture<'_>> = Vec::new();
    for _ in 0..next(5).saturating_sub(2) {
      // Half the second ones described as the first, of a type of its own.
      let described = match pictures.first() {
        Some(first) if next(2) == 0 => first.description(),
        _ => string(&mut next),
      };
      let picture = Picture::new(data[next(data.len())])
        .with_kind(kinds[next(kinds.len())])
        .with_description(described);
      if pictures
        .iter()
        .all(|other| (other.kind(), other.description()) != (picture.kind(), described))
      {
        alike += usize::from(
          pictures
            .iter()
            .any(|other| other.description() == described),
        );
        pictures.push(picture);
      }
    }
    let tag = Id3v2::new()
      .with_version(version)
      .with_unsynchronisation(next(4) == 0)
      .with_padding([0, 1, 3, 4, 10, 300][next(6)])
      .with_text(&own)
      .with_chapters(&chapters)
      .with_pictures(&pictures);
    let v1 = (next(3) == 0).then(|| V1 {
      text: [(); 5].map(|()| string(&mut next)),
      track: [0, 0, 1, 255][next(4)],
      genre: genres[next(genres.len())],
    });
    let empty = own.is_empty() && chapters.is_empty() && pictures.is_empty();
    let Some((read, report)) = read(&corpus, (!empty).then_some(tag), v1) else {
      refused += 1;
      continue;
    };
    let what = format!(
      "{tag:?}\n{v1:?}\n{report:?}\n{:?}\n{:?}",
      read.ffmpeg, read.mpg123
    );
    if let [(start, end, one), (from, to, other)] = &inner[..]
      && (start, end) == (from, to)
      && one != other
    {
      twins[usize::from(read.ffmpeg.chapters.len() == 2)] += 1;
    }
    let (ffmpeg, mpg123) = as_given(&tag, v1, &read);
    let of = report
      .iter()
      .map(named)
      .fold((false, false), |all, one| (all.0 | one.0, all.1 | one.1));
    assert_eq!(ffmpeg, !of.0, "FFmpeg: {what}");
    assert_eq!(mpg123, !of.1, "libmpg123: {what}");
    if !report.contains(&Uncarried::Id3v2Unsynchronised) {
      let alone = |chapter: &Chapter<'_>| taken_alone(&corpus, &tag, chapter);
      let changed = changed(&tag, &read.ffmpeg, alone);
      assert_eq!(placed(&report), changed, "{what}");
      places += 1;
    }
    for (index, whole) in [ffmpeg, mpg123].into_iter().enumerate() {
      read_whole[index] += usize::from(whole);
      read_otherwise[index] += usize::from(!whole);
    }
    for line in &report {
      let name = format!("{line:?}");
      lines.insert(name.split([' ', '{']).next().unwrap().to_owned());
    }
  }
  eprintln!(
    "L2: FFmpeg and libmpg123 read {read_whole:?} tags as given and {read_otherwise:?} otherwise, \
     each named; {refused} refused; the places of {places} compared; two chapters of one \
     span in {twins:?}, one dropped and both handed back; the lines {lines:?}"
  );
  assert!(
    read_whole
      .iter()
      .chain(&read_otherwise)
      .all(|&count| count > 50)
  );
  assert!(places > 300, "{places}");
  assert!(twins[0] > 0 && twins[1] > 30, "{twins:?}");
  assert!(alike > 30, "{alike} pictures described as another");
  // Every line a tag can have, beside the decoder's delay's.
  assert_eq!(lines.len(), 1 + 17, "{lines:?}");
}

/// **L3 — as many pictures as FFmpeg opens a file of are read back, and
/// one more is refused.** FFmpeg gives each attached picture a stream and
/// holds a file to a thousand, the audio's among them: of 999 pictures
/// both readers hand back every one, and a tag of 1000 — of which
/// `avformat_open_input` opens nothing, the audio with it — is refused by
/// name ([`Id3v2Refusal::PictureCount`]).
#[test]
#[ignore = "requires avformat-tags and mpg123-tags"]
fn l3_as_many_pictures_as_ffmpeg_opens_are_read_back() {
  let corpus = Corpus::new();
  let descriptions: Vec<String> = (0..1000).map(|index| format!("{index}")).collect();
  let data: Vec<Vec<u8>> = (0..1000u32)
    .map(|index| [b"BM", &index.to_le_bytes()[..]].concat())
    .collect();
  let pictures: Vec<Picture<'_>> = data
    .iter()
    .zip(&descriptions)
    .map(|(data, description)| Picture::new(data).with_description(description))
    .collect();
  let tag = Id3v2::new().with_pictures(&pictures[..999]);
  let (read, report) = read(&corpus, Some(tag), None).expect("999 pictures");
  assert_eq!(read.ffmpeg.streams.len(), 1000);
  assert_eq!(as_given(&tag, None, &read), (true, true));
  assert!(
    report.iter().map(named).all(|of| of == (false, false)),
    "{report:?}"
  );
  let tag = Id3v2::new().with_pictures(&pictures);
  assert_eq!(
    Writer::open(&Options::new(Layer::III).with_id3v2(tag)).err(),
    Some(OpenError::Id3v2(Id3v2Refusal::PictureCount {
      pictures: 1000
    }))
  );
}

/// **L4 — a name FFmpeg presents another under is reported, and no other
/// is.** Of every name of its tables (`ff_id3v2_34_metadata_conv`,
/// `ff_id3v2_4_metadata_conv`, `id3v2_2_metadata_conv`, `merge_date`,
/// `libavformat/id3v2.c` 48–91, 566–598), as it is and in small letters,
/// of the keys it gives, and of names of no table: a `TXXX` described so,
/// alone, in the tag and in a chapter. libavformat's API presents its
/// value under the description exactly where the report names nothing of
/// the frame ([`Uncarried::Id3v2KeyRenamed`]); libmpg123 hands the
/// description over in every case. So too of each text frame's identifier
/// of those tables: presented under a key of its own — one no other
/// frame of the tables has — or, `TDRL` alone, reported.
#[test]
#[ignore = "requires avformat-tags and mpg123-tags"]
fn l4_a_name_ffmpeg_presents_another_under_is_reported() {
  let corpus = Corpus::new();
  let frames = [
    "TALB", "TCOM", "TCON", "TCOP", "TENC", "TIT2", "TLAN", "TPE1", "TPE2", "TPE3", "TPOS", "TPUB",
    "TRCK", "TSSE", "TCMP", "TDRC", "TDRL", "TDEN", "TSOA", "TSOP", "TSOT", "TSST", "TIT1", "TYER",
    "TDAT", "TIME", "TIT3", "TLEN",
  ];
  let others = [
    "USLT",
    "TAL",
    "TCO",
    "TCP",
    "TT2",
    "TEN",
    "TP1",
    "TP2",
    "TP3",
    "TRK",
    "TYE",
    "TDA",
    "TIM",
    "title",
    "album",
    "artist",
    "date",
    "year",
    "compilation",
    "encoder",
    "TIT",
    "TIT22",
    "WXXX",
    "mood",
    "",
  ];
  let line = |report: &[Uncarried]| {
    report.iter().find_map(|line| match line {
      Uncarried::Id3v2KeyRenamed { at } => Some(*at),
      _ => None,
    })
  };
  let mut renamed = BTreeSet::new();
  for name in frames.iter().chain(&others) {
    for description in [name.to_string(), name.to_lowercase()] {
      // Four digits, which `merge_date` asks of a year.
      let user = [TextFrame::user(&description, "2024")];
      let tag = Id3v2::new().with_text(&user);
      let (read_back, report) = read(&corpus, Some(tag), None).expect("a tag");
      let held = &read_back.ffmpeg.metadata;
      let as_given = *held == [(description.clone().into_bytes(), b"2024".to_vec())];
      let at = (!as_given).then_some(Place::Text(0));
      assert_eq!(line(&report), at, "{description:?}: {held:?}");
      let extra = &read_back.mpg123.v2.as_ref().expect("the tag").extra;
      assert!(extra[0].0.starts_with(description.as_bytes()), "{extra:?}");

      let titled = [
        TextFrame::user(&description, "2024"),
        TextFrame::new(FrameId::TIT2, "t"),
      ];
      let chapters = [Chapter::new(0, 1, &titled)];
      let tag = Id3v2::new().with_chapters(&chapters);
      let (read_back, report) = read(&corpus, Some(tag), None).expect("a tag");
      let in_chapter = read_back.ffmpeg.chapters[0].get(&description) == Some(b"2024");
      // Of the title's own key, the chapter keeps one value.
      let shared = report
        .iter()
        .any(|line| matches!(line, Uncarried::Id3v2KeyShared { .. }));
      let at = (!in_chapter && !shared).then_some(Place::ChapterText {
        chapter: 0,
        frame: 0,
      });
      if !shared {
        assert_eq!(
          line(&report),
          at,
          "{description:?}: {:?}",
          read_back.ffmpeg.chapters
        );
      }
      if !as_given || (!in_chapter && !shared) {
        renamed.insert(description);
      }
    }
  }
  // 24 names of versions 2.3 and 2.4 and nine of 2.2, in either case, and
  // the year's two as they are written.
  assert_eq!(renamed.len(), 2 * 33 + 2, "{renamed:?}");

  let mut keys = BTreeSet::new();
  for id in frames {
    let text = [TextFrame::new(
      FrameId::new(id.as_bytes().try_into().unwrap()),
      "x",
    )];
    let tag = Id3v2::new().with_text(&text);
    let (read_back, report) = read(&corpus, Some(tag), None).expect("a tag");
    let (key, value) = &read_back.ffmpeg.metadata[0];
    assert_eq!(value, b"x", "{id}");
    let own = id == "TDRL" || keys.insert(key.clone());
    assert!(own, "{id}: {}", key.escape_ascii());
    assert_eq!(line(&report).is_some(), id == "TDRL", "{id}");
    if id == "TDRL" {
      assert!(keys.contains(key), "{}", key.escape_ascii());
    }
  }
}

/// Every identifier the crate names, written out by hand from the formats
/// (ID3v2.3 §4.2, ID3v2.4 `frames` §4.2) and from what FFmpeg 9.0.1 was
/// seen to hand back, and from nothing of the crate's: the constant and its
/// name, the four bytes a file holds, and the key FFmpeg files a text of
/// `2024` under.
const NAMED: [(FrameId, &str, [u8; 4], &str); 18] = [
  (FrameId::TIT2, "TIT2", [0x54, 0x49, 0x54, 0x32], "title"),
  (FrameId::TIT3, "TIT3", [0x54, 0x49, 0x54, 0x33], "TIT3"),
  (FrameId::TPE1, "TPE1", [0x54, 0x50, 0x45, 0x31], "artist"),
  (
    FrameId::TPE2,
    "TPE2",
    [0x54, 0x50, 0x45, 0x32],
    "album_artist",
  ),
  (FrameId::TALB, "TALB", [0x54, 0x41, 0x4C, 0x42], "album"),
  (FrameId::TRCK, "TRCK", [0x54, 0x52, 0x43, 0x4B], "track"),
  (FrameId::TPOS, "TPOS", [0x54, 0x50, 0x4F, 0x53], "disc"),
  (FrameId::TCON, "TCON", [0x54, 0x43, 0x4F, 0x4E], "genre"),
  (FrameId::TCOM, "TCOM", [0x54, 0x43, 0x4F, 0x4D], "composer"),
  (FrameId::TCOP, "TCOP", [0x54, 0x43, 0x4F, 0x50], "copyright"),
  (FrameId::TPUB, "TPUB", [0x54, 0x50, 0x55, 0x42], "publisher"),
  (FrameId::TLAN, "TLAN", [0x54, 0x4C, 0x41, 0x4E], "language"),
  (
    FrameId::TENC,
    "TENC",
    [0x54, 0x45, 0x4E, 0x43],
    "encoded_by",
  ),
  (FrameId::TSSE, "TSSE", [0x54, 0x53, 0x53, 0x45], "encoder"),
  (FrameId::TDRC, "TDRC", [0x54, 0x44, 0x52, 0x43], "date"),
  // Four digits, which FFmpeg makes a date of (`merge_date`).
  (FrameId::TYER, "TYER", [0x54, 0x59, 0x45, 0x52], "date"),
  (FrameId::TDAT, "TDAT", [0x54, 0x44, 0x41, 0x54], "TDAT"),
  // Under its description.
  (FrameId::TXXX, "TXXX", [0x54, 0x58, 0x58, 0x58], "described"),
];

/// The text frame of `id` and the text `2024`: a `TXXX` described
/// `described`.
fn dated(id: FrameId, name: &str) -> TextFrame<'static> {
  match name {
    "TXXX" => {
      let frame = TextFrame::user("described", "2024");
      assert_eq!(frame.id(), id, "what `TextFrame::user` makes");
      frame
    }
    _ => TextFrame::new(id, "2024"),
  }
}

/// **L5 — each identifier the crate names writes its own four bytes.**
/// Every public constant of [`FrameId`], read from the crate's source, is
/// in a table written out by hand ([`NAMED`]), once, and a tag of one frame
/// of it holds those four bytes at the frame's start, right after the
/// tag's ten-byte header, in either version. A constant of another's
/// letters — the language's written as the encoder's — fails here.
#[test]
fn l5_each_identifier_writes_its_own_bytes() {
  let source = include_str!("../src/id3v2.rs").replace("\r\n", "\n");
  let (_, constants) = source.split_once("\nimpl FrameId {\n").expect("its impl");
  let constants: Vec<&str> = constants
    .split("\n}\n")
    .next()
    .expect("its end")
    .lines()
    .filter_map(|line| line.trim().strip_prefix("pub const "))
    .filter(|line| !line.starts_with("fn "))
    .map(|line| line.split_once(':').expect("a type").0)
    .collect();
  assert_eq!(constants, NAMED.map(|(_, name, ..)| name));
  for (id, name, bytes, _) in NAMED {
    for version in [Id3v2Version::V3, Id3v2Version::V4] {
      let text = [dated(id, name)];
      let tag = Id3v2::new().with_version(version).with_text(&text);
      let options = Options::new(Layer::III).with_id3v2(tag);
      let (stream, _) = write(&options, [], |_| {});
      assert_eq!(&stream[..3], b"ID3", "{name}");
      assert_eq!(
        &stream[10..14],
        bytes,
        "{name}: {}",
        stream[10..14].escape_ascii()
      );
    }
  }
}

/// **L6 — FFmpeg files the text of each identifier the crate names under
/// the key the table states.** A tag of one frame of each ([`NAMED`]), in
/// either version: libavformat's API hands back one entry, under that key,
/// and libmpg123's the frame by its four bytes — a `TXXX` by its
/// description — with the text.
#[test]
#[ignore = "requires avformat-tags and mpg123-tags"]
fn l6_each_identifier_is_filed_under_its_key() {
  let corpus = Corpus::new();
  for (id, name, bytes, key) in NAMED {
    for version in [Id3v2Version::V3, Id3v2Version::V4] {
      let text = [dated(id, name)];
      let tag = Id3v2::new().with_version(version).with_text(&text);
      let (read, _) = read(&corpus, Some(tag), None).expect("a tag");
      let what = format!("{name}, {version:?}");
      assert_eq!(
        read.ffmpeg.metadata,
        [(key.as_bytes().to_vec(), b"2024".to_vec())],
        "{what}"
      );
      let v2 = read.mpg123.v2.expect("the tag");
      match name {
        "TXXX" => {
          assert!(v2.text.is_empty(), "{what}: {v2:?}");
          let [(description, text)] = &v2.extra[..] else {
            panic!("{what}: {v2:?}");
          };
          assert!(description.starts_with(b"described"), "{what}: {v2:?}");
          assert_eq!(text, b"2024", "{what}");
        }
        _ => assert_eq!(v2.text, [(bytes, b"2024".to_vec())], "{what}"),
      }
    }
  }
}

/// **L7 — a line names what FFmpeg handed back changed, and a chapter it
/// dropped is named by the line that says so.** The review's tags, each
/// read back, and its report whole. A chapter of a `TXXX` described `TIT2`
/// of 130 characters and the genre `17`: of version 2.4 FFmpeg hands back
/// no chapter of one, and the second of two, under whose frames the report
/// names the key and the genre; of version 2.3 both, the first named. A
/// list before another frame, which loses FFmpeg the chapter, and after
/// it, which does not. And three values that have nothing to do with each
/// other — a genre of a number, a picture's description that ends in
/// spaces, a language — of which two are changed and each is named.
#[test]
#[ignore = "requires avformat-tags and mpg123-tags"]
fn l7_a_line_names_what_ffmpeg_handed_back_changed() {
  let corpus = Corpus::new();
  let long = "a".repeat(130);
  let values = ["a", "b"];
  let genre = TextFrame::new(FrameId::TCON, "17");
  let (dropped, read_whole) = (
    [TextFrame::user("TIT2", &long), genre],
    [TextFrame::user("TIT2", "short"), genre],
  );
  let chapters = [
    Chapter::new(0, 400, &dropped),
    Chapter::new(400, 800, &read_whole),
  ];
  let list = TextFrame::list(FrameId::TPE2, &values);
  let title = TextFrame::new(FrameId::TIT2, "t");
  let (before, after) = ([title, list, genre], [title, genre, list]);
  let (astray, kept) = (
    [Chapter::new(0, 400, &before)],
    [Chapter::new(0, 400, &after)],
  );
  let text = [genre, TextFrame::new(FrameId::TLAN, "eng")];
  let cover = [Picture::new(b"\x89PNG\r\n\x1a\n").with_description("Cover  ")];
  let at = |chapter, frame| Place::ChapterText { chapter, frame };
  let misread = |frame| Uncarried::Id3v2ChapterMisread { at: at(0, frame) };
  let renamed = |chapter| {
    vec![
      Uncarried::Id3v2GenreRenamed { at: at(chapter, 1) },
      Uncarried::Id3v2KeyRenamed { at: at(chapter, 0) },
    ]
  };
  let unread = Uncarried::Id3v2ChaptersUnread;
  let v3 = Id3v2::new().with_version(Id3v2Version::V3);
  let v4 = Id3v2::new();
  for (what, tag, handed, report) in [
    (
      "one chapter, dropped",
      v4.with_chapters(&chapters[..1]),
      0,
      vec![misread(0), unread],
    ),
    (
      "two chapters, the first dropped",
      v4.with_chapters(&chapters),
      1,
      [renamed(1), vec![misread(0), unread]].concat(),
    ),
    (
      "one chapter of version 2.3",
      v3.with_chapters(&chapters[..1]),
      1,
      [renamed(0), vec![unread]].concat(),
    ),
    (
      "two chapters of version 2.3",
      v3.with_chapters(&chapters),
      2,
      [renamed(0), vec![unread]].concat(),
    ),
    (
      "a list before another frame",
      v4.with_chapters(&astray),
      0,
      vec![misread(1), unread],
    ),
    (
      "a list after every frame",
      v4.with_chapters(&kept),
      1,
      vec![
        Uncarried::Id3v2ValuesUnread { at: at(0, 2) },
        Uncarried::Id3v2GenreRenamed { at: at(0, 1) },
        unread,
      ],
    ),
    (
      "a genre, a language and a picture",
      v4.with_text(&text).with_pictures(&cover),
      0,
      vec![
        Uncarried::Id3v2GenreRenamed { at: Place::Text(0) },
        Uncarried::Id3v2DescriptionTrimmed { picture: 0 },
      ],
    ),
  ] {
    let (read, lines) = read(&corpus, Some(tag), None).expect("a tag");
    let lines: Vec<Uncarried> = lines
      .into_iter()
      .filter(|line| named(line) != (false, false))
      .collect();
    assert_eq!(read.ffmpeg.chapters.len(), handed, "{what}: {read:?}");
    assert_eq!(lines, report, "{what}");
    let alone = |chapter: &Chapter<'_>| taken_alone(&corpus, &tag, chapter);
    let changed = changed(&tag, &read.ffmpeg, alone);
    assert_eq!(placed(&lines), changed, "{what}");
    if what == "a genre, a language and a picture" {
      assert_eq!(read.ffmpeg.get("genre"), Some(&b"Rock"[..]));
      assert_eq!(read.ffmpeg.get("language"), Some(&b"eng"[..]));
    }
  }
}
