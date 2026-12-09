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
//! | [`Uncarried::Id3v2EmptyText`], [`Id3v2ValuesUnread`](Uncarried::Id3v2ValuesUnread), [`Id3v2GenreRenamed`](Uncarried::Id3v2GenreRenamed) | at open | a text frame written as the format has it, and read otherwise by FFmpeg: an empty first value, a list, a genre that opens with a number |
//! | [`Uncarried::Id3v1Cut`], [`Uncarried::Id3v1Respelled`] | at open | an ID3v1 field holds 30 bytes of ISO-8859-1, its year four |
//! | [`Uncarried::Id3v1Misread`] | at open | an ID3v1 field past ASCII, or ending in a space, which FFmpeg reads otherwise where the ID3v2 tag gives it no text |
//! | [`Uncarried::Gapless`], [`Uncarried::ReplayGain`] | at `finish` | stated, and no Xing frame to hold it: a sink that cannot seek, a layer I or II stream, or a stream of no frame |
//! | [`Uncarried::GaplessUnheeded`] | at `finish` | stated, and written into a Xing frame whose encoder string FFmpeg and symphonia do not take it under ([`Encoder::is_heeded`](crate::Encoder::is_heeded)) — the options' default, which names none |
//! | [`Uncarried::FrameCountUnheeded`] | at `finish` | a stream of fewer than 1984 bytes before an ID3v1 tag, which FFmpeg takes for a concatenated file |
//! | [`Uncarried::GaplessPastStream`] | at `finish` | a delay and padding together past the samples the frames decode to |
//! | [`Uncarried::PaddingBelowDecoderDelay`] | at `finish` | a padding below the 529 samples a layer III decoder holds back, which no reader trims to |
//! | [`Uncarried::ReplayGainUnheeded`] | at `finish` | a gain written where mpg123 does not apply it: beside no encoder string, or of no originator |
//! | [`Uncarried::ShortStream`] | at `finish` | a file of fewer than two frames, of which FFmpeg opens no stream |
//! | [`Uncarried::FreeFormat`] | at the first frame | a free-format stream, which FFmpeg and symphonia do not decode |

use core::fmt;

use crate::id3v2::Place;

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
}

impl fmt::Display for Id3v1Field {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(match self {
      Self::Title => "title",
      Self::Artist => "artist",
      Self::Album => "album",
      Self::Year => "year",
      Self::Comment => "comment",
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
  /// 368 in mpg123 1.34.1). FFmpeg reads it either way. No reader here
  /// applies the peak.
  ReplayGainUnheeded,
  /// The file, to FFmpeg: of fewer than two frames — one, or none beside
  /// a tag — which FFmpeg's demuxer opens no stream of: it looks for two
  /// consecutive frames where the audio starts, after the Xing frame
  /// where there is one (`mp3_read_header`, `libavformat/mp3dec.c`
  /// 418–431 in FFmpeg 9.0.1), and reads nothing of the file, its tags
  /// with it. mpg123 decodes the one frame of a stream with a Xing frame,
  /// and nothing of one without. A file of no byte reports nothing.
  ShortStream {
    /// The stream's frames.
    frames: u64,
  },
  /// The stream, to FFmpeg and symphonia: of free format, which neither
  /// decodes. FFmpeg opens the file, states its duration by the Xing
  /// frame where there is one, and decodes no sample of it (`Header
  /// missing`, FFmpeg 9.0.1); symphonia 0.6.1 refuses to open it. mpg123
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
  /// version 2.4's tag it reads right.
  Id3v2Unsynchronised,
  /// A text frame, to FFmpeg and mutagen: one whose first value is empty
  /// and which is no `TXXX` — written, of its encoding byte alone where
  /// it holds no other value, as the format has it, and read as no frame
  /// at all (`read_ttag`, `libavformat/id3v2.c` 368–369 in FFmpeg 9.0.1).
  /// ExifTool and the `id3` crate read the empty string back. The first
  /// such frame, of the tag's and then its chapters'.
  Id3v2EmptyText {
    /// The frame.
    at: Place,
  },
  /// A text frame's values after its first, to FFmpeg: a version 2.4
  /// list, written as the format has it, of which FFmpeg reads the first
  /// value alone (`read_ttag`, `libavformat/id3v2.c` 351–374 in FFmpeg
  /// 9.0.1). mutagen and the `id3` crate read every value. The first such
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
  /// genre (ID3v2.4 §4.2.3), and FFmpeg reads it so. The first such frame.
  Id3v2GenreRenamed {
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
  /// `libavformat/id3v1.c` 221–248 in FFmpeg 9.0.1). It reads the ID3v1
  /// tag only where the ID3v2 tag gives it no text (`mp3_read_header`,
  /// `libavformat/mp3dec.c` 401–402), and only then is this reported.
  /// ExifTool reads the field as written.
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
      Self::ShortStream { frames } => write!(
        f,
        "the stream, to FFmpeg: {frames} frames, fewer than the two FFmpeg opens a stream of"
      ),
      Self::FreeFormat => {
        f.write_str("the stream, to FFmpeg and symphonia: free format, which neither decodes")
      }
      Self::Id3v2 => f.write_str("the ID3v2 tag"),
      Self::Id3v2Unsynchronised => f.write_str(
        "the ID3v2 tag, to FFmpeg: written as version 2.3 has it, with the zeros of \
         unsynchronisation in it, which FFmpeg's reader misreads",
      ),
      Self::Id3v2EmptyText { at } => write!(
        f,
        "{at} of the ID3v2 tag, to FFmpeg and mutagen: its first value is empty, and read as \
         no frame"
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
      Self::Id3v1 => f.write_str("the ID3v1 tag"),
      Self::Id3v1Cut { field } => write!(f, "the end of the ID3v1 {field}"),
      Self::Id3v1Respelled { field } => {
        write!(f, "the ID3v1 {field}'s characters outside ISO-8859-1")
      }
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
  /// decoder's delay, the count not heeded, the replay gain not carried
  /// and not heeded, the short stream, free format — thirteen; the ID3v2
  /// tag not carried, misread, its empty text, its list and its genre;
  /// the ID3v1 tag, and each of ID3v1's five fields cut, respelled and
  /// misread. A line of the ID3v2 tag's frames names the first frame of
  /// its kind alone, so each is held once. No stream has them all at
  /// once: some exclude others.
  const LINES: usize = 34;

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
