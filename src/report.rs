//! The report: what the stream could not carry, by name.
//!
//! A writer refuses what it cannot write at all — a frame that is not one
//! ([`FrameRefusal`](crate::FrameRefusal)), a tag past its size field
//! ([`OpenError`](crate::OpenError)) — and writes nothing of it. What it
//! can write only by leaving something out it writes, and **reports**
//! ([`Report`], [`Uncarried`]): each thing left out, by name, known at
//! open where the options settle it and at `finish` where the stream
//! does. What it writes where it knows readers will not take it is as
//! good as left out, and is reported the same way.
//!
//! | what | when | why |
//! |---|---|---|
//! | [`Uncarried::FrameCount`], [`SeekTable`](Uncarried::SeekTable), [`AudioChecksum`](Uncarried::AudioChecksum) | at open | MP3 into a sink that cannot seek: no Xing frame is written, as its fields are known only after the stream |
//! | [`Uncarried::Encoder`] | at open; at `finish` | at open the same, where an encoder was named, or a layer I or II stream, which has no place for it; at `finish` a stream of no frame, whose Xing frame was never reserved |
//! | [`Uncarried::Id3v2`], [`Uncarried::Id3v1`] | at open | a layer I or II stream is frames alone, with no header and no trailer |
//! | [`Uncarried::Id3v2Unsynchronised`] | at open | a version 2.3 tag that unsynchronisation put a zero into a frame of: written as the format has it, and misread by FFmpeg ([`Id3v2::with_unsynchronisation`](crate::Id3v2::with_unsynchronisation)) |
//! | [`Uncarried::Id3v2Skipped`] | at open | a version 2.3 tag written with unsynchronisation, which mpg123 skips whole |
//! | [`Uncarried::Id3v2EmptyText`], [`Id3v2ValuesUnread`](Uncarried::Id3v2ValuesUnread), [`Id3v2GenreRenamed`](Uncarried::Id3v2GenreRenamed), [`Id3v2KeyShared`](Uncarried::Id3v2KeyShared), [`Id3v2ChapterMisread`](Uncarried::Id3v2ChapterMisread), [`Id3v2ChapterUntitled`](Uncarried::Id3v2ChapterUntitled) | at open | a text frame written as the format has it, and read otherwise by FFmpeg: an empty first value, a list, a genre that opens with a number, a key another frame's is read under, a version 2.4 chapter's frame of 128 bytes or more, a chapter of no title |
//! | [`Uncarried::Id3v2ByteOrderMark`] | at open | a version 2.3 string opening with U+FEFF or U+FFFE, written as the format has it, which libmpg123 takes for a byte order mark |
//! | [`Uncarried::Id3v1Cut`], [`Uncarried::Id3v1Respelled`] | at open | an ID3v1 field holds 30 bytes of ISO-8859-1, its year four |
//! | [`Uncarried::Id3v1Misread`] | at open | an ID3v1 field past ASCII, or ending in a space, or a genre past FFmpeg's list, which FFmpeg reads otherwise where the ID3v2 tag gives it no text |
//! | [`Uncarried::Gapless`], [`Uncarried::ReplayGain`] | at `finish` | stated, and no Xing frame to hold it: a sink that cannot seek, a layer I or II stream, or a stream of no frame |
//! | [`Uncarried::GaplessUnheeded`] | at `finish` | stated, and written into a Xing frame whose encoder string FFmpeg and symphonia do not take it under ([`Encoder::is_heeded`](crate::Encoder::is_heeded)) — the options' default, which names none |
//! | [`Uncarried::FrameCountUnheeded`] | at `finish` | a stream of fewer than 1984 bytes before an ID3v1 tag, which FFmpeg takes for a concatenated file |
//! | [`Uncarried::GaplessPastStream`] | at `finish` | a delay and padding together past the samples the frames decode to |
//! | [`Uncarried::PaddingBelowDecoderDelay`] | at `finish` | a padding below the 529 samples a layer III decoder holds back, which no reader trims to |
//! | [`Uncarried::ReplayGainUnheeded`] | at `finish` | a gain written where mpg123 does not apply it: beside no encoder string, or of no originator |
//! | [`Uncarried::ReplayGainRaised`] | at `finish` | an automatic gain beside a LAME before 3.95, which mpg123 applies 6 dB louder |
//! | [`Uncarried::ReplayGainOverridden`] | at `finish` | a gain written beside an ID3v2 `TXXX` replay gain, which FFmpeg or mpg123 takes in its place |
//! | [`Uncarried::ReplayGainPeakUnread`] | at `finish` | a peak written, which mpg123 does not read, nor FFmpeg beside no gain |
//! | [`Uncarried::ShortStream`] | at `finish` | a file that ends before FFmpeg finds two consecutive frames alike — of fewer than two frames, of frames each unlike the next, or of free format — of which FFmpeg opens no stream |
//! | [`Uncarried::FramesSkipped`] | at `finish` | the frames before the first two consecutive frames alike in channel mode, copyright, original and emphasis, which FFmpeg skips |
//! | [`Uncarried::FreeFormat`] | at the first frame | a free-format stream, which FFmpeg and symphonia do not decode |

