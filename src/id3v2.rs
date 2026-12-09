//! The ID3v2 tag: before the first frame, written from borrowed text and
//! pictures in constant memory.
//!
//! [`Id3v2`] describes a tag of version 2.3 or 2.4: its text frames
//! ([`TextFrame`] — any `T***` frame, and `TXXX` with its description), its
//! pictures ([`Picture`], `APIC`) and its chapters ([`Chapter`], `CHAP`,
//! with the one `CTOC` that lists them). Every string and every picture is
//! **borrowed**: [`Id3v2::encode`] judges the whole tag, counts its bytes,
//! and answers a [`Head`], which yields the tag in runs — a picture's bytes
//! as the caller's own slice, never copied, and everything made here
//! through a buffer of [`Head::BUFFER`] bytes inside the head. Nothing is
//! allocated, and no size is patched afterwards: each frame's size and the
//! tag's are counted before the first byte is yielded.
//!
//! # The bytes
//!
//! The tag is the one FFmpeg's ID3v2 writer makes of the same frames
//! (`libavformat/id3v2enc.c` in FFmpeg 9.0.1), frame for frame and byte
//! for byte, but where the table below says otherwise:
//!
//! - **the order:** the text frames, the `CTOC`, each `CHAP`, each `APIC`,
//!   then the padding (`ff_id3v2_write_metadata`, 331–350; the pictures
//!   after it, `mp3enc.c` 555);
//! - **the encoding:** version 2.4 writes every string as UTF-8 (encoding
//!   3); version 2.3 writes a frame whose strings are all ASCII as
//!   ISO-8859-1 (encoding 0) and any other as UTF-16 with a byte order
//!   mark, little-endian (encoding 1) — `id3v2_put_ttag`, 75–79, and
//!   `ff_id3v2_write_apic`, 392–394;
//! - **a chapter:** its element identifier `ch` and its place, its start
//!   and end in milliseconds, both byte offsets `0xFFFFFFFF`, then its own
//!   text frames (`write_chapter`, 292–329); the `CTOC` is `toc`, top-level
//!   and ordered (flags 3), listing every chapter (`write_ctoc`, 259–290);
//! - **the padding:** ten zero bytes unless set otherwise — FFmpeg's
//!   minimum, "to fix cover art display with some software such as iTunes,
//!   Traktor, Serato, Torq" (`ff_id3v2_finish`, 432–435).
//!
//! | what | FFmpeg 9.0.1 | here | why |
//! |---|---|---|---|
//! | a `CHAP` or `CTOC` frame's size in version 2.4 | 32 plain bits (`avio_wb32`, 283, 321) | 28 synchsafe bits, as every version 2.4 frame's | the format's rule; a chapter frame of 128 bytes or more reads back at another size |
//! | more than 255 chapters | the count's low byte in the `CTOC`, every chapter listed after it (274–278) | refused at open ([`Id3v2Refusal::ChapterCount`]) | the count is one byte |
//! | the tag's size | written as zero, patched by a seek back (216–217, 439–442) | counted first, written once | one seek back in a stream, and it is the Xing frame's |
//! | an allocation's failure | a frame written empty, its size counted (the census's A18, findit-studio/mediaio#96) | no allocation | — |
//! | the frames | every key of a dictionary, a key that is no frame's as `TXXX`, FFmpeg's own `TSSE` added | the frames the caller names | the writer holds no dictionary and no key table; a muxer maps its keys |
//! | unsynchronisation | never | on request ([`Id3v2::with_unsynchronisation`]) | — |
//! | a text frame's last string | terminated (`avio_put_str`, 62–72) | ends with the frame: a terminator only between a `TXXX`'s description and its value | the format's layout (ID3v2.3 §4.2, ID3v2.4 §4.2), where a terminator in version 2.4 parts two strings of a list, so FFmpeg's ends the list on an empty one; the `id3` crate hands FFmpeg's back as the last character of a `TXXX`'s value |
//!
//! # Unsynchronisation
//!
//! Off unless asked for. On, no two bytes of the tag read as an MPEG
//! audio sync word: a zero byte is put after every `0xFF` that is followed
//! by a byte of `0xE0` or more, or by a zero — and after one that ends the
//! unit — which a reader takes out again. Version 2.3 treats everything
//! after the tag's header as one unit, and its tag size counts the bytes
//! as written; version 2.4 treats each frame's content apart, marks every
//! frame (format flags `0x0003`) and gives each a data length indicator,
//! the content's length before the zeros. Version 2.4 sets the header's
//! flag `0x80`; version 2.3 sets it where a zero went in, for the flag
//! says the tag holds a false synchronisation, now corrected (ID3v2.3
//! §5), and a version 2.3 tag the scheme leaves as it was is written
//! without it — the same bytes as a tag that never asked for it.
//!
//! **FFmpeg misreads version 2.3's.** A version 2.3 frame's size is its
//! content's before the zeros went in — the tag is one unit, and a reader
//! takes the zeros out of all of it before it reads a frame. FFmpeg's
//! reader takes the size for the frame's bytes in the file, and takes the
//! zeros out of that many (`id3v2_parse`, `libavformat/id3v2.c` 955,
//! 1002–1019 in FFmpeg 9.0.1): the frame the first zero falls in it reads
//! cut short, and every frame after it from the wrong place, or not at
//! all — a tag of two chapters and a title read back as no chapter and no
//! title. mutagen, and a reader written to the format, read the same tag
//! whole. Version 2.4's, a frame at a time, FFmpeg reads right. So a tag
//! FFmpeg is to read is of version 2.4, or is written without; and a
//! version 2.3 tag the scheme put a zero into before its last frame's
//! end is reported by name
//! ([`Uncarried::Id3v2Unsynchronised`](crate::Uncarried::Id3v2Unsynchronised)).
//! A zero after that end — where the last frame ends on `0xFF`, before
//! the padding or at the tag's end — FFmpeg takes for padding, which is
//! where it lies, and reads the tag right: not reported.
//!
//! # What is refused, by name
//!
//! [`Id3v2::encode`] refuses a tag before a byte of it exists
//! ([`Id3v2Refusal`]): a tag of no frame, an identifier that is not four
//! of `A`–`Z` and `0`–`9`, a text frame whose identifier is not a text
//! frame's, a string holding a NUL — which would end it early — a picture
//! whose MIME type is not printable ASCII, a second text frame of one
//! identifier or a second `TXXX` of one description, more chapters than
//! the `CTOC` counts, a chapter that ends before it starts, and a tag past
//! the 2²⁸ − 1 bytes its size field holds.
//!
//! What is not judged: whether a frame's identifier belongs to the tag's
//! version (`TDRC` is 2.4's, `TYER` 2.3's — a muxer's key table decides),
//! and whether two pictures share a description, which files in the wild
//! do.
//!
//! A repeated frame is found by holding each text frame against those
//! before it: the judging allocates nothing, so it keeps no set of what
//! it has seen. Its time grows by the square of a list's text frames —
//! 0.13 ms for 400 `TXXX` frames, 18 ms for 5,000 and 80 ms for 10,000
//! at open (a release build, the best of five, on an Apple M4 Pro) —
//! which no tag made by hand comes near, and which a caller that writes
//! tags from input it does not trust bounds by their count.

use core::fmt;

/// The version of an ID3v2 tag.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Id3v2Version {
  /// ID3v2.3: plain 32-bit frame sizes, ISO-8859-1 or UTF-16 text.
  ///
  /// Its unsynchronisation is of the whole tag, which FFmpeg's reader
  /// misreads wherever it put a zero into a frame
  /// ([`Id3v2::with_unsynchronisation`]).
  V3,
  /// ID3v2.4: synchsafe frame sizes, UTF-8 text. FFmpeg's default
  /// (`id3v2_version`, `mp3enc.c` 511–512).
  #[default]
  V4,
}

impl Id3v2Version {
  /// The version's byte in the tag's header.
  const fn byte(self) -> u8 {
    match self {
      Self::V3 => 3,
      Self::V4 => 4,
    }
  }
}

/// A frame's four-character identifier.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameId([u8; 4]);

impl FrameId {
  /// The title.
  pub const TIT2: Self = Self(*b"TIT2");
  /// The subtitle.
  pub const TIT3: Self = Self(*b"TIT3");
  /// The lead artist.
  pub const TPE1: Self = Self(*b"TPE1");
  /// The album artist.
  pub const TPE2: Self = Self(*b"TPE2");
  /// The album.
  pub const TALB: Self = Self(*b"TALB");
  /// The track number.
  pub const TRCK: Self = Self(*b"TRCK");
  /// The disc number.
  pub const TPOS: Self = Self(*b"TPOS");
  /// The genre.
  pub const TCON: Self = Self(*b"TCON");
  /// The composer.
  pub const TCOM: Self = Self(*b"TCOM");
  /// The copyright.
  pub const TCOP: Self = Self(*b"TCOP");
  /// The publisher.
  pub const TPUB: Self = Self(*b"TPUB");
  /// The language.
  pub const TLAN: Self = Self(*b"TLAN");
  /// The encoder: the person or organisation.
  pub const TENC: Self = Self(*b"TENC");
  /// The software and settings used for encoding.
  pub const TSSE: Self = Self(*b"TSSE");
  /// The recording time: version 2.4's.
  pub const TDRC: Self = Self(*b"TDRC");
  /// The year: version 2.3's.
  pub const TYER: Self = Self(*b"TYER");
  /// The day and month: version 2.3's.
  pub const TDAT: Self = Self(*b"TDAT");
  /// The user-defined text frame, which [`TextFrame::user`] makes.
  pub const TXXX: Self = Self(*b"TXXX");

  /// The identifier `id`. It is judged when the tag is
  /// ([`Id3v2Refusal::FrameId`]).
  pub const fn new(id: [u8; 4]) -> Self {
    Self(id)
  }

  /// The four characters.
  pub const fn as_bytes(&self) -> &[u8; 4] {
    &self.0
  }

  /// Whether it is four of `A`–`Z` and `0`–`9`.
  const fn is_well_formed(&self) -> bool {
    let mut i = 0;
    while i < 4 {
      if !(self.0[i].is_ascii_uppercase() || self.0[i].is_ascii_digit()) {
        return false;
      }
      i += 1;
    }
    true
  }
}

impl fmt::Debug for FrameId {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "FrameId({})", self.0.escape_ascii())
  }
}

impl fmt::Display for FrameId {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "{}", self.0.escape_ascii())
  }
}

/// A text frame: a `T***` frame's one string, or `TXXX`'s description and
/// value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextFrame<'a> {
  id: FrameId,
  description: Option<&'a str>,
  text: &'a str,
}

impl<'a> TextFrame<'a> {
  /// The text frame `id` holding `text`.
  ///
  /// An empty `text` makes a frame of its encoding byte alone: the least
  /// the format lets a frame be (ID3v2.3 §3.3 and ID3v2.4 §4, "a frame
  /// must be at least 1 byte big, excluding the header"), and one that
  /// says nothing. ExifTool reads an empty string back from it; FFmpeg
  /// and mutagen read no frame at all.
  pub const fn new(id: FrameId, text: &'a str) -> Self {
    Self {
      id,
      description: None,
      text,
    }
  }

  /// A user-defined text frame, `TXXX`: `text` under `description`.
  pub const fn user(description: &'a str, text: &'a str) -> Self {
    Self {
      id: FrameId::TXXX,
      description: Some(description),
      text,
    }
  }

  /// The frame's identifier.
  pub const fn id(&self) -> FrameId {
    self.id
  }

  /// A `TXXX` frame's description.
  pub const fn description(&self) -> Option<&'a str> {
    self.description
  }

  /// The text.
  pub const fn text(&self) -> &'a str {
    self.text
  }

  /// The frame's strings, in the order they are written.
  fn strings(&self) -> ([&'a str; 2], usize) {
    match self.description {
      Some(description) => ([description, self.text], 2),
      None => ([self.text, ""], 1),
    }
  }

  /// Whether `other` is a frame the format allows one of beside this: of
  /// its identifier, and for `TXXX` of its description.
  fn repeats(&self, other: &Self) -> bool {
    self.id == other.id && self.description == other.description
  }
}

/// What an attached picture shows: `APIC`'s picture type.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PictureType {
  /// Other.
  #[default]
  Other = 0,
  /// A 32×32 PNG file icon.
  FileIcon = 1,
  /// Another file icon.
  OtherFileIcon = 2,
  /// The front cover.
  FrontCover = 3,
  /// The back cover.
  BackCover = 4,
  /// A leaflet page.
  Leaflet = 5,
  /// The media, such as the label side of a disc.
  Media = 6,
  /// The lead artist, lead performer or soloist.
  LeadArtist = 7,
  /// The artist or performer.
  Artist = 8,
  /// The conductor.
  Conductor = 9,
  /// The band or orchestra.
  Band = 10,
  /// The composer.
  Composer = 11,
  /// The lyricist or text writer.
  Lyricist = 12,
  /// The recording location.
  RecordingLocation = 13,
  /// During the recording.
  DuringRecording = 14,
  /// During the performance.
  DuringPerformance = 15,
  /// A capture of the movie or video screen.
  ScreenCapture = 16,
  /// A bright coloured fish.
  BrightColouredFish = 17,
  /// An illustration.
  Illustration = 18,
  /// The band's or artist's logotype.
  BandLogo = 19,
  /// The publisher's or studio's logotype.
  PublisherLogo = 20,
}

impl PictureType {
  /// The type's byte in an `APIC` frame.
  pub const fn byte(self) -> u8 {
    self as u8
  }

  /// The type a byte of an `APIC` frame names; `None` past the
  /// twenty-one the format defines.
  pub const fn from_byte(byte: u8) -> Option<Self> {
    Some(match byte {
      0 => Self::Other,
      1 => Self::FileIcon,
      2 => Self::OtherFileIcon,
      3 => Self::FrontCover,
      4 => Self::BackCover,
      5 => Self::Leaflet,
      6 => Self::Media,
      7 => Self::LeadArtist,
      8 => Self::Artist,
      9 => Self::Conductor,
      10 => Self::Band,
      11 => Self::Composer,
      12 => Self::Lyricist,
      13 => Self::RecordingLocation,
      14 => Self::DuringRecording,
      15 => Self::DuringPerformance,
      16 => Self::ScreenCapture,
      17 => Self::BrightColouredFish,
      18 => Self::Illustration,
      19 => Self::BandLogo,
      20 => Self::PublisherLogo,
      _ => return None,
    })
  }
}

/// An attached picture: an `APIC` frame. Its bytes are borrowed, and
/// yielded as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Picture<'a> {
  mime_type: &'a str,
  kind: PictureType,
  description: &'a str,
  data: &'a [u8],
}

impl<'a> Picture<'a> {
  /// The picture `data`, of the MIME type `mime_type` — `image/jpeg`,
  /// `image/png` — of the type [`PictureType::Other`] and no description.
  pub const fn new(mime_type: &'a str, data: &'a [u8]) -> Self {
    Self {
      mime_type,
      kind: PictureType::Other,
      description: "",
      data,
    }
  }

  /// The MIME type.
  pub const fn mime_type(&self) -> &'a str {
    self.mime_type
  }

  /// What the picture shows.
  pub const fn kind(&self) -> PictureType {
    self.kind
  }

  /// The description.
  pub const fn description(&self) -> &'a str {
    self.description
  }

  /// The picture's bytes.
  pub const fn data(&self) -> &'a [u8] {
    self.data
  }

  /// Sets what the picture shows (consuming builder).
  #[must_use]
  pub const fn with_kind(mut self, kind: PictureType) -> Self {
    self.kind = kind;
    self
  }

  /// Sets the description (consuming builder).
  #[must_use]
  pub const fn with_description(mut self, description: &'a str) -> Self {
    self.description = description;
    self
  }
}

/// A chapter: a `CHAP` frame, its span in milliseconds and its own text
/// frames — its title a [`FrameId::TIT2`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Chapter<'a> {
  start_ms: u32,
  end_ms: u32,
  text: &'a [TextFrame<'a>],
}

impl<'a> Chapter<'a> {
  /// The chapter from `start_ms` to `end_ms`, holding the frames `text`.
  pub const fn new(start_ms: u32, end_ms: u32, text: &'a [TextFrame<'a>]) -> Self {
    Self {
      start_ms,
      end_ms,
      text,
    }
  }

  /// Where the chapter starts, in milliseconds.
  pub const fn start_ms(&self) -> u32 {
    self.start_ms
  }

  /// Where the chapter ends, in milliseconds.
  pub const fn end_ms(&self) -> u32 {
    self.end_ms
  }

  /// The chapter's own text frames.
  pub const fn text(&self) -> &'a [TextFrame<'a>] {
    self.text
  }
}

/// Where in a tag a refusal lies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
  /// A text frame, by its place among the tag's.
  Text(usize),
  /// A picture, by its place among the tag's.
  Picture(usize),
  /// A chapter's own text frame.
  ChapterText {
    /// The chapter, by its place among the tag's.
    chapter: usize,
    /// The frame, by its place among the chapter's.
    frame: usize,
  },
}

impl fmt::Display for Place {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Text(frame) => write!(f, "text frame {frame}"),
      Self::Picture(picture) => write!(f, "picture {picture}"),
      Self::ChapterText { chapter, frame } => write!(f, "chapter {chapter}'s text frame {frame}"),
    }
  }
}

/// Why a tag was not written. Nothing of it was yielded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Id3v2Refusal {
  /// A tag of no frame: the format requires one.
  #[error("an ID3v2 tag holds at least one frame")]
  Empty,
  /// An identifier that is not four of `A`–`Z` and `0`–`9`.
  #[error("{at}'s identifier is not four of A-Z and 0-9")]
  FrameId {
    /// The frame.
    at: Place,
  },
  /// A text frame whose identifier does not open with `T`, or is `TXXX`
  /// without the description [`TextFrame::user`] gives it.
  #[error("{at}'s identifier is not a text frame's")]
  NotText {
    /// The frame.
    at: Place,
  },
  /// A string holding a NUL, which would end it early: a text, a
  /// description or a MIME type.
  #[error("{at} holds a string with a NUL in it")]
  Nul {
    /// The frame.
    at: Place,
  },
  /// A picture's MIME type that is not printable ASCII: it is written
  /// with no encoding of its own.
  #[error("picture {picture}'s MIME type is not printable ASCII")]
  MimeType {
    /// The picture.
    picture: usize,
  },
  /// A second text frame of one identifier, or a second `TXXX` of one
  /// description: the format allows one.
  #[error("{at} repeats {first}")]
  Repeated {
    /// The second frame.
    at: Place,
    /// The first.
    first: Place,
  },
  /// More chapters than the `CTOC`'s one-byte count holds.
  #[error("{chapters} chapters are past the 255 a table of contents counts")]
  ChapterCount {
    /// The chapters offered.
    chapters: usize,
  },
  /// A chapter that ends before it starts.
  #[error("chapter {chapter} ends before it starts")]
  ChapterSpan {
    /// The chapter.
    chapter: usize,
  },
  /// A tag past the 28 bits its size is written in.
  #[error("a tag of {bytes} bytes is past the 268435455 its size field holds")]
  TooLarge {
    /// The bytes after the tag's header, as they would be written.
    bytes: u64,
  },
}

/// An ID3v2 tag: its version, its frames, and how it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Id3v2<'a> {
  version: Id3v2Version,
  unsynchronisation: bool,
  padding: u32,
  text: &'a [TextFrame<'a>],
  pictures: &'a [Picture<'a>],
  chapters: &'a [Chapter<'a>],
}

impl Default for Id3v2<'_> {
  fn default() -> Self {
    Self::new()
  }
}