use core::fmt;

use crate::id3v2::Place;

/// A reader the report names a line of: one that reads what was written
/// otherwise, where the line says so of it alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Reader {
  /// FFmpeg 9.0.1: libavformat's MP3 demuxer and ID3 readers, as the
  /// metadata, chapters and stream they hand an application, and the
  /// replay gain its `volume` filter applies. Not FFprobe's printing of
  /// them, which writes a noncharacter such as U+FFFE as U+FFFD where the
  /// metadata holds it as written, and of which nothing is reported.
  Ffmpeg,
  /// mpg123 1.34.1: libmpg123, as its API hands an application the
  /// tags, the decoded samples, the replay gain and the gapless trim. Not
  /// the `mpg123` program's display of the tags (`-t`, `--long-tag`),
  /// which rewrites their text by the locale and by whether its output
  /// is a terminal (`check_locale`, `utf8outstr`, `src/local.c`), and of
  /// which nothing is reported.
  Mpg123,
}

impl fmt::Display for Reader {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(match self {
      Self::Ffmpeg => "FFmpeg",
      Self::Mpg123 => "mpg123",
    })
  }
}

/// A field of an ID3v1 tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Id3v1Field {
  /// The title: 30 bytes.
  Title,
  /// The artist: 30 bytes.
  Artist,
  /// The album: 30 bytes.
  Album,
  /// The year: four bytes.
  Year,
  /// The comment: 30 bytes, or 28 beside a track number.
  Comment,
  /// The genre: one byte, its index in ID3v1's list.
  Genre,
}

impl fmt::Display for Id3v1Field {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(match self {
      Self::Title => "title",
      Self::Artist => "artist",
      Self::Album => "album",
      Self::Year => "year",
      Self::Comment => "comment",
      Self::Genre => "genre",
    })
  }
}

/// Something the stream could not carry, which was written without — or
/// carries where readers are known not to take it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Uncarried {
  /// The count of frames and of bytes, from which a reader takes a
  /// variable bit rate stream's duration without reading all of it: the
  /// Xing frame's, which an MP3 stream into a sink that cannot seek is
  /// written without.
  FrameCount,
  /// The table of contents a reader seeks by: the Xing frame's.
  SeekTable,
  /// The music length and the CRC-16 of the audio: the LAME extension's.
  AudioChecksum,
  /// The encoder's short version string the options named: the LAME
  /// extension's.
  Encoder,
  /// The encoder delay and padding the caller stated, without which
  /// playback is not gapless: the LAME extension's.
  Gapless {
    /// The delay stated, in samples.
    delay: u16,
    /// The padding stated, in samples.
    padding: u16,
  },
  /// The encoder delay and padding the caller stated, to FFmpeg and
  /// symphonia: they are written, into a Xing frame whose encoder string
  /// those readers do not take them under. Both take them only beside a
  /// string that opens with `LAME`, `Lavf` or `Lavc`
  /// ([`Encoder::is_heeded`](crate::Encoder::is_heeded)), and read such a
  /// file with nothing trimmed; so playback is not gapless there. Beside
  /// no string at all — the options' default — mpg123 and LAME's decoder
  /// do not take them either. Name the encoder
  /// ([`Options::with_encoder`](crate::Options::with_encoder)) and they
  /// are taken.
  GaplessUnheeded {
    /// The delay stated, in samples.
    delay: u16,
    /// The padding stated, in samples.
    padding: u16,
  },
  /// The count of frames, to FFmpeg, and the padding with it: written,
  /// into the Xing frame of a stream so short that the ID3v1 tag after it
  /// makes FFmpeg take the file for a concatenated one.
  ///
  /// FFmpeg's reader measures the bytes from after the Xing frame's
  /// header to the file's end, and where they are more than the frame
  /// counts by over a sixteenth of the count, it drops the count of
  /// frames (`mp3_parse_info_tag`, `libavformat/mp3dec.c` 176–199 in
  /// FFmpeg 9.0.1): it states the duration by the bit rate, and, as it
  /// cuts the padding off only by the count (263–266), decodes the
  /// padding; it still takes the delay. The tag's 128 bytes are over a
  /// sixteenth of a stream of fewer than 1984 bytes — about an eighth of
  /// a second at 128 kbit/s, two seconds at 8 kbit/s. Without the ID3v1
  /// tag ([`Options::with_id3v1`](crate::Options::with_id3v1)), FFmpeg
  /// takes the count.
  FrameCountUnheeded {
    /// The bytes the Xing frame counts: its own and the frames'.
    bytes: u32,
  },
  /// The encoder delay and padding the caller stated, past the stream:
  /// more samples together than its frames decode to, which no reader
  /// can trim, and FFmpeg states as a duration below zero. The Xing frame
  /// holds zeros in their place, as of a stream that states none.
  GaplessPastStream {
    /// The delay stated, in samples.
    delay: u16,
    /// The padding stated, in samples.
    padding: u16,
    /// The samples the stream's frames decode to, of each channel.
    samples: u64,
  },
  /// The end of the audio the caller stated, to every reader: a padding
  /// below the 529 samples a layer III decoder delays its output by
  /// ([`Gapless::DECODER_DELAY`](crate::Gapless::DECODER_DELAY)). It is
  /// written as stated, and the last `529 − padding` samples the delay
  /// and padding state as audio are still in the decoder when its frames
  /// run out: FFmpeg and mpg123 decode that many fewer, as no reader
  /// trims a padding below zero (`mp3dec.c` 264 in FFmpeg 9.0.1).
  PaddingBelowDecoderDelay {
    /// The padding stated, in samples.
    padding: u16,
  },
  /// The replay gain the caller stated: the LAME extension's.
  ReplayGain,
  /// The replay gain the caller stated, to mpg123: written, and not
  /// applied. mpg123 reads the LAME extension only beside an encoder
  /// string — none is the options' default
  /// ([`Options::with_encoder`](crate::Options::with_encoder)) — and
  /// takes a gain of no originator ([`Originator::Unset`](crate::Originator::Unset))
  /// for a gain not set (`check_lame_tag`, `src/libmpg123/parse.c` 276,
  /// 368 in mpg123 1.34.1). FFmpeg reads it either way. The peak mpg123
  /// reads in no case ([`Self::ReplayGainPeakUnread`]).
  ReplayGainUnheeded,
  /// The replay gain the caller stated, to mpg123: of the automatic
  /// originator ([`Originator::Automatic`](crate::Originator::Automatic),
  /// a [`Gain`](crate::Gain)'s default) beside an encoder string mpg123
  /// takes for a LAME before 3.95 ([`Encoder::is_old_lame`](crate::Encoder::is_old_lame)),
  /// whose gains were of an 83 dB reference: mpg123 applies it 6 dB
  /// louder than written (`check_lame_tag`, `src/libmpg123/parse.c`
  /// 288–305, 373 in mpg123 1.34.1). For a gain such a LAME wrote that is
  /// the gain it meant; for any other, 6 dB more. FFmpeg reads it as
  /// written.
  ReplayGainRaised,
  /// The replay gain the caller stated, to `reader`: written beside an
  /// ID3v2 tag's `TXXX` replay gain, which the reader takes in its place.
  /// Reported of a reader that reads both: the tag's frames — mpg123
  /// skips a version 2.3 tag written with unsynchronisation whole
  /// ([`Self::Id3v2Skipped`]), and of one FFmpeg misreads
  /// ([`Self::Id3v2Unsynchronised`]) the frames it reads are followed —
  /// and the Xing frame's gain ([`Self::ReplayGainUnheeded`]).
  ///
  /// FFmpeg files the first `TXXX` of each description, case aside, and
  /// where it files a `REPLAYGAIN_TRACK_GAIN` or `REPLAYGAIN_ALBUM_GAIN`
  /// of a value it reads — any but a number past ±21474.83647 dB as
  /// `strtol` reads it into an `int`; text of no number, an empty value
  /// among it, reads as 0 dB — it replaces the LAME extension's gains and
  /// peak, all, with the tag's (`parse_value`, `ff_replaygain_export`,
  /// `libavformat/replaygain.c` 38–66, 94–106, after `mp3_read_header`
  /// read the Xing frame's, `libavformat/mp3dec.c` 407–410 in FFmpeg
  /// 9.0.1). A peak alone it does not take.
  ///
  /// mpg123 takes a `TXXX` of the description `REPLAYGAIN_TRACK_GAIN` or
  /// `REPLAYGAIN_TRACK_PEAK`, case aside, of a value not empty, for the
  /// track's gain or peak, and drops the LAME extension's gain of the
  /// track for it — for the peak alone too, the gain then none; the
  /// album's likewise (`process_extra`, `src/libmpg123/id3.c` 750–801,
  /// and `check_lame_tag`, `parse.c` 382–389, in mpg123 1.34.1).
  ReplayGainOverridden {
    /// The reader.
    reader: Reader,
  },
  /// The replay gain's peak the caller stated, to `reader`: written, and
  /// not read. mpg123 reads no peak of the LAME extension ("I won't use
  /// this", `check_lame_tag`, `src/libmpg123/parse.c` 334–353 in mpg123
  /// 1.34.1), so it does not keep a gain it applies below clipping by it,
  /// as it keeps one by a `TXXX` peak. FFmpeg reads it only beside a gain
  /// (`ff_replaygain_export_raw`, `libavformat/replaygain.c` 75 in FFmpeg
  /// 9.0.1), and there its `volume` filter keeps the track's gain below
  /// clipping by it (`replaygain_noclip`, `libavfilter/af_volume.c` 86,
  /// 341–364). Beside the album's gain alone FFmpeg reads it as the
  /// track's peak, which the LAME extension's peak is (`mp3_parse_info_tag`,
  /// `libavformat/mp3dec.c` 294), and its filter keeps the album's gain
  /// below clipping by the album's peak, of which there is none: read as
  /// written, and not reported.
  ReplayGainPeakUnread {
    /// The reader.
    reader: Reader,
  },
  /// The file, to FFmpeg: one its demuxer opens no stream of, and reads
  /// nothing of, its tags with it. It looks for two consecutive frames
  /// alike in the header bits it compares ([`Self::FramesSkipped`]) where
  /// the audio starts, after the Xing frame where there is one, and fails
  /// where the file ends within the 64 KiB it searches
  /// (`mp3_read_header`, `libavformat/mp3dec.c` 414–431 in FFmpeg 9.0.1):
  /// a stream of fewer than two frames — one, or none beside a tag — or
  /// of frames each unlike the next, or a free format stream, of whose
  /// headers it reads none. mpg123 decodes the one frame of a stream with
  /// a Xing frame, and nothing of one without, and every frame of a
  /// longer stream. A file of no byte reports nothing.
  ShortStream {
    /// The stream's frames.
    frames: u64,
  },
  /// The stream's first frames, to FFmpeg: `frames` of them, which its
  /// demuxer skips as junk. It opens a stream at the first two
  /// consecutive frames alike in the header bits it compares — all but
  /// the CRC bit, the bit rate, the padding, the private bit and the mode
  /// extension: the channel mode, copyright, original and emphasis among
  /// them (`MP3_MASK`) — that start within 64 KiB of where the audio
  /// starts, after the Xing frame (`mp3_read_header`,
  /// `libavformat/mp3dec.c` 414–436 in FFmpeg 9.0.1). The standard lets
  /// those bits change from frame to frame, and a stream joined from two
  /// sources' frames can open on a frame unlike the next. mpg123 decodes
  /// every frame. Where no two alike start within the 64 KiB, FFmpeg
  /// opens the stream at its first frame and skips none — or, where the
  /// file ends first, opens none ([`Self::ShortStream`]). The search is
  /// followed by the frames' headers: FFmpeg's looks at every byte, and
  /// bytes within a frame that read as two headers alike, a frame's
  /// length apart, it would open at first; the writer does not read the
  /// frames' contents for them.
  ///
  /// The padding at the end goes with them: FFmpeg cuts it at the sample
  /// the Xing frame's count of frames puts the end at
  /// (`first_discard_sample`, `libavformat/mp3dec.c` 263–265), which the
  /// frames it decodes, fewer by those it skips, do not reach. So it
  /// decodes `frames × 1152` samples fewer at the start, or 576 of MPEG-2
  /// and 2.5, and at the end the padding as audio but for the 529 samples
  /// the decoder holds back — one line, as the two follow from the one
  /// skip, and a stream FFmpeg skips nothing of it trims right.
  FramesSkipped {
    /// The frames FFmpeg skips, from the first.
    frames: u64,
  },
  /// The stream, to FFmpeg and symphonia: of free format, which neither
  /// decodes. FFmpeg decodes no sample of it (`Header missing`, FFmpeg
  /// 9.0.1): of a file whose stream runs past the 64 KiB it searches for
  /// two frames it reads the header of, it opens the stream and states
  /// its duration by the Xing frame where there is one; of a shorter one
  /// it opens no stream at all, which is reported too
  /// ([`Self::ShortStream`]). symphonia 0.6.1 refuses to open it. mpg123
  /// decodes it, from a file or any input it can read ahead of.
  FreeFormat,
  /// The ID3v2 tag the options held: a layer I or II stream is frames
  /// alone.
  Id3v2,
  /// The ID3v2 tag, to FFmpeg: a version 2.3 tag that unsynchronisation
  /// put a zero into a frame of. It is written as the format has it, and
  /// FFmpeg's reader takes a frame's size for its bytes in the file: it
  /// reads the frame the first zero falls in cut short, and the frames
  /// after it from the wrong place or not at all
  /// ([`Id3v2::with_unsynchronisation`](crate::Id3v2::with_unsynchronisation)).
  /// A zero after the last frame it takes for padding, and reads right;
  /// version 2.4's tag it reads right. mpg123 reads none of such a tag
  /// ([`Self::Id3v2Skipped`]).
  Id3v2Unsynchronised,
  /// The ID3v2 tag, to mpg123: a version 2.3 tag written with
  /// unsynchronisation — where the scheme put a zero in, anywhere, as a
  /// tag it leaves as it was is written without — which mpg123 skips
  /// whole, reading none of its frames: its text, its pictures, a replay
  /// gain it holds (`INT123_parse_new_id3`, `src/libmpg123/id3.c`
  /// 1081–1086 in mpg123 1.34.1: "v2.3 de-unsync not implemented yet").
  /// FFmpeg reads it, but where a zero falls in a frame
  /// ([`Self::Id3v2Unsynchronised`]).
  Id3v2Skipped,
  /// A text frame, to FFmpeg and mutagen: one whose first value is empty
  /// and which is no `TXXX` — written, of its encoding byte alone where
  /// it holds no other value, as the format has it, and read as no frame
  /// at all (`read_ttag`, `libavformat/id3v2.c` 368–369 in FFmpeg 9.0.1).
  /// ExifTool and the `id3` crate read the empty string back, and so
  /// does libmpg123 of a frame of no other value; of a list, it hands
  /// over the values from the first not empty, the empty ones before it
  /// dropped (`INT123_id3_to_utf8`, `src/libmpg123/id3.c` 395–408 in
  /// mpg123 1.34.1). The first such frame, of the tag's and then its
  /// chapters'.
  Id3v2EmptyText {
    /// The frame.
    at: Place,
  },
  /// A text frame's values after its first, to FFmpeg: a version 2.4
  /// list, written as the format has it, of which FFmpeg reads the first
  /// value alone (`read_ttag`, `libavformat/id3v2.c` 351–374 in FFmpeg
  /// 9.0.1). mutagen and the `id3` crate read every value, and libmpg123
  /// hands each over, parted by zeros (`INT123_id3_to_utf8`,
  /// `src/libmpg123/id3.c` 395–408 in mpg123 1.34.1). The first such
  /// frame.
  Id3v2ValuesUnread {
    /// The frame.
    at: Place,
  },
  /// A genre, to FFmpeg: a `TCON` whose first value opens with a number
  /// — `80s Pop`, `(4)Eurodisco` — and is not that number alone, of
  /// which FFmpeg reads the number and presents ID3v1's genre of that
  /// index in its place, the rest dropped: `Folk`, `Disco` (`read_ttag`,
  /// `libavformat/id3v2.c` 356–360 in FFmpeg 9.0.1). A value that is a
  /// number alone, as `17` or `(17)`, is the format's way to name ID3v1's
  /// genre (ID3v2.4 §4.2.3; ID3v2.3 §4.2.1), and FFmpeg reads it so.
  /// libmpg123 hands the `TCON` over as written (`process_text`,
  /// `src/libmpg123/id3.c` 465–509 in mpg123 1.34.1): its genre is the
  /// application's to read. The first such frame.
  Id3v2GenreRenamed {
    /// The frame.
    at: Place,
  },
  /// Two text frames, to FFmpeg: read under one key of its metadata.
  /// FFmpeg files a text frame under a key — a `TXXX`'s description, any
  /// other frame's identifier — with case ignored, and drops a frame of a
  /// key a frame before it was filed under (`read_ttag`'s
  /// `AV_DICT_DONT_OVERWRITE`, `libavformat/id3v2.c` 342, 374 in FFmpeg
  /// 9.0.1); it renames the identifiers it knows to keys of its own —
  /// `TPE1` to `artist`, both `TDRC` and `TDRL` to `date`, and in the tag,
  /// not a chapter, version 2.2's `TT2` to `title`
  /// (`ff_id3v2_34_metadata_conv`, `id3v2_2_metadata_conv`,
  /// `ff_id3v2_4_metadata_conv`, 48–91) — and keeps two values under one
  /// key, or one where they are equal (`ff_metadata_conv`,
  /// `libavformat/metadata.c` 52), and in a chapter the last
  /// (`ff_id3v2_parse_chapters`'s `av_dict_copy`, `id3v2.c` 1243); and in
  /// the tag it makes a version 2.3 year, day and time one `date`
  /// (`merge_date`, `id3v2.c` 566–598), dropping a frame of a key it took
  /// another of and the `date` it writes over. So two `TXXX` of descriptions alike but for case, a
  /// `TXXX` of a key FFmpeg gives a frame — `artist` beside a `TPE1`,
  /// `TIT2` beside a `TIT2` — or `TDRC` beside `TDRL` reach FFmpeg as one
  /// value, or as two under one key, which FFprobe prints twice and a
  /// reader of one value a key — `av_dict_get`, a JSON reader of
  /// FFprobe's output — takes one of. The year, day and time `merge_date`
  /// makes the date of are the format's date (ID3v2.3 §4.2.1), and not
  /// reported. mutagen reads each frame as its own. The first such frame,
  /// of the tag's and then each chapter's.
  Id3v2KeyShared {
    /// The later frame.
    at: Place,
    /// The earlier frame, whose key it is read under.
    first: Place,
  },
  /// A chapter, to FFmpeg: one of a version 2.4 tag holding a text frame
  /// of 128 bytes or more. Its size is written as every version 2.4
  /// frame's is, in 28 synchsafe bits, and FFmpeg's reader takes a
  /// chapter's frame's size for 32 plain bits (`read_chapter`,
  /// `libavformat/id3v2.c` 737–741 in FFmpeg 9.0.1), which from 128 on is
  /// more than the frame: where that runs past the chapter, it drops the
  /// chapter whole, its title and its times with it; where not, it reads
  /// the chapter's frames from the wrong place. 43 Chinese characters
  /// are 129 bytes of UTF-8. mutagen reads the chapter right, and a
  /// version 2.3 tag's frame sizes are plain, which FFmpeg reads right.
  /// The first such frame.
  Id3v2ChapterMisread {
    /// The frame.
    at: Place,
  },
  /// A chapter, to FFmpeg: one of no title, which FFmpeg presents titled
  /// with its element identifier — `ch0` for the first chapter. It titles
  /// each chapter so before it reads the chapter's frames
  /// (`avpriv_new_chapter`, `libavformat/id3v2.c` 1238 in FFmpeg 9.0.1),
  /// and a frame it files under `title` replaces it (`av_dict_copy`,
  /// 1243): a `TIT2` of a first value, a `TXXX` of the description `title`
  /// or `TIT2`, case aside. The identifier is the writer's
  /// ([`Id3v2`](crate::Id3v2)'s chapters), and no title the caller gave;
  /// mutagen reads none. The first such chapter of those FFmpeg reads
  /// right: none of a version 2.3 tag it misreads
  /// ([`Self::Id3v2Unsynchronised`]), as unsynchronisation puts zeros into
  /// every chapter's offsets, eight bytes of `0xFF`. FFmpeg reads the
  /// chapter the first zero falls in short by them, and what follows from
  /// the wrong place: it presents that chapter at its times, titled with
  /// its element identifier unless a title frame lies whole before the
  /// cut, or drops it — a misread, which that line names. Nor one whose
  /// frame it misreads ([`Self::Id3v2ChapterMisread`]).
  Id3v2ChapterUntitled {
    /// The chapter.
    chapter: usize,
  },
  /// A string, to mpg123: of a version 2.3 tag it reads, a text frame's
  /// value or a `TXXX`'s description, or a picture's description, that
  /// opens with U+FEFF or U+FFFE. Version 2.3 holds ISO-8859-1, which has
  /// neither, and UTF-16 behind a byte order mark, so it is written as
  /// the format has it — the writer's mark, `FF FE`, then the character,
  /// `FF FE` or `FE FF` — and there is no other way to write it.
  /// libmpg123 takes each such pair a string opens with for a byte order
  /// mark, the last setting the byte order (`check_bom`,
  /// `src/libmpg123/id3.c` 1508–1529 in mpg123 1.34.1): it hands an
  /// application the string without the character, and after U+FFFE the
  /// rest read with its bytes swapped — `愀戀挀` of U+FFFE `abc` — and
  /// judges a replay gain by what it hands over
  /// ([`Self::ReplayGainOverridden`]): it applies the gain of a `TXXX`
  /// described U+FEFF then `REPLAYGAIN_TRACK_GAIN`, and takes no peak of
  /// one whose value is U+FEFF alone. It files a `TXXX` and a picture
  /// under the description it hands over, too, and keeps one of each
  /// description — of a picture, of each type — the later in the
  /// earlier's place (`add_id3_text`, `add_id3_picture`, 225–295): one
  /// of a description `Stimmung` and one of U+FEFF then `Stimmung` it
  /// hands over as one, the later of the two. FFmpeg reads one byte order
  /// mark, and the character after it as written; version 2.4's UTF-8
  /// libmpg123 hands over as written; it reads no chapter. The first such
  /// frame — the marked one, where it takes another's place or gives way
  /// to one: of the text frames, then of the pictures, which libmpg123
  /// hands an application that asks for them (`MPG123_PICTURE`).
  Id3v2ByteOrderMark {
    /// The frame.
    at: Place,
  },
  /// The ID3v1 tag the options held: a layer I or II stream is frames
  /// alone.
  Id3v1,
  /// An ID3v1 field longer than its place, written cut.
  Id3v1Cut {
    /// The field.
    field: Id3v1Field,
  },
  /// An ID3v1 field holding a character ISO-8859-1 has none for, written
  /// as `?`.
  Id3v1Respelled {
    /// The field.
    field: Id3v1Field,
  },
  /// An ID3v1 field, to FFmpeg: written in ISO-8859-1 as the format has
  /// it, and read otherwise. FFmpeg copies a field's bytes into its UTF-8
  /// metadata as they are, so a character past ASCII reads as a byte that
  /// is no UTF-8 — `D�j� vu` for `Déjà vu` — and it drops the spaces a
  /// field ends with, and a field of spaces alone (`get_string`,
  /// `libavformat/id3v1.c` 221–248 in FFmpeg 9.0.1); and a genre past
  /// the last of its list, 191 ([`id3v1::GENRE_MAX`](crate::id3v1::GENRE_MAX)),
  /// it reads as none (`parse_tag`, 272–274). It reads the ID3v1 tag only
  /// where the ID3v2 tag gives it no text (`mp3_read_header`,
  /// `libavformat/mp3dec.c` 401–402), and only then is this reported.
  /// ExifTool reads the field as written, and libmpg123 hands the tag's
  /// bytes over as they are, beside any ID3v2 tag (`mpg123_id3`).
  Id3v1Misread {
    /// The field.
    field: Id3v1Field,
  },
}