impl<'a> Id3v2<'a> {
  /// The padding unless set: FFmpeg's ten bytes (`ff_id3v2_finish`,
  /// `id3v2enc.c` 432–435).
  pub const PADDING: u32 = 10;

  /// The most bytes a tag holds after its header: 28 bits.
  pub const SIZE_MAX: u64 = (1 << 28) - 1;

  /// A version 2.4 tag of no frame, not unsynchronised, of
  /// [`Self::PADDING`] bytes of padding.
  pub const fn new() -> Self {
    Self {
      version: Id3v2Version::V4,
      unsynchronisation: false,
      padding: Self::PADDING,
      text: &[],
      pictures: &[],
      chapters: &[],
    }
  }

  /// The version.
  pub const fn version(&self) -> Id3v2Version {
    self.version
  }

  /// Whether the tag is unsynchronised (see [the module](self)).
  pub const fn unsynchronisation(&self) -> bool {
    self.unsynchronisation
  }

  /// The zero bytes after the last frame.
  pub const fn padding(&self) -> u32 {
    self.padding
  }

  /// The text frames.
  pub const fn text(&self) -> &'a [TextFrame<'a>] {
    self.text
  }

  /// The pictures.
  pub const fn pictures(&self) -> &'a [Picture<'a>] {
    self.pictures
  }

  /// The chapters.
  pub const fn chapters(&self) -> &'a [Chapter<'a>] {
    self.chapters
  }

  /// Sets the version (consuming builder).
  #[must_use]
  pub const fn with_version(mut self, version: Id3v2Version) -> Self {
    self.version = version;
    self
  }

  /// Turns unsynchronisation on or off (consuming builder).
  ///
  /// **A version 2.3 tag written so is one FFmpeg misreads**, wherever
  /// the scheme put a zero into a frame: it reads the frame the zero falls
  /// in cut short, and the frames after it from the wrong place or not at
  /// all (see [the module](self#unsynchronisation)). A tag FFmpeg is to
  /// read is of version 2.4 ([`Id3v2Version::V4`], the default), whose
  /// unsynchronisation it reads right, or is written without. A stream
  /// opened with a version 2.3 tag the scheme put a zero into a frame of
  /// reports it
  /// ([`Uncarried::Id3v2Unsynchronised`](crate::Uncarried::Id3v2Unsynchronised));
  /// a version 2.3 tag the scheme leaves as it was is written without it.
  #[must_use]
  pub const fn with_unsynchronisation(mut self, on: bool) -> Self {
    self.unsynchronisation = on;
    self
  }

  /// Sets the zero bytes after the last frame (consuming builder).
  #[must_use]
  pub const fn with_padding(mut self, padding: u32) -> Self {
    self.padding = padding;
    self
  }

  /// Sets the text frames (consuming builder).
  #[must_use]
  pub const fn with_text(mut self, text: &'a [TextFrame<'a>]) -> Self {
    self.text = text;
    self
  }

  /// Sets the pictures (consuming builder).
  #[must_use]
  pub const fn with_pictures(mut self, pictures: &'a [Picture<'a>]) -> Self {
    self.pictures = pictures;
    self
  }

  /// Sets the chapters (consuming builder).
  #[must_use]
  pub const fn with_chapters(mut self, chapters: &'a [Chapter<'a>]) -> Self {
    self.chapters = chapters;
    self
  }

  /// Judges the whole tag and counts its bytes, and answers the head that
  /// yields them — or the refusal, by name, with nothing yielded.
  pub fn encode(&self) -> Result<Head<'a>, Id3v2Refusal> {
    self.judge()?;
    let body = self.body_len();
    if body > Self::SIZE_MAX {
      return Err(Id3v2Refusal::TooLarge { bytes: body });
    }
    // A version 2.3 tag the scheme leaves as it was is written without
    // it: the header's flag says the tag holds a false synchronisation,
    // now corrected (ID3v2.3 §5), and this one holds none.
    let plain = self.with_unsynchronisation(false);
    let tag = if self.unsync_whole() && body == plain.body_len() {
      plain
    } else {
      *self
    };
    Ok(Head {
      tag: Some(tag),
      body,
      at: Cursor::START,
      offset: 0,
      header_yielded: false,
      unit_open: false,
      unsync: Unsync::new(),
      yielded: 0,
      buffer: [0; Head::BUFFER],
    })
  }

  /// Every rule of the tag but its size (see [the module](self)).
  fn judge(&self) -> Result<(), Id3v2Refusal> {
    if self.text.is_empty() && self.pictures.is_empty() && self.chapters.is_empty() {
      return Err(Id3v2Refusal::Empty);
    }
    if self.chapters.len() > 255 {
      return Err(Id3v2Refusal::ChapterCount {
        chapters: self.chapters.len(),
      });
    }
    judge_text(self.text, Place::Text)?;
    for (chapter, entry) in self.chapters.iter().enumerate() {
      if entry.end_ms < entry.start_ms {
        return Err(Id3v2Refusal::ChapterSpan { chapter });
      }
      judge_text(entry.text, |frame| Place::ChapterText { chapter, frame })?;
    }
    for (picture, entry) in self.pictures.iter().enumerate() {
      if !entry
        .mime_type
        .bytes()
        .all(|byte| (0x20..0x7F).contains(&byte))
      {
        return Err(Id3v2Refusal::MimeType { picture });
      }
      if entry.description.contains('\0') {
        return Err(Id3v2Refusal::Nul {
          at: Place::Picture(picture),
        });
      }
    }
    Ok(())
  }

  /// Whether version 2.4's rule holds: each frame's content a unit of its
  /// own, marked and given a data length indicator.
  const fn unsync_by_frame(&self) -> bool {
    self.unsynchronisation && matches!(self.version, Id3v2Version::V4)
  }

  /// Whether version 2.3's rule holds: everything after the tag's header
  /// one unit.
  const fn unsync_whole(&self) -> bool {
    self.unsynchronisation && matches!(self.version, Id3v2Version::V3)
  }

  /// Whether this is a version 2.3 tag that unsynchronisation puts a zero
  /// into before its last frame's end: the tag FFmpeg's reader misreads
  /// (see [the module](self)). A zero after the last frame's last byte —
  /// where that byte is `0xFF`, before the padding or at the tag's end —
  /// FFmpeg takes for the padding it lies in, and reads the tag right.
  /// One more count of the tag, to its first zero, made only of a version
  /// 2.3 tag that asks for the scheme.
  pub(crate) fn unsync_misread(&self) -> bool {
    if !self.unsync_whole() {
      return false;
    }
    let mut unsync = Unsync::new();
    let mut at = Cursor::START;
    while let Some((run, zone, next)) = self.step(at) {
      if zone == Zone::Padding {
        break;
      }
      let len = run.len();
      if unsync.count(run) != len {
        return true;
      }
      at = next;
    }
    false
  }

  /// The top-level frames: the text frames, the table of contents where
  /// there are chapters, the chapters, the pictures.
  fn item(&self, item: usize) -> Option<Item<'a>> {
    let mut index = item;
    if let Some(frame) = self.text.get(index) {
      return Some(Item::Text(frame));
    }
    index -= self.text.len();
    if !self.chapters.is_empty() {
      if index == 0 {
        return Some(Item::Contents);
      }
      index -= 1;
      if let Some(chapter) = self.chapters.get(index) {
        return Some(Item::Chapter(index, chapter));
      }
      index -= self.chapters.len();
    }
    if let Some(picture) = self.pictures.get(index) {
      return Some(Item::Picture(picture));
    }
    index -= self.pictures.len();
    (index == 0 && self.padding > 0).then_some(Item::Padding)
  }

  /// The run at exactly `at` within the top-level frame `entry`, and the
  /// zone it lies in; `None` where the frame — or the chapter's text frame
  /// `at` lies in — has no such part.
  fn run(&self, entry: Item<'a>, at: Cursor) -> Option<(Run<'a>, Zone)> {
    match entry {
      Item::Text(frame) => match at.part {
        0 => Some((Run::Made(self.frame_header(entry, frame.id)), Zone::Header)),
        part => text_part(frame, self.version, part - 1).map(|run| (run, Zone::Content)),
      },
      Item::Contents => match at.part {
        0 => Some((
          Run::Made(self.frame_header(entry, FrameId(*b"CTOC"))),
          Zone::Header,
        )),
        1 => Some((
          // `toc`, top-level and ordered, and the count: at most 255, by
          // the judgment.
          Run::Made(
            Made::new()
              .put(b"toc\0")
              .put(&[0x03, self.chapters.len() as u8]),
          ),
          Zone::Content,
        )),
        part => (part - 2 < self.chapters.len())
          .then(|| (Run::Made(element_id(Made::new(), part - 2)), Zone::Content)),
      },
      Item::Chapter(index, chapter) => match (at.sub, at.part) {
        (0, 0) => Some((
          Run::Made(self.frame_header(entry, FrameId(*b"CHAP"))),
          Zone::Header,
        )),
        (0, 1) => Some((
          Run::Made(
            element_id(Made::new(), index)
              .put(&chapter.start_ms.to_be_bytes())
              .put(&chapter.end_ms.to_be_bytes())
              // Both byte offsets unused: the times decide.
              .put(&[0xFF; 8]),
          ),
          Zone::Content,
        )),
        (0, _) => None,
        (sub, part) => chapter.text.get(sub - 1).and_then(|frame| match part {
          0 => Some((
            Run::Made(
              Made::new()
                .put(&frame.id.0)
                .put(&self.size(text_len(frame, self.version)))
                .put(&[0, 0]),
            ),
            Zone::Content,
          )),
          part => text_part(frame, self.version, part - 1).map(|run| (run, Zone::Content)),
        }),
      },
      Item::Picture(picture) => {
        let encoding = Encoding::of(self.version, &[picture.description]);
        match at.part {
          0 => Some((
            Run::Made(self.frame_header(entry, FrameId(*b"APIC"))),
            Zone::Header,
          )),
          1 => Some((Run::Made(Made::new().put(&[encoding as u8])), Zone::Content)),
          2 => Some((Run::Raw(picture.mime_type.as_bytes()), Zone::Content)),
          3 => Some((
            Run::Made(
              Made::new()
                .put(&[0, picture.kind as u8])
                .put(encoding.mark()),
            ),
            Zone::Content,
          )),
          4 => Some((encoding.run(picture.description), Zone::Content)),
          5 => Some((
            Run::Made(Made::new().put(encoding.terminator())),
            Zone::Content,
          )),
          6 => Some((Run::Raw(picture.data), Zone::Content)),
          _ => None,
        }
      }
      Item::Padding => match at.part {
        0 => Some((Run::Zeros(self.padding as u64), Zone::Padding)),
        _ => None,
      },
    }
  }

  /// Where the frame `entry` goes on once the parts at `at` are done: a
  /// chapter's next text frame, or `None` past the frame's last byte.
  fn onward(entry: Item<'a>, at: Cursor) -> Option<Cursor> {
    match entry {
      Item::Chapter(_, chapter) if at.sub < chapter.text.len() => Some(Cursor {
        sub: at.sub + 1,
        part: 0,
        ..at
      }),
      _ => None,
    }
  }

  /// The run at `at`, the zone it lies in, and the place after it; `None`
  /// past the tag's last byte.
  fn step(&self, mut at: Cursor) -> Option<(Run<'a>, Zone, Cursor)> {
    loop {
      let entry = self.item(at.item)?;
      if let Some((run, zone)) = self.run(entry, at) {
        let next = Cursor {
          part: at.part + 1,
          ..at
        };
        return Some((run, zone, next));
      }
      at = Self::onward(entry, at).unwrap_or(Cursor {
        item: at.item + 1,
        sub: 0,
        part: 0,
      });
    }
  }

  /// A size as the version writes a frame's: 32 plain bits in 2.3, 28
  /// synchsafe ones in 2.4. The tag's size bounds every frame's.
  fn size(&self, len: u64) -> [u8; 4] {
    match self.version {
      Id3v2Version::V3 => (len as u32).to_be_bytes(),
      Id3v2Version::V4 => synchsafe(len),
    }
  }

  /// The content of the top-level frame `entry`: its bytes as stated, and
  /// as written — more where version 2.4's unsynchronisation puts zeros
  /// in. It walks the one frame and no other, so a tag's count is one walk
  /// of each.
  fn content_len(&self, entry: Item<'a>) -> (u64, u64) {
    // Past the header: the header is what this counts for.
    let mut at = Cursor {
      item: 0,
      sub: 0,
      part: 1,
    };
    let (mut plain, mut written) = (0u64, 0u64);
    let mut unsync = Unsync::new();
    let by_frame = self.unsync_by_frame();
    loop {
      match self.run(entry, at) {
        Some((run, _)) => {
          plain = plain.saturating_add(run.len());
          if by_frame {
            written = written.saturating_add(unsync.count(run));
          }
          at.part += 1;
        }
        None => match Self::onward(entry, at) {
          Some(next) => at = next,
          None => break,
        },
      }
    }
    if by_frame {
      (plain, written.saturating_add(unsync.finish()))
    } else {
      (plain, plain)
    }
  }

  /// The header of the top-level frame `entry`: its identifier, its size
  /// and its flags — and in version 2.4, unsynchronised, the data length
  /// indicator after them.
  fn frame_header(&self, entry: Item<'a>, id: FrameId) -> Made {
    let (plain, written) = self.content_len(entry);
    let header = Made::new().put(&id.0);
    if self.unsync_by_frame() {
      header
        .put(&self.size(written.saturating_add(4)))
        // Unsynchronised, with a data length indicator.
        .put(&[0x00, 0x03])
        .put(&synchsafe(plain))
    } else {
      header.put(&self.size(plain)).put(&[0, 0])
    }
  }

  /// The bytes after the tag's header, as they are written.
  fn body_len(&self) -> u64 {
    let mut total = 0u64;
    if self.unsync_whole() {
      // One unit: every run, the frames' headers and the padding too.
      let mut unsync = Unsync::new();
      let mut at = Cursor::START;
      while let Some((run, _, next)) = self.step(at) {
        total = total.saturating_add(unsync.count(run));
        at = next;
      }
      return total.saturating_add(unsync.finish());
    }
    let mut item = 0;
    while let Some(entry) = self.item(item) {
      total = total.saturating_add(match entry {
        Item::Padding => self.padding as u64,
        _ => {
          let (_, written) = self.content_len(entry);
          let indicator = if self.unsync_by_frame() { 4 } else { 0 };
          written.saturating_add(10 + indicator)
        }
      });
      item += 1;
    }
    total
  }
}

/// The rules of a list of text frames: each identifier well formed and a
/// text frame's, no string with a NUL, no frame the format allows one of
/// twice.
fn judge_text(
  frames: &[TextFrame<'_>],
  place: impl Fn(usize) -> Place,
) -> Result<(), Id3v2Refusal> {
  for (index, frame) in frames.iter().enumerate() {
    if !frame.id.is_well_formed() {
      return Err(Id3v2Refusal::FrameId { at: place(index) });
    }
    let user = frame.id == FrameId::TXXX;
    if frame.id.0[0] != b'T' || user != frame.description.is_some() {
      return Err(Id3v2Refusal::NotText { at: place(index) });
    }
    let (strings, count) = frame.strings();
    if strings[..count].iter().any(|string| string.contains('\0')) {
      return Err(Id3v2Refusal::Nul { at: place(index) });
    }
    if let Some(first) = frames[..index]
      .iter()
      .position(|other| frame.repeats(other))
    {
      return Err(Id3v2Refusal::Repeated {
        at: place(index),
        first: place(first),
      });
    }
  }
  Ok(())
}

/// Twenty-eight bits as four bytes of seven.
fn synchsafe(len: u64) -> [u8; 4] {
  [
    (len >> 21) as u8 & 0x7F,
    (len >> 14) as u8 & 0x7F,
    (len >> 7) as u8 & 0x7F,
    len as u8 & 0x7F,
  ]
}

/// A chapter's element identifier after `made`: `ch`, its place in
/// decimal, and a NUL (`write_chapter`, `id3v2enc.c` 307–308).
fn element_id(made: Made, index: usize) -> Made {
  let mut digits = [0u8; 20];
  let mut at = digits.len();
  let mut rest = index;
  loop {
    at -= 1;
    digits[at] = b'0' + (rest % 10) as u8;
    rest /= 10;
    if rest == 0 {
      break;
    }
  }
  made.put(b"ch").put(&digits[at..]).put(&[0])
}

/// The part `part` of a text frame's content: the encoding byte, then
/// its strings with a terminator between them — after a `TXXX`'s
/// description, and none after the frame's last string, which ends where
/// the frame does.
fn text_part<'a>(frame: &TextFrame<'a>, version: Id3v2Version, part: usize) -> Option<Run<'a>> {
  let (strings, count) = frame.strings();
  let encoding = Encoding::of(version, &strings[..count]);
  match part {
    0 => Some(Run::Made(
      Made::new().put(&[encoding as u8]).put(encoding.mark()),
    )),
    1 => Some(encoding.run(strings[0])),
    // The next string opens with a byte order mark of its own.
    2 if count == 2 => Some(Run::Made(
      Made::new().put(encoding.terminator()).put(encoding.mark()),
    )),
    3 if count == 2 => Some(encoding.run(strings[1])),
    _ => None,
  }
}

/// The bytes of a text frame's content.
fn text_len(frame: &TextFrame<'_>, version: Id3v2Version) -> u64 {
  let mut len = 0u64;
  let mut part = 0;
  while let Some(run) = text_part(frame, version, part) {
    len = len.saturating_add(run.len());
    part += 1;
  }
  len
}

/// How a frame's strings are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Encoding {
  /// ISO-8859-1, taken only for strings within ASCII, so the bytes are
  /// the string's own.
  Latin1 = 0,
  /// UTF-16 with a byte order mark, little-endian.
  Utf16 = 1,
  /// UTF-8: the string's own bytes.
  Utf8 = 3,
}

impl Encoding {
  /// The encoding of a frame holding `strings`: UTF-8 in version 2.4; in
  /// 2.3 ISO-8859-1 where all are ASCII, else UTF-16
  /// (`id3v2_put_ttag`, `id3v2enc.c` 75–79).
  fn of(version: Id3v2Version, strings: &[&str]) -> Self {
    match version {
      Id3v2Version::V4 => Self::Utf8,
      Id3v2Version::V3 if strings.iter().all(|string| string.is_ascii()) => Self::Latin1,
      Id3v2Version::V3 => Self::Utf16,
    }
  }

  /// What opens a string: UTF-16's byte order mark, or nothing.
  fn mark(self) -> &'static [u8] {
    match self {
      Self::Utf16 => &[0xFF, 0xFE],
      Self::Latin1 | Self::Utf8 => &[],
    }
  }

  /// What ends a string.
  fn terminator(self) -> &'static [u8] {
    match self {
      Self::Utf16 => &[0, 0],
      Self::Latin1 | Self::Utf8 => &[0],
    }
  }

  /// The run a string is written as.
  fn run(self, string: &str) -> Run<'_> {
    match self {
      Self::Utf16 => Run::Utf16(string),
      Self::Latin1 | Self::Utf8 => Run::Raw(string.as_bytes()),
    }
  }
}

/// A top-level part of a tag.
#[derive(Clone, Copy)]
enum Item<'a> {
  Text(&'a TextFrame<'a>),
  /// The `CTOC`.
  Contents,
  /// A `CHAP`, and its place among the chapters.
  Chapter(usize, &'a Chapter<'a>),
  Picture(&'a Picture<'a>),
  Padding,
}

/// A place in a tag: a top-level frame, within a chapter its text frame
/// (one past it, zero the chapter's own parts), and the part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cursor {
  item: usize,
  sub: usize,
  part: usize,
}