impl fmt::Display for Uncarried {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::FrameCount => f.write_str("the count of frames and bytes"),
      Self::SeekTable => f.write_str("the table of contents"),
      Self::AudioChecksum => f.write_str("the music length and CRC"),
      Self::Encoder => f.write_str("the encoder's short version string"),
      Self::Gapless { delay, padding } => {
        write!(
          f,
          "the encoder delay of {delay} samples and padding of {padding}"
        )
      }
      Self::GaplessUnheeded { delay, padding } => {
        write!(
          f,
          "the encoder delay of {delay} samples and padding of {padding}, to FFmpeg and \
           symphonia: written, and taken only beside an encoder string that opens with LAME, \
           Lavf or Lavc"
        )
      }
      Self::FrameCountUnheeded { bytes } => write!(
        f,
        "the count of frames, and the padding with it, to FFmpeg: written, and dropped, as \
         the ID3v1 tag after a stream of {bytes} bytes makes the file a concatenated one to \
         FFmpeg"
      ),
      Self::GaplessPastStream {
        delay,
        padding,
        samples,
      } => write!(
        f,
        "the encoder delay of {delay} samples and padding of {padding}, past the {samples} \
         samples of the stream"
      ),
      Self::PaddingBelowDecoderDelay { padding } => write!(
        f,
        "the last samples of the audio: a padding of {padding} samples, below the decoder's \
         delay of 529, leaves them undecoded"
      ),
      Self::ReplayGain => f.write_str("the replay gain"),
      Self::ReplayGainUnheeded => f.write_str(
        "the replay gain, to mpg123: written, beside no encoder string or with no originator",
      ),
      Self::ReplayGainRaised => f.write_str(
        "the replay gain, to mpg123: automatic, beside a LAME before 3.95, and applied 6 dB \
         louder",
      ),
      Self::ReplayGainOverridden { reader } => write!(
        f,
        "the replay gain, to {reader}: beside the ID3v2 tag's REPLAYGAIN_ TXXX, which it takes \
         in its place"
      ),
      Self::ReplayGainPeakUnread { reader } => {
        write!(
          f,
          "the replay gain's peak, to {reader}: written, and not read"
        )
      }
      Self::ShortStream { frames } => write!(
        f,
        "the stream, to FFmpeg: {frames} frames, ending before two consecutive frames alike, \
         and opened as no stream"
      ),
      Self::FramesSkipped { frames } => write!(
        f,
        "the first {frames} frames, to FFmpeg: before the first two consecutive frames alike in \
         channel mode, copyright, original and emphasis, and skipped as junk"
      ),
      Self::FreeFormat => {
        f.write_str("the stream, to FFmpeg and symphonia: free format, which neither decodes")
      }
      Self::Id3v2 => f.write_str("the ID3v2 tag"),
      Self::Id3v2Unsynchronised => f.write_str(
        "the ID3v2 tag, to FFmpeg: written as version 2.3 has it, with the zeros of \
         unsynchronisation in it, which FFmpeg's reader misreads",
      ),
      Self::Id3v2Skipped => f.write_str(
        "the ID3v2 tag, to mpg123: of version 2.3 and unsynchronised, which mpg123 skips whole",
      ),
      Self::Id3v2EmptyText { at } => write!(
        f,
        "{at} of the ID3v2 tag, to FFmpeg and mutagen: its first value is empty, and read as \
         no frame; to mpg123, of a list, the empty values it opens with dropped"
      ),
      Self::Id3v2ValuesUnread { at } => write!(
        f,
        "the values after the first of {at} of the ID3v2 tag, to FFmpeg, which reads the first"
      ),
      Self::Id3v2GenreRenamed { at } => write!(
        f,
        "the genre of {at} of the ID3v2 tag, to FFmpeg: it opens with a number, which FFmpeg \
         reads as ID3v1's genre of that index"
      ),
      Self::Id3v2KeyShared { at, first } => write!(
        f,
        "{at} of the ID3v2 tag, to FFmpeg: read under the key of {first}, one of their values \
         kept, or both under one key"
      ),
      Self::Id3v2ChapterMisread { at } => write!(
        f,
        "{at} of the ID3v2 tag, to FFmpeg: 128 bytes or more, its synchsafe size read as \
         plain, and the chapter dropped or misread"
      ),
      Self::Id3v2ChapterUntitled { chapter } => write!(
        f,
        "chapter {chapter} of the ID3v2 tag, to FFmpeg: of no title, and titled with its \
         element identifier, ch{chapter}"
      ),
      Self::Id3v2ByteOrderMark { at } => write!(
        f,
        "{at} of the ID3v2 tag, to mpg123: a string opening with U+FEFF or U+FFFE, which it \
         takes for a byte order mark"
      ),
      Self::Id3v1 => f.write_str("the ID3v1 tag"),
      Self::Id3v1Cut { field } => write!(f, "the end of the ID3v1 {field}"),
      Self::Id3v1Respelled { field } => {
        write!(f, "the ID3v1 {field}'s characters outside ISO-8859-1")
      }
      Self::Id3v1Misread {
        field: Id3v1Field::Genre,
      } => f.write_str("the ID3v1 genre, to FFmpeg: past the 191 of its list, read as none"),
      Self::Id3v1Misread { field } => write!(
        f,
        "the ID3v1 {field}, to FFmpeg: its characters past ASCII, or the spaces it ends with"
      ),
    }
  }
}