impl Cursor {
  const START: Self = Self {
    item: 0,
    sub: 0,
    part: 0,
  };
}

/// Where a run lies, which decides whether it is unsynchronised.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Zone {
  /// A top-level frame's header.
  Header,
  /// A top-level frame's content.
  Content,
  /// The padding.
  Padding,
}

/// Up to 24 bytes made here: a header, an encoding byte, a terminator, an
/// element identifier and its times.
#[derive(Clone, Copy)]
struct Made {
  bytes: [u8; Self::ROOM],
  len: usize,
}

impl Made {
  /// The longest: a chapter's element identifier of its three digits, six
  /// bytes, and its sixteen bytes of times.
  const ROOM: usize = 24;

  const fn new() -> Self {
    Self {
      bytes: [0; Self::ROOM],
      len: 0,
    }
  }

  /// `bytes` after what is held. Every caller's sum is within
  /// [`Self::ROOM`]; past it the rest would be dropped rather than panic.
  fn put(mut self, bytes: &[u8]) -> Self {
    let room = &mut self.bytes[self.len..];
    let taken = bytes.len().min(room.len());
    room[..taken].copy_from_slice(&bytes[..taken]);
    self.len += taken;
    self
  }

  fn as_slice(&self) -> &[u8] {
    &self.bytes[..self.len]
  }
}

/// One run of a tag's bytes.
#[derive(Clone, Copy)]
enum Run<'a> {
  /// Bytes made here.
  Made(Made),
  /// The caller's bytes, as they are.
  Raw(&'a [u8]),
  /// A string, as UTF-16 code units, little-endian.
  Utf16(&'a str),
  /// Zero bytes.
  Zeros(u64),
}

impl Run<'_> {
  /// The run's bytes, before any unsynchronisation.
  fn len(&self) -> u64 {
    match self {
      Self::Made(made) => made.len as u64,
      Self::Raw(bytes) => bytes.len() as u64,
      Self::Utf16(string) => 2 * string.encode_utf16().count() as u64,
      Self::Zeros(count) => *count,
    }
  }
}

/// The unsynchronisation scheme's one bit of state: whether the unit's
/// last byte so far was `0xFF`.
#[derive(Debug, Clone, Copy)]
struct Unsync {
  after_ff: bool,
}

impl Unsync {
  const fn new() -> Self {
    Self { after_ff: false }
  }

  /// Whether a zero goes before `byte`: after an `0xFF`, a byte that would
  /// read as the rest of a sync word, or a zero a reader would take out.
  fn stuffs(&self, byte: u8) -> bool {
    self.after_ff && (byte >= 0xE0 || byte == 0)
  }

  /// The bytes `bytes` are written as, counted.
  fn count_bytes(&mut self, bytes: &[u8]) -> u64 {
    let mut written = bytes.len() as u64;
    for &byte in bytes {
      written += self.stuffs(byte) as u64;
      self.after_ff = byte == 0xFF;
    }
    written
  }

  /// The bytes `run` is written as, counted.
  fn count(&mut self, run: Run<'_>) -> u64 {
    match run {
      Run::Made(made) => self.count_bytes(made.as_slice()),
      Run::Raw(bytes) => self.count_bytes(bytes),
      Run::Utf16(string) => {
        let mut written = 0u64;
        for unit in string.encode_utf16() {
          written = written.saturating_add(self.count_bytes(&unit.to_le_bytes()));
        }
        written
      }
      Run::Zeros(0) => 0,
      Run::Zeros(count) => {
        // Only the first zero can follow an `0xFF`.
        let written = count.saturating_add(self.after_ff as u64);
        self.after_ff = false;
        written
      }
    }
  }

  /// The unit ends: one zero more where its last byte was `0xFF`, so
  /// that what follows the unit cannot complete a sync word.
  fn finish(&mut self) -> u64 {
    let written = self.after_ff as u64;
    self.after_ff = false;
    written
  }
}

/// The bytes before the first frame: an ID3v2 tag, yielded in runs — or
/// nothing, for a stream opened without one.
///
/// [`Self::next`] answers the next run until the tag is whole. A run is
/// either the head's own buffer or a slice of the caller's own bytes — a
/// picture's, or a long string's, handed back as it is where the tag is
/// not unsynchronised — so the caller writes each before asking for the
/// next.
pub struct Head<'a> {
  tag: Option<Id3v2<'a>>,
  /// The bytes after the tag's header.
  body: u64,
  at: Cursor,
  /// What of the run at `at` is already yielded: bytes of a made or a raw
  /// run, bytes of a string's UTF-8, zeros of the padding.
  offset: u64,
  header_yielded: bool,
  /// Whether an unsynchronised unit is open: bytes of it were yielded,
  /// and its end is not.
  unit_open: bool,
  unsync: Unsync,
  yielded: u64,
  buffer: [u8; HEAD_BUFFER],
}

/// [`Head::BUFFER`], where the type's own name is not yet in reach.
const HEAD_BUFFER: usize = 512;

impl fmt::Debug for Head<'_> {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.debug_struct("Head")
      .field("len", &self.len())
      .field("yielded", &self.yielded)
      .finish_non_exhaustive()
  }
}

impl<'a> Head<'a> {
  /// The bytes of the buffer a head makes its runs in.
  pub const BUFFER: usize = HEAD_BUFFER;

  /// The head of a stream with no tag: nothing.
  pub(crate) const fn none() -> Self {
    Self {
      tag: None,
      body: 0,
      at: Cursor::START,
      offset: 0,
      header_yielded: true,
      unit_open: false,
      unsync: Unsync::new(),
      yielded: 0,
      buffer: [0; Self::BUFFER],
    }
  }

  /// The head's bytes in all: the tag's header and everything after it.
  pub const fn len(&self) -> u64 {
    match self.tag {
      Some(_) => 10 + self.body,
      None => 0,
    }
  }

  /// Whether the head is of no byte: a stream opened without a tag.
  pub const fn is_empty(&self) -> bool {
    self.tag.is_none()
  }

  /// The bytes not yet yielded.
  pub const fn remaining(&self) -> u64 {
    self.len() - self.yielded
  }

  /// Whether `zone`'s runs are unsynchronised.
  fn stuffed(tag: &Id3v2<'a>, zone: Zone) -> bool {
    tag.unsync_whole() || (tag.unsync_by_frame() && zone == Zone::Content)
  }

  /// The next run of the head's bytes, or `None` once all are yielded.
  // Not `Iterator::next`: a run borrows the head's own buffer, which an
  // iterator's item cannot.
  #[allow(clippy::should_implement_trait)]
  pub fn next(&mut self) -> Option<&[u8]> {
    let tag = self.tag?;
    let mut filled = 0;
    if !self.header_yielded {
      self.header_yielded = true;
      let flags = if tag.unsynchronisation { 0x80 } else { 0 };
      self.buffer[..3].copy_from_slice(b"ID3");
      self.buffer[3..6].copy_from_slice(&[tag.version.byte(), 0, flags]);
      self.buffer[6..10].copy_from_slice(&synchsafe(self.body));
      filled = 10;
    }
    loop {
      let step = tag.step(self.at);
      let stuffed = matches!(step, Some((_, zone, _)) if Self::stuffed(&tag, zone));
      if self.unit_open && !stuffed {
        // The unit's end: its last zero, where it ended on `0xFF`.
        if self.unsync.after_ff {
          if filled == Self::BUFFER {
            break;
          }
          self.buffer[filled] = 0;
          filled += 1;
        }
        self.unsync = Unsync::new();
        self.unit_open = false;
      }
      let Some((run, _, next)) = step else {
        break;
      };
      if stuffed {
        self.unit_open = true;
      }
      let room = &mut self.buffer[filled..];
      let (taken, made, done) = match run {
        Run::Raw(bytes) if !stuffed => {
          let rest = &bytes[self.offset as usize..];
          if rest.len() > room.len() {
            // Too long for the buffer: the caller's own slice, yielded as
            // it is, once what the buffer holds is.
            if filled > 0 {
              break;
            }
            self.at = next;
            self.offset = 0;
            self.yielded += rest.len() as u64;
            return Some(rest);
          }
          room[..rest.len()].copy_from_slice(rest);
          (rest.len() as u64, rest.len(), true)
        }
        Run::Raw(bytes) => {
          let rest = &bytes[self.offset as usize..];
          let (taken, made) = stuff(&mut self.unsync, rest, room);
          (taken as u64, made, taken == rest.len())
        }
        Run::Made(bytes) => {
          let rest = &bytes.as_slice()[self.offset as usize..];
          let (taken, made) = if stuffed {
            stuff(&mut self.unsync, rest, room)
          } else {
            let taken = rest.len().min(room.len());
            room[..taken].copy_from_slice(&rest[..taken]);
            (taken, taken)
          };
          (taken as u64, made, taken == rest.len())
        }
        Run::Utf16(string) => {
          let rest = &string[self.offset as usize..];
          let (mut taken, mut made) = (0, 0);
          for char in rest.chars() {
            let mut units = [0u16; 2];
            let mut bytes = [0u8; 4];
            let units = char.encode_utf16(&mut units);
            for (pair, unit) in bytes.as_chunks_mut::<2>().0.iter_mut().zip(units.iter()) {
              *pair = unit.to_le_bytes();
            }
            let bytes = &bytes[..2 * units.len()];
            // A character is written whole or not yet: four bytes, each
            // perhaps with a zero before it.
            if room.len() - made < 2 * bytes.len() {
              break;
            }
            made += if stuffed {
              stuff(&mut self.unsync, bytes, &mut room[made..]).1
            } else {
              room[made..made + bytes.len()].copy_from_slice(bytes);
              bytes.len()
            };
            taken += char.len_utf8();
          }
          (taken as u64, made, taken == rest.len())
        }
        Run::Zeros(count) => {
          let rest = count - self.offset;
          let mut made = 0;
          if stuffed && self.unsync.after_ff && rest > 0 {
            // The first zero after an `0xFF` takes one before it.
            if room.len() < 2 {
              (0, 0, false)
            } else {
              room[..2].copy_from_slice(&[0, 0]);
              self.unsync.after_ff = false;
              (1, 2, rest == 1)
            }
          } else {
            let taken = rest.min(room.len() as u64);
            room[..taken as usize].fill(0);
            made += taken as usize;
            (taken, made, taken == rest)
          }
        }
      };
      filled += made;
      if done {
        self.at = next;
        self.offset = 0;
      } else {
        // The buffer is full, or too full for the run's next piece.
        self.offset += taken;
        break;
      }
    }
    if filled == 0 {
      return None;
    }
    self.yielded += filled as u64;
    Some(&self.buffer[..filled])
  }
}