/// What the stream could not carry: what is known at open, and what
/// `finish` learns ([`Writer::report`](crate::Writer::report),
/// [`Finished::report`](crate::Finished::report)).
///
/// Empty when the stream holds everything the options and the caller
/// stated. It is of a fixed size — every line it can hold is one of a
/// closed set — so it allocates nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Report {
  lines: [Uncarried; Self::LINES],
  len: usize,
}

impl Report {
  /// The most lines a report holds, which is every line there is, each
  /// once: the Xing frame's three, the encoder; the gapless fields not
  /// carried, not heeded and past the stream, the padding below the
  /// decoder's delay, the count not heeded, the replay gain not carried,
  /// not heeded and raised, overridden and its peak unread to each of the
  /// two readers, the short stream, the frames skipped, free format —
  /// nineteen; the ID3v2 tag not carried, misread, skipped, its empty
  /// text, its list, its genre, its shared key, its misread chapter, its
  /// untitled one and its string opening with a byte order mark's
  /// character — ten; the ID3v1 tag, each of ID3v1's five fields
  /// cut and respelled, and each of its six misread — seventeen. A line
  /// of the ID3v2 tag's frames names the first frame of its kind alone,
  /// so each is held once. No stream has them all at once: some exclude
  /// others.
  const LINES: usize = 46;

  /// A report of nothing.
  pub(crate) const fn new() -> Self {
    Self {
      lines: [Uncarried::FrameCount; Self::LINES],
      len: 0,
    }
  }

  /// One more line; a line already there is not repeated.
  pub(crate) fn push(&mut self, line: Uncarried) {
    if self.uncarried().contains(&line) {
      return;
    }
    // Every line is one of the closed set counted in `LINES`, each held
    // once, so there is room; a line past it would be dropped rather than
    // panic.
    if let Some(slot) = self.lines.get_mut(self.len) {
      *slot = line;
      self.len += 1;
    }
  }

  /// Each thing not carried: what was known at open first — the Xing
  /// frame's fields, then the tags — then what `finish` learned.
  pub fn uncarried(&self) -> &[Uncarried] {
    &self.lines[..self.len]
  }

  /// Whether everything was carried.
  pub const fn is_empty(&self) -> bool {
    self.len == 0
  }
}

impl Default for Report {
  fn default() -> Self {
    Self::new()
  }
}

impl fmt::Debug for Report {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.debug_list().entries(self.uncarried()).finish()
  }
}