/// Writes `bytes` into `room` unsynchronised: how many were taken, and how
/// many written. A byte is taken only with room for it and the zero that
/// may go before it.
fn stuff(unsync: &mut Unsync, bytes: &[u8], room: &mut [u8]) -> (usize, usize) {
  let (mut taken, mut made) = (0, 0);
  while taken < bytes.len() && room.len() - made >= 2 {
    if unsync.after_ff {
      let byte = bytes[taken];
      if unsync.stuffs(byte) {
        room[made] = 0;
        made += 1;
      }
      room[made] = byte;
      made += 1;
      taken += 1;
      unsync.after_ff = byte == 0xFF;
      continue;
    }
    // No `0xFF` before: everything up to the next one, and it, is written
    // as it is.
    let limit = (bytes.len() - taken).min(room.len() - made);
    let span = match bytes[taken..taken + limit]
      .iter()
      .position(|&byte| byte == 0xFF)
    {
      Some(at) => at + 1,
      None => limit,
    };
    room[made..made + span].copy_from_slice(&bytes[taken..taken + span]);
    unsync.after_ff = bytes[taken + span - 1] == 0xFF;
    taken += span;
    made += span;
  }
  (taken, made)
}

#[cfg(test)]
mod tests {
  use std::{string::String, vec, vec::Vec};

  use proptest::prelude::*;

  use super::*;

  /// Every run of a head, as one buffer.
  fn collect(mut head: Head<'_>) -> Vec<u8> {
    let len = head.len();
    let mut bytes = Vec::new();
    while let Some(run) = head.next() {
      assert!(!run.is_empty(), "a run of no byte");
      bytes.extend_from_slice(run);
      assert_eq!(head.remaining(), len - bytes.len() as u64);
    }
    assert!(head.next().is_none(), "a head yields nothing after its end");
    assert_eq!(bytes.len() as u64, len, "the head's length is its bytes'");
    bytes
  }

  /// The scheme as its definition reads: a zero after each `0xFF` that
  /// the unit ends on, or that a byte of the top three bits or a zero
  /// follows.
  fn unsynchronise(unit: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for (at, &byte) in unit.iter().enumerate() {
      out.push(byte);
      if byte == 0xFF
        && unit
          .get(at + 1)
          .is_none_or(|&next| next >= 0xE0 || next == 0)
      {
        out.push(0);
      }
    }
    out
  }

  /// The scheme undone, as a reader does: the zero after each `0xFF` taken
  /// out.
  fn resynchronise(unit: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut after_ff = false;
    for &byte in unit {
      if !(after_ff && byte == 0) {
        out.push(byte);
      }
      after_ff = byte == 0xFF;
    }
    out
  }

  fn safe(len: usize) -> [u8; 4] {
    assert!(len < 1 << 28);
    [
      (len >> 21) as u8,
      (len >> 14 & 0x7F) as u8,
      (len >> 7 & 0x7F) as u8,
      (len & 0x7F) as u8,
    ]
  }

  /// A plain encoder of the same tag: each frame built whole in a buffer,
  /// its size taken from the buffer's length. It shares nothing with the
  /// streaming one but the format.
  fn reference(tag: &Id3v2<'_>) -> Vec<u8> {
    let v4 = tag.version == Id3v2Version::V4;
    let strings = |out: &mut Vec<u8>, strings: &[&str]| -> u8 {
      let utf16 = !v4 && !strings.iter().all(|string| string.is_ascii());
      for string in strings {
        if utf16 {
          out.extend_from_slice(&[0xFF, 0xFE]);
          for unit in string.encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
          }
          out.extend_from_slice(&[0, 0]);
        } else {
          out.extend_from_slice(string.as_bytes());
          out.push(0);
        }
      }
      if v4 { 3 } else { utf16 as u8 }
    };
    let text_content = |frame: &TextFrame<'_>| -> Vec<u8> {
      let mut content = vec![0];
      content[0] = match frame.description {
        Some(description) => strings(&mut content, &[description, frame.text]),
        None => strings(&mut content, &[frame.text]),
      };
      // A text frame's last string ends with the frame: its terminator,
      // of two bytes in UTF-16, comes off again.
      content.truncate(content.len() - if content[0] == 1 { 2 } else { 1 });
      content
    };
    let size = |len: usize| -> [u8; 4] {
      if v4 {
        safe(len)
      } else {
        (len as u32).to_be_bytes()
      }
    };
    let by_frame = tag.unsynchronisation && v4;
    let frame = |out: &mut Vec<u8>, id: &[u8; 4], content: &[u8]| {
      out.extend_from_slice(id);
      if by_frame {
        let written = unsynchronise(content);
        out.extend_from_slice(&size(written.len() + 4));
        out.extend_from_slice(&[0x00, 0x03]);
        out.extend_from_slice(&safe(content.len()));
        out.extend_from_slice(&written);
      } else {
        out.extend_from_slice(&size(content.len()));
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(content);
      }
    };

    let mut body = Vec::new();
    for entry in tag.text {
      frame(&mut body, &entry.id.0, &text_content(entry));
    }
    if !tag.chapters.is_empty() {
      let mut content = b"toc\0\x03".to_vec();
      content.push(tag.chapters.len() as u8);
      for index in 0..tag.chapters.len() {
        content.extend_from_slice(std::format!("ch{index}\0").as_bytes());
      }
      frame(&mut body, b"CTOC", &content);
    }
    for (index, chapter) in tag.chapters.iter().enumerate() {
      let mut content = std::format!("ch{index}\0").into_bytes();
      content.extend_from_slice(&chapter.start_ms.to_be_bytes());
      content.extend_from_slice(&chapter.end_ms.to_be_bytes());
      content.extend_from_slice(&[0xFF; 8]);
      for entry in chapter.text {
        let inner = text_content(entry);
        content.extend_from_slice(&entry.id.0);
        content.extend_from_slice(&size(inner.len()));
        content.extend_from_slice(&[0, 0]);
        content.extend_from_slice(&inner);
      }
      frame(&mut body, b"CHAP", &content);
    }
    for picture in tag.pictures {
      let mut content = vec![0];
      content.extend_from_slice(picture.mime_type.as_bytes());
      content.extend_from_slice(&[0, picture.kind as u8]);
      content[0] = strings(&mut content, &[picture.description]);
      content.extend_from_slice(picture.data);
      frame(&mut body, b"APIC", &content);
    }
    body.resize(body.len() + tag.padding as usize, 0);
    // Version 2.3 flags the tag only where a zero went in.
    let mut flagged = by_frame;
    if tag.unsynchronisation && !v4 {
      let written = unsynchronise(&body);
      flagged = written != body;
      body = written;
    }

    let mut out = b"ID3".to_vec();
    out.extend_from_slice(&[if v4 { 4 } else { 3 }, 0]);
    out.push(if flagged { 0x80 } else { 0 });
    out.extend_from_slice(&safe(body.len()));
    out.extend_from_slice(&body);
    out
  }

  /// **I1 — a tag's bytes, written out by hand.** One small tag of each
  /// version, against bytes typed from the format: the header and its
  /// synchsafe size, each frame's header in its version's size, the
  /// encoding byte, the strings — a terminator between two, none after the
  /// last — UTF-16's byte order mark, a picture's terminated strings, and
  /// the ten bytes of padding.
  #[test]
  fn i1_a_tags_bytes_are_the_formats() {
    let text = [
      TextFrame::new(FrameId::TIT2, "ab"),
      TextFrame::user("k", "é"),
    ];
    let pictures = [Picture::new("image/png", &[1, 2, 3])
      .with_kind(PictureType::FrontCover)
      .with_description("c")];
    let tag = Id3v2::new().with_text(&text).with_pictures(&pictures);

    let mut v4 = Vec::new();
    v4.extend_from_slice(b"ID3\x04\x00\x00\x00\x00\x00\x41");
    v4.extend_from_slice(b"TIT2\x00\x00\x00\x03\x00\x00\x03ab");
    v4.extend_from_slice(b"TXXX\x00\x00\x00\x05\x00\x00\x03k\x00\xC3\xA9");
    v4.extend_from_slice(b"APIC\x00\x00\x00\x11\x00\x00\x03image/png\x00\x03c\x00\x01\x02\x03");
    v4.extend_from_slice(&[0; 10]);
    assert_eq!(v4.len(), 10 + 0x41);
    assert_eq!(collect(tag.encode().unwrap()), v4);

    let mut v3 = Vec::new();
    v3.extend_from_slice(b"ID3\x03\x00\x00\x00\x00\x00\x47");
    v3.extend_from_slice(b"TIT2\x00\x00\x00\x03\x00\x00\x00ab");
    v3.extend_from_slice(b"TXXX\x00\x00\x00\x0B\x00\x00\x01");
    v3.extend_from_slice(b"\xFF\xFEk\x00\x00\x00\xFF\xFE\xE9\x00");
    v3.extend_from_slice(b"APIC\x00\x00\x00\x11\x00\x00\x00image/png\x00\x03c\x00\x01\x02\x03");
    v3.extend_from_slice(&[0; 10]);
    assert_eq!(v3.len(), 10 + 0x47);
    assert_eq!(
      collect(tag.with_version(Id3v2Version::V3).encode().unwrap()),
      v3
    );

    // A chapter and the table that lists it. Version 2.4's sizes are
    // synchsafe here too, which FFmpeg's are not.
    let title = [TextFrame::new(FrameId::TIT2, "one")];
    let chapters = [Chapter::new(0, 0x0102_0304, &title)];
    let tag = Id3v2::new().with_chapters(&chapters).with_padding(0);
    let mut v4 = Vec::new();
    v4.extend_from_slice(b"ID3\x04\x00\x00\x00\x00\x00\x40");
    v4.extend_from_slice(b"CTOC\x00\x00\x00\x0A\x00\x00toc\x00\x03\x01ch0\x00");
    v4.extend_from_slice(b"CHAP\x00\x00\x00\x22\x00\x00ch0\x00");
    v4.extend_from_slice(b"\x00\x00\x00\x00\x01\x02\x03\x04\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF");
    v4.extend_from_slice(b"TIT2\x00\x00\x00\x04\x00\x00\x03one");
    assert_eq!(v4.len(), 10 + 0x40);
    assert_eq!(collect(tag.encode().unwrap()), v4);
  }

  /// A tag's parts, owned, for the laws that make tags at random.
  #[derive(Debug, Clone)]
  struct Owned {
    version: Id3v2Version,
    unsynchronisation: bool,
    padding: u32,
    /// A frame's description, where it is a `TXXX`, and its text.
    text: Vec<(Option<String>, String)>,
    /// A picture's MIME type, description and bytes.
    pictures: Vec<(String, String, Vec<u8>)>,
    /// A chapter's start, length, and the texts of its frames.
    chapters: Vec<(u32, u32, Vec<String>)>,
  }

  impl Owned {
    /// Runs `law` on the tag these parts make.
    fn with<R>(&self, law: impl FnOnce(Id3v2<'_>) -> R) -> R {
      // An identifier of its own for each frame: `T` and three of the
      // thirty-six characters.
      let id = |index: usize| {
        let digit = |value: usize| b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"[value % 36];
        // Never `TXXX`: the second character stops short of `X`.
        FrameId::new([
          b'T',
          digit(index / 36 % 30),
          digit(index),
          digit(index / 1080),
        ])
      };
      let descriptions: Vec<String> = self
        .text
        .iter()
        .enumerate()
        .map(|(index, (description, _))| match description {
          Some(description) => std::format!("{index}{description}"),
          None => String::new(),
        })
        .collect();
      let text: Vec<TextFrame<'_>> = self
        .text
        .iter()
        .enumerate()
        .map(|(index, (description, text))| match description {
          Some(_) => TextFrame::user(&descriptions[index], text),
          None => TextFrame::new(id(index), text),
        })
        .collect();
      let pictures: Vec<Picture<'_>> = self
        .pictures
        .iter()
        .enumerate()
        .map(|(index, (mime_type, description, data))| {
          Picture::new(mime_type, data)
            .with_description(description)
            .with_kind(if index == 0 {
              PictureType::FrontCover
            } else {
              PictureType::BrightColouredFish
            })
        })
        .collect();
      let titles: Vec<Vec<TextFrame<'_>>> = self
        .chapters
        .iter()
        .map(|(_, _, texts)| {
          texts
            .iter()
            .enumerate()
            .map(|(index, text)| TextFrame::new(id(index), text))
            .collect()
        })
        .collect();
      let chapters: Vec<Chapter<'_>> = self
        .chapters
        .iter()
        .zip(&titles)
        .map(|(&(start, len, _), text)| Chapter::new(start, start.saturating_add(len), text))
        .collect();
      law(
        Id3v2::new()
          .with_version(self.version)
          .with_unsynchronisation(self.unsynchronisation)
          .with_padding(self.padding)
          .with_text(&text)
          .with_pictures(&pictures)
          .with_chapters(&chapters),
      )
    }
  }

  /// A string of no NUL: ASCII, Latin-1, the rest of the basic plane and
  /// past it, and often the characters whose UTF-16 holds an `0xFF` — the
  /// ones unsynchronisation turns on.
  fn string(max: usize) -> impl Strategy<Value = String> {
    let character = prop_oneof![
      4 => proptest::char::range(' ', '~'),
      2 => proptest::char::range('\u{A0}', '\u{FF}'),
      2 => proptest::sample::select(vec!['\u{FF}', '\u{E0FF}', '\u{FFE0}', '\u{FFFD}', '\u{FF00}', '\u{1FF}']),
      1 => proptest::char::range('\u{100}', '\u{FFFD}'),
      1 => proptest::char::range('\u{10000}', '\u{10FFFF}'),
    ];
    proptest::collection::vec(character, 0..max).prop_map(|chars| chars.into_iter().collect())
  }

  /// Bytes, rich in the ones unsynchronisation turns on.
  fn bytes(max: usize) -> impl Strategy<Value = Vec<u8>> {
    let byte = prop_oneof![
      3 => any::<u8>(),
      2 => Just(0xFFu8),
      1 => Just(0u8),
      1 => 0xE0u8..=0xFF,
    ];
    proptest::collection::vec(byte, 0..max)
  }

  fn owned() -> impl Strategy<Value = Owned> {
    let scale = if cfg!(miri) { 8 } else { 1 };
    let text = proptest::collection::vec(
      (
        proptest::option::of(string(40 / scale)),
        string(700 / scale),
      ),
      0..6,
    );
    let pictures = proptest::collection::vec(
      ("[ -~]{0,20}", string(60 / scale), bytes(2400 / scale)),
      0..3,
    );
    let chapters = proptest::collection::vec(
      (
        any::<u32>(),
        any::<u32>(),
        proptest::collection::vec(string(80 / scale), 0..3),
      ),
      0..4,
    );
    (
      any::<bool>(),
      any::<bool>(),
      prop_oneof![Just(0u32), Just(1), Just(10), 0u32..1200],
      text,
      pictures,
      chapters,
    )
      .prop_filter(
        "a tag holds a frame",
        |(_, _, _, text, pictures, chapters)| {
          !(text.is_empty() && pictures.is_empty() && chapters.is_empty())
        },
      )
      .prop_map(
        |(v3, unsynchronisation, padding, text, pictures, chapters)| Owned {
          version: if v3 {
            Id3v2Version::V3
          } else {
            Id3v2Version::V4
          },
          unsynchronisation,
          padding,
          text,
          pictures,
          chapters,
        },
      )
  }

  proptest! {
    #![proptest_config(ProptestConfig {
      cases: if cfg!(miri) { 2 } else { 256 },
      failure_persistence: None,
      ..ProptestConfig::default()
    })]

    /// **I2 — the head is the tag a plain encoder makes.** For any tag —
    /// either version, unsynchronised or not, any strings, pictures and
    /// chapters — the runs the head yields, end to end, are the bytes of
    /// an encoder that builds each frame whole in a buffer; the length the
    /// head states before its first run is their count, and so is the
    /// size in the tag's header.
    #[test]
    fn i2_the_head_is_the_tag_a_plain_encoder_makes(parts in owned()) {
      parts.with(|tag| {
        let head = tag.encode().expect("a tag within the rules");
        let stated = head.len();
        let streamed = collect(head);
        let plain = reference(&tag);
        prop_assert_eq!(stated, plain.len() as u64);
        prop_assert_eq!(&streamed[6..10], &safe(streamed.len() - 10));
        prop_assert!(streamed == plain, "the streamed tag is not the plain encoder's");
        Ok(())
      })?;
    }

    /// **I3 — an unsynchronised tag holds no sync word, and reads back.**
    /// Nowhere in it does an `0xFF` stand before a byte of the top three
    /// bits, and it does not end on one, so no reader takes any of it for
    /// a frame; and with the zeros a reader takes out, it is the tag as it
    /// would be written plain — the whole body in version 2.3, each
    /// frame's content in 2.4, whose data length indicator is that
    /// content's length. Version 2.4 flags it; version 2.3 flags it where
    /// a zero went in, and where none did, it is the plain tag, byte for
    /// byte.
    #[test]
    fn i3_an_unsynchronised_tag_holds_no_sync_word_and_reads_back(parts in owned()) {
      parts.with(|tag| {
        let plain = collect(tag.with_unsynchronisation(false).encode().unwrap());
        let written = collect(tag.with_unsynchronisation(true).encode().unwrap());
        prop_assert!(!written.windows(2).any(|pair| pair[0] == 0xFF && pair[1] >= 0xE0));
        prop_assert_ne!(*written.last().unwrap(), 0xFF);
        match tag.version {
          Id3v2Version::V3 => {
            prop_assert!(resynchronise(&written[10..]) == plain[10..]);
            if written[10..] == plain[10..] {
              prop_assert!(written == plain);
            } else {
              prop_assert_eq!(written[5], 0x80);
            }
          }
          Id3v2Version::V4 => {
            prop_assert_eq!(written[5], 0x80);
            // Frame by frame, both tags in step.
            let (mut at, mut plain_at) = (10, 10);
            while at < written.len() && written[at] != 0 {
              let read = |bytes: &[u8]| {
                bytes.iter().fold(0usize, |len, &byte| (len << 7) | byte as usize)
              };
              let size = read(&written[at + 4..at + 8]);
              let stated = read(&written[at + 10..at + 14]);
              let plain_size = read(&plain[plain_at + 4..plain_at + 8]);
              prop_assert_eq!(&written[at..at + 4], &plain[plain_at..plain_at + 4]);
              prop_assert_eq!(&written[at + 8..at + 10], &[0x00, 0x03]);
              prop_assert_eq!(stated, plain_size);
              let content = resynchronise(&written[at + 14..at + 10 + size]);
              prop_assert!(content == plain[plain_at + 10..plain_at + 10 + plain_size]);
              at += 10 + size;
              plain_at += 10 + plain_size;
            }
            // What is left of both is the padding.
            prop_assert!(written[at..] == plain[plain_at..]);
            prop_assert!(written[at..].iter().all(|&byte| byte == 0));
          }
        }
        Ok(())
      })?;
    }

    /// **I4 — a run is the head's buffer or the caller's own bytes.** No
    /// run is longer than the buffer but one that lies in a picture's or a
    /// string's own bytes — which the head never copies when they do not
    /// fit and need no zeros put in. So every picture too long for the
    /// buffer is lent, and an unsynchronised tag, which is written through
    /// the buffer, lends nothing — but a version 2.3 tag the scheme leaves
    /// as it was, which is written plain, its flag unset.
    #[test]
    fn i4_a_run_is_the_heads_buffer_or_the_callers_own_bytes(parts in owned()) {
      parts.with(|tag| {
        let within = |run: &[u8], lender: &[u8]| {
          let (run, lender) = (run.as_ptr_range(), lender.as_ptr_range());
          lender.start <= run.start && run.end <= lender.end
        };
        let strings = |frame: &TextFrame<'_>, run: &[u8]| {
          within(run, frame.text.as_bytes())
            || frame.description.is_some_and(|description| within(run, description.as_bytes()))
        };
        let mut head = tag.encode().unwrap();
        let (mut pictures, mut long) = (0, 0);
        while let Some(run) = head.next() {
          let picture = tag.pictures.iter().any(|picture| within(run, picture.data));
          let string = tag.text.iter().any(|frame| strings(frame, run))
            || tag.chapters.iter().flat_map(|chapter| chapter.text).any(|frame| strings(frame, run))
            || tag.pictures.iter().any(|picture| within(run, picture.description.as_bytes()));
          prop_assert!(run.len() <= Head::BUFFER || picture || string);
          pictures += picture as usize;
          long += (run.len() > Head::BUFFER) as usize;
        }
        let lendable = tag
          .pictures
          .iter()
          .filter(|picture| picture.data.len() > Head::BUFFER)
          .count();
        let flagged = collect(tag.encode().unwrap())[5] == 0x80;
        if flagged {
          prop_assert_eq!(long, 0);
        } else {
          prop_assert!(pictures >= lendable);
        }
        Ok(())
      })?;
    }
  }

  /// **I5 — a picture too long for the buffer is yielded as it is: one
  /// run, the caller's own slice.** Not copied, and not in pieces.
  #[test]
  fn i5_a_picture_is_yielded_as_the_callers_own_slice() {
    let data = vec![0xFFu8; 100_000];
    let pictures = [Picture::new("image/jpeg", &data).with_kind(PictureType::FrontCover)];
    let tag = Id3v2::new().with_pictures(&pictures);
    let mut head = tag.encode().unwrap();
    let mut seen = 0;
    while let Some(run) = head.next() {
      if run.len() > Head::BUFFER {
        assert!(core::ptr::eq(run, &data[..]));
        seen += 1;
      }
    }
    assert_eq!(seen, 1);
  }

  /// **I6 — each refusal is by name, and of the first rule broken.**
  #[test]
  fn i6_each_refusal_names_its_rule() {
    let refused = |tag: Id3v2<'_>| tag.encode().map(|head| head.len()).unwrap_err();
    assert_eq!(refused(Id3v2::new()), Id3v2Refusal::Empty);
    assert_eq!(refused(Id3v2::new().with_padding(100)), Id3v2Refusal::Empty);

    let text =
      |frame| refused(Id3v2::new().with_text(&[TextFrame::new(FrameId::TALB, "a"), frame]));
    let at = Place::Text(1);
    for id in [*b"tit2", *b"TIT\0", *b"TIT ", *b"T\xC3\xA9A"] {
      assert_eq!(
        text(TextFrame::new(FrameId::new(id), "a")),
        Id3v2Refusal::FrameId { at }
      );
    }
    for id in [*b"APIC", *b"WXXX", *b"CHAP", *b"TXXX"] {
      assert_eq!(
        text(TextFrame::new(FrameId::new(id), "a")),
        Id3v2Refusal::NotText { at }
      );
    }
    assert_eq!(
      text(TextFrame::new(FrameId::TIT2, "a\0b")),
      Id3v2Refusal::Nul { at }
    );
    assert_eq!(text(TextFrame::user("a\0", "b")), Id3v2Refusal::Nul { at });
    assert_eq!(
      text(TextFrame::new(FrameId::TALB, "b")),
      Id3v2Refusal::Repeated {
        at,
        first: Place::Text(0)
      }
    );
    // Two `TXXX` are two frames where their descriptions differ.
    let user = [TextFrame::user("a", "1"), TextFrame::user("b", "1")];
    assert!(Id3v2::new().with_text(&user).encode().is_ok());
    let user = [TextFrame::user("a", "1"), TextFrame::user("a", "2")];
    assert_eq!(
      refused(Id3v2::new().with_text(&user)),
      Id3v2Refusal::Repeated {
        at,
        first: Place::Text(0)
      }
    );

    let picture =
      |picture| refused(Id3v2::new().with_pictures(&[Picture::new("image/png", &[]), picture]));
    for mime_type in ["image/p\0ng", "image/pn\u{e9}", "image\n"] {
      assert_eq!(
        picture(Picture::new(mime_type, &[])),
        Id3v2Refusal::MimeType { picture: 1 }
      );
    }
    assert_eq!(
      picture(Picture::new("", &[]).with_description("a\0")),
      Id3v2Refusal::Nul {
        at: Place::Picture(1)
      }
    );

    let none = [];
    let bad = [
      TextFrame::new(FrameId::TIT2, "a"),
      TextFrame::new(FrameId::TIT2, "b"),
    ];
    let chapters = [Chapter::new(0, 0, &none), Chapter::new(5, 4, &none)];
    assert_eq!(
      refused(Id3v2::new().with_chapters(&chapters)),
      Id3v2Refusal::ChapterSpan { chapter: 1 }
    );
    let chapters = [Chapter::new(0, 0, &none), Chapter::new(4, 4, &bad)];
    assert_eq!(
      refused(Id3v2::new().with_chapters(&chapters)),
      Id3v2Refusal::Repeated {
        at: Place::ChapterText {
          chapter: 1,
          frame: 1
        },
        first: Place::ChapterText {
          chapter: 1,
          frame: 0
        },
      }
    );
    // A chapter's frames are its own: the tag's title is no repeat of it.
    let title = [TextFrame::new(FrameId::TIT2, "a")];
    let chapters = [Chapter::new(0, 1, &title), Chapter::new(1, 2, &title)];
    assert!(
      Id3v2::new()
        .with_text(&title)
        .with_chapters(&chapters)
        .encode()
        .is_ok()
    );
  }

  /// **I7 — the counts the format holds are the counts taken.** 255
  /// chapters are listed, the last as `ch254`, and one more is refused;
  /// a tag of 2²⁸ − 1 bytes is written and one byte more is refused, in
  /// either version, with no byte of it made.
  #[test]
  fn i7_the_formats_limits_are_the_writers() {
    let none = [];
    let chapters = vec![Chapter::new(7, 9, &none); 256];
    assert_eq!(
      Id3v2::new().with_chapters(&chapters).encode().unwrap_err(),
      Id3v2Refusal::ChapterCount { chapters: 256 }
    );
    let tag = Id3v2::new().with_chapters(&chapters[..255]);
    let bytes = collect(tag.encode().unwrap());
    assert!(bytes == reference(&tag));
    // 6 bytes, and 10 identifiers of 4, 90 of 5 and 155 of 6: 1426, which
    // is 11 × 128 + 18.
    assert_eq!(&bytes[10..20], b"CTOC\x00\x00\x0B\x12\x00\x00");
    assert_eq!(&bytes[20..26], b"toc\x00\x03\xFF");
    let last = b"CHAP\x00\x00\x00\x16\x00\x00ch254\x00\x00\x00\x00\x07\x00\x00\x00\x09";
    assert_eq!(
      &bytes[bytes.len() - 10 - 8 - last.len()..bytes.len() - 18],
      last
    );

    let text = [TextFrame::new(FrameId::TIT2, "")];
    for version in [Id3v2Version::V3, Id3v2Version::V4] {
      // The one frame is eleven bytes: its header, and its encoding.
      let tag = Id3v2::new().with_version(version).with_text(&text);
      let most = Id3v2::SIZE_MAX as u32 - 11;
      let head = tag.with_padding(most).encode().unwrap();
      assert_eq!(head.len(), 10 + Id3v2::SIZE_MAX);
      assert_eq!(
        tag.with_padding(most + 1).encode().unwrap_err(),
        Id3v2Refusal::TooLarge {
          bytes: Id3v2::SIZE_MAX + 1
        }
      );
      assert_eq!(
        tag.with_padding(u32::MAX).encode().unwrap_err(),
        Id3v2Refusal::TooLarge {
          bytes: u32::MAX as u64 + 11
        }
      );
    }
  }

  /// **I8 — a tag of many frames costs one walk of each.** Ten thousand
  /// frames are counted and written in a time and a stack that do not
  /// grow with how many follow.
  #[test]
  fn i8_a_tag_of_many_frames_is_counted_once() {
    let frames = if cfg!(miri) { 60 } else { 10_000 };
    let descriptions: Vec<String> = (0..frames)
      .map(|index| std::format!("key{index}"))
      .collect();
    let text: Vec<TextFrame<'_>> = descriptions
      .iter()
      .map(|description| TextFrame::user(description, "value"))
      .collect();
    for (version, unsynchronisation) in [
      (Id3v2Version::V3, false),
      (Id3v2Version::V3, true),
      (Id3v2Version::V4, false),
      (Id3v2Version::V4, true),
    ] {
      let tag = Id3v2::new()
        .with_version(version)
        .with_unsynchronisation(unsynchronisation)
        .with_text(&text);
      assert!(collect(tag.encode().unwrap()) == reference(&tag));
    }
  }
}
