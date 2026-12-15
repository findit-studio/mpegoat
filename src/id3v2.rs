//! The ID3v2 tag: before the first frame, written from borrowed text and
//! pictures in constant memory.
//!
//! [`Id3v2`] describes a tag of version 2.3 or 2.4: its text frames
//! ([`TextFrame`] — any `T***` frame, and `TXXX` with its description; in
//! version 2.4 a list of values), its pictures ([`Picture`], `APIC`) and
//! its chapters ([`Chapter`], `CHAP`, with the one `CTOC` that lists
//! them). Every string and every picture is **borrowed**:
//! [`Id3v2::encode`] judges the whole tag, counts its bytes, and answers a
//! [`Head`], which yields the tag in runs, each either the caller's own
//! bytes or the head's buffer of [`Head::BUFFER`] bytes. A picture's
//! bytes, or a string's, longer than the room the buffer has left are
//! yielded as the caller's own slice, not copied; shorter ones are copied
//! into the buffer beside what was made there, and so are all where
//! unsynchronisation puts zeros in, which only a copy can. Nothing is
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
//!   `ff_id3v2_write_apic`, 392–394 — which in version 2.3 is UCS-2, every
//!   character within U+FFFF (ID3v2.3 §3.3);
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
//! | a `CHAP` or `CTOC` frame's size in version 2.4 | 32 plain bits (`avio_wb32`, 283, 321) | 28 synchsafe bits, as every version 2.4 frame's | the format's rule; a chapter frame of 128 bytes or more reads back at another size. FFmpeg's reader reads a chapter's own frames' sizes as plain too (`read_chapter`, `id3v2.c` 737), and misreads such a frame of 128 bytes or more, or what follows a list in the chapter, reported ([`Uncarried::Id3v2ChapterMisread`](crate::Uncarried::Id3v2ChapterMisread)) |
//! | more than 255 chapters | the count's low byte in the `CTOC`, every chapter listed after it (274–278) | refused at open ([`Id3v2Refusal::ChapterCount`]) | the count is one byte |
//! | the tag's size | written as zero, patched by a seek back (216–217, 439–442) | counted first, written once | one seek back in a stream, and it is the Xing frame's |
//! | an allocation's failure | a frame written empty, its size counted (the census's A18, findit-studio/mediaio#96) | no allocation | — |
//! | the frames | every key of a dictionary, a key that is no frame's as `TXXX`, FFmpeg's own `TSSE` added | the frames the caller names | the writer holds no dictionary and no key table; a muxer maps its keys |
//! | unsynchronisation | never | on request ([`Id3v2::with_unsynchronisation`]) | — |
//! | a text frame's last string | terminated (`avio_put_str`, 62–72) | ends with the frame: a terminator only between a `TXXX`'s description and its value, and between a list's values | the format's layout (ID3v2.3 §4.2, ID3v2.4 §4.2), where a terminator in version 2.4 parts two strings of a list, so FFmpeg's ends the list on an empty one; the `id3` crate hands FFmpeg's back as the last character of a `TXXX`'s value. A `TXXX` of one empty value so ends at its description's terminator, and libmpg123 drops it but in UTF-16, reported ([`Uncarried::Id3v2EmptyValuesDropped`]) |
//! | a character past U+FFFF in version 2.3 | UTF-16's surrogate pair (75–79) | refused ([`Id3v2Refusal::Supplementary`]) | version 2.3's UCS-2 has no such character, and a UCS-2 reader makes two of the pair |
//! | a list of values | one string a frame, from FFmpeg's dictionary | version 2.4's list ([`TextFrame::list`]) | the format holds it; FFmpeg's reader takes the first value, reported ([`Uncarried::Id3v2ValuesUnread`](crate::Uncarried::Id3v2ValuesUnread)) |
//!
//! # Unsynchronisation
//!
//! Off unless asked for. On, no two bytes of the tag read as an MPEG
//! audio sync word: a zero byte is put after every `0xFF` that is followed
//! by a byte of `0xE0` or more, or by a zero — and after one that ends the
//! unit — which a reader takes out again. Version 2.3 treats everything
//! after the tag's header as one unit, and its tag size counts the bytes
//! as written; it sets the header's flag `0x80` where a zero went in, for
//! the flag says the tag holds a false synchronisation, now corrected
//! (ID3v2.3 §5), and a version 2.3 tag the scheme leaves as it was is
//! written without it — the same bytes as a tag that never asked for it.
//! Version 2.4 treats each frame's content apart: a frame the scheme puts
//! a zero into is marked (format flags `0x0003`) and given a data length
//! indicator, the content's length before the zeros; one it leaves as it
//! was is written as it is, unmarked, as the flag "SHOULD NOT be set"
//! there (ID3v2.4 structure §6.1) — every text frame, whose UTF-8 holds
//! no `0xFF`. The header's flag `0x80` says the scheme is applied to all
//! frames (§3.1), and FFmpeg and mutagen undo it on every frame where it
//! is set, so it is set where every frame is marked, and not otherwise.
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
//! frame's, a string holding a NUL — which would end it early — or a
//! newline, which neither version allows where a frame does not say so
//! (ID3v2.3 §3.3, ID3v2.4 structure §4), a character past U+FFFF in
//! version 2.3, a list of no value, a list in version 2.3, a `TMCL` or
//! `TIPL` of an odd count, a list that ends on an empty value, a picture
//! whose bytes are of no format FFmpeg reads an attached picture of — the
//! MIME type it is written with is its bytes' ([`Picture::mime_type`]) —
//! a version 2.3 picture description past 64 characters (ID3v2.3 §4.15),
//! a second text frame of one identifier or a second `TXXX` of one
//! description, a second picture of one type and one description or a
//! second of either file icon type (ID3v2.3 §4.15, ID3v2.4 §4.14), a 32×32
//! file icon that does not open with such a PNG's header, more pictures
//! than the 999 FFmpeg opens a file of, more chapters than the `CTOC`
//! counts, a chapter that ends before it starts, and a tag past the
//! 2²⁸ − 1 bytes its size field holds. Two pictures of one other type — two front
//! covers — with descriptions of their own are the format's, and written.
//! So are two of one description and different types, which are not: the
//! format asks for a description of its own of every picture ("only one
//! with the same content descriptor"), and FFmpeg writes a front and a
//! back cover with none. Both readers hand back both. Describe each, and
//! the tag is the format's.
//!
//! A repeated frame is found by holding each text frame against those
//! before it, and each picture against those before it: the judging
//! allocates nothing, so it keeps no set of what it has seen — nor does
//! the search for a key FFmpeg reads two frames under
//! ([`Uncarried::Id3v2KeyShared`]), which holds each frame against those
//! before it once. Their time grows by the square of a list's frames:
//! `Writer::open` of a tag of distinct `TXXX` frames takes about 0.7 ms
//! for 256 of them, 2.6 ms for 512, 10 ms for 1,024 and 0.68 s for
//! 10,000 (a release build, the best of twenty runs — of five for
//! 10,000 — on an Apple M4 Pro) — which no tag made by hand comes near,
//! and which a caller that writes tags from input it does not trust
//! bounds by their count. Writing is linear: each
//! frame is counted in one walk, and a string yielded in many runs is
//! found, and its frame's encoding chosen, once.
//!
//! What is not judged: whether a frame's identifier belongs to the tag's
//! version (`TDRC` is 2.4's, `TYER` 2.3's — a muxer's key table decides).
//!
//! # What FFmpeg reads otherwise
//!
//! A tag within the rules is written as the format has it. Where FFmpeg's
//! reader makes another text of it, a stream opened with the tag says so
//! by name: a text frame whose first value is empty, which FFmpeg and
//! mutagen read as no frame
//! ([`Uncarried::Id3v2EmptyText`](crate::Uncarried::Id3v2EmptyText)); a
//! list, of which FFmpeg reads the first value
//! ([`Uncarried::Id3v2ValuesUnread`](crate::Uncarried::Id3v2ValuesUnread));
//! a genre that is a number, or opens with one, which FFmpeg reads as the
//! name of ID3v1's genre of that number — and may, of a number past C's
//! `int`
//! ([`Uncarried::Id3v2GenreRenamed`](crate::Uncarried::Id3v2GenreRenamed));
//! a frame it presents under a key that is another frame's — a `TXXX`
//! described `TIT2`, as `title`
//! ([`Uncarried::Id3v2KeyRenamed`](crate::Uncarried::Id3v2KeyRenamed));
//! two frames it files under one key of its metadata, and keeps one value
//! of, or both under the one key
//! ([`Uncarried::Id3v2KeyShared`](crate::Uncarried::Id3v2KeyShared)); a
//! version 2.4 chapter's text frame of 128 bytes or more, whose size it
//! reads as plain, or a list before another frame of the chapter, whose
//! values past the first it does not pass over, dropping or misreading the
//! chapter
//! ([`Uncarried::Id3v2ChapterMisread`](crate::Uncarried::Id3v2ChapterMisread));
//! and a version 2.3 tag unsynchronisation put a zero into (above), of
//! which it reads the frames before the first zero. Where FFmpeg takes
//! no text from the tag — of the tag's own frames, not its chapters' — it
//! reads the ID3v1 tag, and what it reads otherwise there is reported
//! too ([`Uncarried::Id3v1Misread`](crate::Uncarried::Id3v1Misread)).
//!
//! libmpg123 hands an application the tag's strings as written, but a
//! version 2.3 tag written with unsynchronisation, which it skips
//! ([`Uncarried::Id3v2Skipped`](crate::Uncarried::Id3v2Skipped)), and a
//! version 2.3 string that opens with U+FEFF or U+FFFE: written as the
//! format has it, behind the UTF-16 byte order mark, the character's
//! bytes are a byte order mark's too, and libmpg123 drops them
//! ([`Uncarried::Id3v2ByteOrderMark`](crate::Uncarried::Id3v2ByteOrderMark)).

use core::fmt;

use crate::report::{Report, Uncarried};

/// The version of an ID3v2 tag.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Id3v2Version {
  /// ID3v2.3: plain 32-bit frame sizes, ISO-8859-1 or UTF-16 text.
  ///
  /// Its unsynchronisation is of the whole tag, which FFmpeg's reader
  /// misreads wherever it put a zero into a frame
  /// ([`Id3v2::with_unsynchronisation`]). A string that opens with
  /// U+FEFF or U+FFFE libmpg123 takes that character of for a byte order
  /// mark, and hands over without it
  /// ([`Uncarried::Id3v2ByteOrderMark`](crate::Uncarried::Id3v2ByteOrderMark)).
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

/// A text frame: a `T***` frame's string, or its list of strings, or
/// `TXXX`'s description and value.
///
/// **A list is version 2.4's.** Version 2.4 holds a sequence of strings in
/// any text frame, a terminator between each two (ID3v2.4 §4.2): several
/// artists in one `TPE1`, and the pairs `TMCL` and `TIPL` are made of —
/// an instrument or a role, and who played it ([`TextFrame::list`]).
/// Version 2.3 holds one string a frame, and a list of more than one is
/// refused there by name ([`Id3v2Refusal::ValueCount`]); so is a `TMCL`
/// or `TIPL` of an odd count, in either version. **FFmpeg reads a list's
/// first value alone** (`read_ttag`, `libavformat/id3v2.c` 351–374 in
/// FFmpeg 9.0.1), and a stream opened with one reports it
/// ([`Uncarried::Id3v2ValuesUnread`](crate::Uncarried::Id3v2ValuesUnread));
/// mutagen and the `id3` crate read every value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextFrame<'a> {
  id: FrameId,
  description: Option<&'a str>,
  values: Values<'a>,
}

/// A text frame's value, or values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Values<'a> {
  One(&'a str),
  List(&'a [&'a str]),
}

impl<'a> TextFrame<'a> {
  /// The text frame `id` holding `text`.
  ///
  /// An empty `text` makes a frame of its encoding byte alone: the least
  /// the format lets a frame be (ID3v2.3 §3.3 and ID3v2.4 §4, "a frame
  /// must be at least 1 byte big, excluding the header"), and one that
  /// says nothing. ExifTool and the `id3` crate read an empty string back
  /// from it; FFmpeg and mutagen read no frame at all, and a stream
  /// opened with one reports it
  /// ([`Uncarried::Id3v2EmptyText`](crate::Uncarried::Id3v2EmptyText)).
  pub const fn new(id: FrameId, text: &'a str) -> Self {
    Self {
      id,
      description: None,
      values: Values::One(text),
    }
  }

  /// The text frame `id` holding the list `values`, in version 2.4: for
  /// `TMCL` and `TIPL` the pairs, each role before whom it names (see
  /// [the type](Self)).
  pub const fn list(id: FrameId, values: &'a [&'a str]) -> Self {
    Self {
      id,
      description: None,
      values: Values::List(values),
    }
  }

  /// A user-defined text frame, `TXXX`: `text` under `description`.
  pub const fn user(description: &'a str, text: &'a str) -> Self {
    Self {
      id: FrameId::TXXX,
      description: Some(description),
      values: Values::One(text),
    }
  }

  /// A user-defined text frame, `TXXX`, holding the list `values` under
  /// `description`, in version 2.4.
  pub const fn user_list(description: &'a str, values: &'a [&'a str]) -> Self {
    Self {
      id: FrameId::TXXX,
      description: Some(description),
      values: Values::List(values),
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

  /// The value, or the values of a list, in order.
  pub const fn values(&self) -> &[&'a str] {
    match &self.values {
      Values::One(text) => core::slice::from_ref(text),
      Values::List(values) => values,
    }
  }

  /// The frame's strings in the order they are written: a `TXXX`'s
  /// description, then each value.
  fn strings(&self) -> impl Iterator<Item = &'a str> + '_ {
    self
      .description
      .into_iter()
      .chain(self.values().iter().copied())
  }

  /// The frame's string `index`, as [`Self::strings`] orders them.
  fn string(&self, index: usize) -> Option<&'a str> {
    let index = match self.description {
      Some(description) if index == 0 => return Some(description),
      Some(_) => index - 1,
      None => index,
    };
    self.values().get(index).copied()
  }

  /// Whether `other` is a frame the format allows one of beside this: of
  /// its identifier, and for `TXXX` of its description.
  fn repeats(&self, other: &Self) -> bool {
    self.id == other.id && self.description == other.description
  }

  /// Whether the frame's values are pairs: `TMCL`'s and `TIPL`'s
  /// (ID3v2.4 §4.2.2).
  fn pairs(&self) -> bool {
    matches!(&self.id.0, b"TMCL" | b"TIPL")
  }
}

/// What an attached picture shows: `APIC`'s picture type.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PictureType {
  /// Other.
  #[default]
  Other = 0,
  /// A 32×32 PNG file icon: a picture that does not open with the header
  /// of a PNG of that size is refused ([`Id3v2Refusal::FileIcon`]). The
  /// header is all that is read, as of every picture the signature: one
  /// cut short after it is taken, and written as given.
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
/// yielded as they are; the MIME type the frame names is theirs
/// ([`Picture::mime_type`]), and not the caller's to state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Picture<'a> {
  kind: PictureType,
  description: &'a str,
  data: &'a [u8],
}

impl<'a> Picture<'a> {
  /// The picture `data`, of the type [`PictureType::Other`] and no
  /// description.
  pub const fn new(data: &'a [u8]) -> Self {
    Self {
      kind: PictureType::Other,
      description: "",
      data,
    }
  }

  /// The MIME type of the picture's bytes, by the signature they open
  /// with: one of the seven formats FFmpeg's ID3v2 writer writes and its
  /// reader presents (`ff_id3v2_mime_tags`, `libavformat/id3v2.c`
  /// 136–148 in FFmpeg 9.0.1) — JPEG, PNG, GIF, BMP, TIFF, WebP and
  /// JPEG XL. `None` of any other bytes, and of none: a tag of such a
  /// picture is refused ([`Id3v2Refusal::PictureFormat`]).
  pub const fn mime_type(&self) -> Option<&'static str> {
    Some(match self.data {
      [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
      [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', ..] => "image/png",
      [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => "image/gif",
      [b'B', b'M', ..] => "image/bmp",
      [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => "image/tiff",
      [
        b'R',
        b'I',
        b'F',
        b'F',
        _,
        _,
        _,
        _,
        b'W',
        b'E',
        b'B',
        b'P',
        ..,
      ] => "image/webp",
      // The bare codestream, and the box its file format opens with.
      [0xFF, 0x0A, ..]
      | [
        0,
        0,
        0,
        12,
        b'J',
        b'X',
        b'L',
        b' ',
        b'\r',
        b'\n',
        0x87,
        b'\n',
        ..,
      ] => "image/jxl",
      _ => return None,
    })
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

  /// Sets the description (consuming builder). The format asks for one of
  /// its own of every picture of a tag (ID3v2.3 §4.15, ID3v2.4 §4.14);
  /// pictures of different types are written without all the same, as
  /// FFmpeg writes them, and two of one type refused
  /// ([`Id3v2Refusal::Repeated`]).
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
  /// A string holding a NUL, which would end it early: a text or a
  /// description. A list's values are handed in apart
  /// ([`TextFrame::list`]).
  #[error("{at} holds a string with a NUL in it")]
  Nul {
    /// The frame.
    at: Place,
  },
  /// A string holding a line feed, which both versions forbid in a frame
  /// that does not allow one (ID3v2.3 §3.3, ID3v2.4 §4: "if nothing else
  /// is said, newline character is forbidden") — and no text frame or
  /// picture description says else.
  #[error("{at} holds a string with a newline in it")]
  Newline {
    /// The frame.
    at: Place,
  },
  /// A character past U+FFFF in a version 2.3 tag, whose Unicode strings
  /// are UCS-2 (ID3v2.3 §3.3), which has none: written as UTF-16, its
  /// surrogate pair is two characters no UCS-2 reader recovers it from.
  /// Write the tag in version 2.4, whose UTF-8 holds it and which both
  /// readers hand over as written ([`Id3v2::with_version`]): the default.
  #[error("{at} holds a character past U+FFFF, which version 2.3's UCS-2 does not")]
  Supplementary {
    /// The frame.
    at: Place,
  },
  /// A picture's description of more than the 64 characters version 2.3
  /// allows it (ID3v2.3 §4.15).
  #[error("picture {picture}'s description is {chars} characters, past version 2.3's 64")]
  DescriptionLen {
    /// The picture.
    picture: usize,
    /// The description's characters.
    chars: usize,
  },
  /// A text frame of a count of values it cannot hold: none; more than
  /// one in a version 2.3 tag, whose text frames hold one string
  /// (ID3v2.3 §4.2); or an odd count in a `TMCL` or `TIPL`, whose values
  /// are pairs (ID3v2.4 §4.2.2).
  #[error("{at} holds {values} values, a count it cannot hold")]
  ValueCount {
    /// The frame.
    at: Place,
    /// The values offered.
    values: usize,
  },
  /// A list of values whose last is empty: written, it ends in a
  /// terminator, which readers take for the list's end.
  #[error("{at} is a list whose last value is empty")]
  EmptyValue {
    /// The frame.
    at: Place,
  },
  /// A picture whose bytes open with the signature of no format FFmpeg
  /// reads an attached picture of ([`Picture::mime_type`]): FFmpeg skips a
  /// picture of any other MIME type, and drops one of no byte
  /// (`read_apic`, `libavformat/id3v2.c` 646–684 in FFmpeg 9.0.1), and its
  /// writer refuses both.
  #[error("picture {picture} is no JPEG, PNG, GIF, BMP, TIFF, WebP or JPEG XL")]
  PictureFormat {
    /// The picture.
    picture: usize,
  },
  /// A picture of the type [`PictureType::FileIcon`] that does not open as
  /// a 32×32 PNG: the type is "32x32 pixels 'file icon' (PNG only)" (ID3v2.3
  /// §4.15, ID3v2.4 §4.14), and readers name it so whatever it holds —
  /// FFmpeg presents a 16×16 picture of it as `32x32 pixels 'file icon'`.
  /// Judged by the PNG's signature and its first chunk, an `IHDR` of
  /// width and height 32 ([`PictureType::FileIcon`]), and not by whether
  /// the PNG is whole or decodes; [`PictureType::OtherFileIcon`] holds any
  /// other icon.
  #[error("picture {picture} is a 32x32 file icon, and does not open with a 32x32 PNG's header")]
  FileIcon {
    /// The picture.
    picture: usize,
  },
  /// A second text frame of one identifier, or a second `TXXX` of one
  /// description; a second picture of one type and one description, of
  /// which libmpg123 keeps the later, or a second of the file icons' two
  /// types ([`PictureType::FileIcon`], [`PictureType::OtherFileIcon`]):
  /// the format allows one (ID3v2.3 §4.2 and §4.15, ID3v2.4 §4.2 and
  /// §4.14).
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
  /// More pictures than the 999 FFmpeg reads beside the audio: each is a
  /// stream of its own, and past a thousand streams (`max_streams`,
  /// `libavformat/options_table.h`) FFmpeg 9.0.1 opens nothing of the
  /// file, audio and all.
  #[error("{pictures} pictures are past the 999 FFmpeg opens a file of")]
  PictureCount {
    /// The pictures offered.
    pictures: usize,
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
      flags: tag.header_flags(),
      at: Cursor::START,
      pending: None,
      altered: None,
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
    if self.pictures.len() > PICTURES_MAX {
      return Err(Id3v2Refusal::PictureCount {
        pictures: self.pictures.len(),
      });
    }
    judge_text(self.text, self.version, Place::Text)?;
    for (chapter, entry) in self.chapters.iter().enumerate() {
      if entry.end_ms < entry.start_ms {
        return Err(Id3v2Refusal::ChapterSpan { chapter });
      }
      judge_text(entry.text, self.version, |frame| Place::ChapterText {
        chapter,
        frame,
      })?;
    }
    for (picture, entry) in self.pictures.iter().enumerate() {
      let at = Place::Picture(picture);
      judge_string(entry.description, self.version, at)?;
      if self.version == Id3v2Version::V3 {
        let chars = entry.description.chars().count();
        if chars > 64 {
          return Err(Id3v2Refusal::DescriptionLen { picture, chars });
        }
      }
      if entry.mime_type().is_none() {
        return Err(Id3v2Refusal::PictureFormat { picture });
      }
      if entry.kind == PictureType::FileIcon && !opens_as_png_32(entry.data) {
        return Err(Id3v2Refusal::FileIcon { picture });
      }
      let icon = matches!(
        entry.kind,
        PictureType::FileIcon | PictureType::OtherFileIcon
      );
      if let Some(first) = self.pictures[..picture].iter().position(|other| {
        other.kind == entry.kind && (icon || other.description == entry.description)
      }) {
        return Err(Id3v2Refusal::Repeated {
          at,
          first: Place::Picture(first),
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

  /// Whether this is a version 2.3 tag written with unsynchronisation —
  /// the scheme puts a zero in somewhere, as [`Self::encode`] writes one
  /// it leaves as it was without — which mpg123 skips whole. Two more
  /// counts of the tag, made only of a version 2.3 tag that asks for the
  /// scheme.
  pub(crate) fn unsync_skipped(&self) -> bool {
    self.unsync_whole() && self.body_len() != self.with_unsynchronisation(false).body_len()
  }

  /// Whether this is a version 2.3 tag that unsynchronisation puts a zero
  /// into before its last frame's end: the tag FFmpeg's reader misreads
  /// (see [the module](self)). A zero after the last frame's last byte —
  /// where that byte is `0xFF`, before the padding or at the tag's end —
  /// FFmpeg takes for the padding it lies in, and reads the tag right.
  /// One more count of the tag, to its first zero, made only of a version
  /// 2.3 tag that asks for the scheme.
  pub(crate) fn unsync_misread(&self) -> bool {
    self.first_zero().is_some()
  }

  /// The top-level frame — its place among [`Self::item`]'s — a version
  /// 2.3 tag that asks for unsynchronisation has its first zero put into,
  /// or after whose last `0xFF` it falls: where FFmpeg's reading of the
  /// tag goes wrong ([`Self::unsync_misread`]). The frames before it
  /// FFmpeg reads right. One more count of the tag, to its first zero.
  fn first_zero(&self) -> Option<usize> {
    if !self.unsync_whole() {
      return None;
    }
    let mut unsync = Unsync::new();
    let mut at = Cursor::START;
    while let Some((run, zone, next)) = self.step(at) {
      if zone == Zone::Padding {
        break;
      }
      let len = run.len();
      if unsync.count(run) != len {
        return Some(next.item);
      }
      at = next;
    }
    None
  }

  /// Whether FFmpeg reads the chapter at `chapter` right, of a tag whose
  /// first zero falls in the item `zero` ([`Self::first_zero`]). Of a
  /// version 2.3 tag it misreads, the chapters before the first zero —
  /// none, as unsynchronisation puts zeros into each chapter's offsets,
  /// eight bytes of `0xFF`. The chapter the first zero falls in FFmpeg
  /// reads short by them (`read_chapter`, `libavformat/id3v2.c` 708–760 in
  /// FFmpeg 9.0.1): it presents it, titled with its element identifier
  /// unless a title frame lies whole before the cut, or drops it — a
  /// misread, which [`Uncarried::Id3v2Unsynchronised`] names. Of a version
  /// 2.4 tag, not one of a frame that leads it astray, which it drops or
  /// misreads ([`Uncarried::Id3v2ChapterMisread`]).
  fn reads_chapter(&self, zero: Option<usize>, chapter: usize) -> bool {
    // The chapters follow the text frames and the table of contents.
    let item = self.text.len() + 1 + chapter;
    zero.is_none_or(|zero| item < zero) && self.leads_astray(chapter).is_none()
  }

  /// The first text frame of the chapter at `chapter`, of a version 2.4
  /// tag, after which FFmpeg reads the chapter from the wrong place
  /// (`read_chapter`, `libavformat/id3v2.c` 731–747 in FFmpeg 9.0.1): one
  /// whose size it reads as more than it is, of 128 bytes or more
  /// ([`CHAPTER_FRAME_PLAIN`]); or a list before another frame, as it
  /// reads the list's first value and goes on from there, where in the tag
  /// it goes to the next frame (`id3v2_parse`'s `avio_seek`, 1096).
  fn leads_astray(&self, chapter: usize) -> Option<usize> {
    if self.version != Id3v2Version::V4 {
      return None;
    }
    let frames = self.chapters[chapter].text;
    frames.iter().enumerate().position(|(index, frame)| {
      text_len(frame, self.version) >= CHAPTER_FRAME_PLAIN
        || (frame.values().len() > 1 && index + 1 < frames.len())
    })
  }

  /// What FFmpeg reads otherwise than it is written, added to `report`:
  /// a text frame of an empty first value, a list, a genre of a number, a
  /// frame read under another's key, one read under a key that is not its
  /// own, a version 2.4 chapter's frame it loses its place after, a chapter
  /// of no title, a picture's description that ends in a space — each kind at
  /// its first frame, of the tag's and then its chapters', as FFmpeg reads
  /// a chapter's frames as it reads the tag's (`read_ttag`,
  /// `libavformat/id3v2.c` 338–375 in FFmpeg 9.0.1). And what libmpg123
  /// hands over otherwise: a version 2.3 string opening with a character it
  /// takes for a byte order mark ([`Self::byte_order_mark`]).
  ///
  /// A line names a place FFmpeg hands back, changed. Of a frame it hands
  /// nothing back of, what it would have made of it is said by no line of
  /// its own: not of a chapter FFmpeg drops or misreads, nor of what
  /// follows a version 2.3 tag's first zero ([`Self::reads_chapter`]),
  /// which the lines of those name; nor of a frame whose key a frame before
  /// it holds ([`filed_before`]), which [`Uncarried::Id3v2KeyShared`] names.
  pub(crate) fn misread(&self, report: &mut Report) {
    let zero = self.first_zero();
    let text = &self.text[..zero.map_or(self.text.len(), |zero| zero.min(self.text.len()))];
    // The first place `find` answers of, in the frames FFmpeg hands back:
    // the tag's, then each chapter's.
    let first = |find: &dyn Fn(&[TextFrame<'_>], bool) -> Option<usize>| {
      find(text, true).map(Place::Text).or_else(|| {
        self
          .chapters
          .iter()
          .enumerate()
          .filter(|(chapter, _)| self.reads_chapter(zero, *chapter))
          .find_map(|(chapter, entry)| {
            find(entry.text, false).map(|frame| Place::ChapterText { chapter, frame })
          })
      })
    };
    let genre = |renamed: Renamed| {
      first(&|frames, _| {
        (0..frames.len()).find(|&index| {
          let value = frames[index].values().first().copied().unwrap_or("");
          frames[index].id == FrameId::TCON
            && genre_renamed(value) == Some(renamed)
            && filed(frames, index)
        })
      })
    };
    if let Some(at) = first(&|frames, _| {
      frames
        .iter()
        .position(|frame| frame.description.is_none() && !gives_entry(frame))
    }) {
      report.push(Uncarried::Id3v2EmptyText { at });
    }
    if let Some(at) = first(&|frames, _| {
      (0..frames.len())
        .find(|&index| frames[index].values().len() > 1 && filed_before(frames, index).is_none())
    }) {
      report.push(Uncarried::Id3v2ValuesUnread { at });
    }
    // One FFmpeg renames before one it may.
    if let Some(at) = genre(Renamed::Surely).or_else(|| genre(Renamed::Perhaps)) {
      report.push(Uncarried::Id3v2GenreRenamed { at });
    }
    let shared = shared_key(text, true)
      .map(|(at, first)| (Place::Text(at), Place::Text(first)))
      .or_else(|| {
        self
          .chapters
          .iter()
          .enumerate()
          .filter(|(chapter, _)| self.reads_chapter(zero, *chapter))
          .find_map(|(chapter, entry)| {
            shared_key(entry.text, false).map(|(at, first)| {
              (
                Place::ChapterText { chapter, frame: at },
                Place::ChapterText {
                  chapter,
                  frame: first,
                },
              )
            })
          })
      });
    if let Some((at, first)) = shared {
      report.push(Uncarried::Id3v2KeyShared { at, first });
    }
    if let Some(at) = first(&renamed_key) {
      report.push(Uncarried::Id3v2KeyRenamed { at });
    }
    let astray = (0..self.chapters.len()).find_map(|chapter| {
      self
        .leads_astray(chapter)
        .map(|frame| Place::ChapterText { chapter, frame })
    });
    if let Some(at) = astray {
      report.push(Uncarried::Id3v2ChapterMisread { at });
    }
    if let Some(chapter) = self.untitled_chapter(zero) {
      report.push(Uncarried::Id3v2ChapterUntitled { chapter });
    }
    if let Some(at) = self.byte_order_mark() {
      report.push(Uncarried::Id3v2ByteOrderMark { at });
    }
    // What libmpg123 hands over otherwise, of a tag it reads.
    if !self.unsync_skipped() {
      if let Some(at) = self
        .text
        .iter()
        .position(|frame| empty_values_dropped(frame, self.version))
      {
        report.push(Uncarried::Id3v2EmptyValuesDropped {
          at: Place::Text(at),
        });
      }
      if !self.chapters.is_empty() {
        report.push(Uncarried::Id3v2ChaptersUnread);
      }
    }
    // The pictures follow the text frames, and the table of contents and
    // the chapters it lists.
    let before = self.text.len()
      + match self.chapters.len() {
        0 => 0,
        chapters => 1 + chapters,
      };
    if let Some(picture) = (0..self.pictures.len()).find(|&picture| {
      self.pictures[picture].description.ends_with(' ')
        && zero.is_none_or(|zero| before + picture < zero)
    }) {
      report.push(Uncarried::Id3v2DescriptionTrimmed { picture });
    }
  }

  /// The first frame of a string libmpg123 hands over otherwise than
  /// written, as it takes the character the string opens with for a byte
  /// order mark: of a version 2.3 tag it reads ([`Self::unsync_skipped`]),
  /// a text frame of a value or a `TXXX` description that opens with
  /// U+FEFF or U+FFFE, or else a picture of such a description. Version
  /// 2.3 holds ISO-8859-1, which has neither character, and UTF-16 behind
  /// a byte order mark: the writer's is little-endian, `FF FE`, and the
  /// character after it is written `FF FE` or `FE FF`, a byte order mark's
  /// bytes again. libmpg123 skips each such pair a string opens with
  /// ([`mpg123_text`]), so hands over the string without the character,
  /// and every other string as written — but a `TXXX` or a picture it
  /// files under the description it hands over, in the place of one of
  /// that description before it, or giving way to one after it. It reads
  /// no chapter. Version 2.4 is written in UTF-8, which it hands over as
  /// written.
  fn byte_order_mark(&self) -> Option<Place> {
    if self.version != Id3v2Version::V3 || self.unsync_skipped() {
      return None;
    }
    let marked = |string: &str| string.starts_with(['\u{FEFF}', '\u{FFFE}']);
    self
      .text
      .iter()
      .position(|frame| frame.strings().any(marked))
      .map(Place::Text)
      .or_else(|| {
        self
          .pictures
          .iter()
          .position(|picture| marked(picture.description))
          .map(Place::Picture)
      })
  }

  /// The first chapter FFmpeg titles with its element identifier, of
  /// those it reads right ([`Self::reads_chapter`]): of no frame it files
  /// under `title` — a `TIT2` of a first value, a `TXXX` of the description
  /// `title` or `TIT2`, case aside (`avpriv_new_chapter`, `av_dict_copy`,
  /// `libavformat/id3v2.c` 1238–1243 in FFmpeg 9.0.1).
  fn untitled_chapter(&self, zero: Option<usize>) -> Option<usize> {
    self
      .chapters
      .iter()
      .enumerate()
      .find_map(|(chapter, entry)| {
        let titled = entry.text.iter().any(|frame| {
          gives_entry(frame)
            && presented_key(filed_key(frame), false).eq_ignore_ascii_case(b"title")
        });
        (self.reads_chapter(zero, chapter) && !titled).then_some(chapter)
      })
  }

  /// The replay gain FFmpeg and mpg123 take from the tag's `TXXX` frames
  /// in place of the Xing frame's.
  pub(crate) fn replay_gain(&self) -> TagGain {
    TagGain {
      ffmpeg: self.ffmpeg_takes_gain(),
      mpg123: self.mpg123_takes_gain(),
    }
  }

  /// Whether FFmpeg takes a replay gain from the tag: whether it files a
  /// `TXXX` of a key of [`GAIN_KEYS`] — the first of each, as it files no
  /// frame of a key it filed one of (`read_ttag`'s
  /// `AV_DICT_DONT_OVERWRITE`, `libavformat/id3v2.c` 374 in FFmpeg 9.0.1)
  /// — of a value it reads ([`GainText`]; `ff_replaygain_export_raw`,
  /// `libavformat/replaygain.c` 75). Of a version 2.3 tag it misreads,
  /// the frames it reads, as it reads them ([`Self::misread_walk`]).
  fn ffmpeg_takes_gain(&self) -> bool {
    let mut filed = GainFiled::default();
    if self.unsync_misread() {
      self.misread_walk(|tag, mut content| {
        let key = tag.split(|&byte| byte == 0).next().unwrap_or(&[]);
        if !(key == b"TXXX" || key == b"TXX") || content.left < 1 {
          return false;
        }
        let encoding = content.read();
        let mut key = GainKey::new();
        if content.string(encoding, |char| key.push(char)).is_none() {
          return false;
        }
        let Some(kind) = key.kind() else {
          return false;
        };
        let mut value = GainText::new();
        if content.string(encoding, |char| value.push(char)).is_some() {
          filed.file(kind, value.read());
        }
        filed.whole()
      });
    } else {
      for frame in self.text {
        let Some(description) = frame.description else {
          continue;
        };
        let mut key = GainKey::new();
        description.chars().for_each(|char| key.push(char as u32));
        if let Some(kind) = key.kind() {
          let mut value = GainText::new();
          let first = frame.values().first().copied().unwrap_or("");
          first.chars().for_each(|char| value.push(char as u32));
          filed.file(kind, value.read());
        }
      }
    }
    filed.takes()
  }

  /// Of the track and the album, whether mpg123 takes a replay gain or
  /// peak from the tag: a `TXXX` of the description `REPLAYGAIN_TRACK_GAIN`
  /// or `REPLAYGAIN_TRACK_PEAK` — of the album, `ALBUM` — case aside, of a
  /// value not empty (`process_extra`, `src/libmpg123/id3.c` 750–801 in
  /// mpg123 1.34.1): of a list, of a value not empty, as mpg123 reads past
  /// the empty ones a list opens with (`INT123_id3_to_utf8`, 395–408).
  /// The description and the value as libmpg123 converts them
  /// ([`mpg123_text`]): of version 2.3's UTF-16, without the characters
  /// it takes for byte order marks ([`Self::byte_order_mark`]). None of a
  /// tag mpg123 skips ([`Self::unsync_skipped`]).
  fn mpg123_takes_gain(&self) -> [bool; 2] {
    if self.unsync_skipped() {
      return [false; 2];
    }
    [
      ["REPLAYGAIN_TRACK_GAIN", "REPLAYGAIN_TRACK_PEAK"],
      ["REPLAYGAIN_ALBUM_GAIN", "REPLAYGAIN_ALBUM_PEAK"],
    ]
    .map(|keys| {
      self.text.iter().any(|frame| {
        let utf16 = Encoding::of(self.version, frame.strings()) == Encoding::Utf16;
        frame.description.is_some_and(|description| {
          keys
            .iter()
            .any(|key| mpg123_names(mpg123_text(description, utf16), key))
        }) && frame
          .values()
          .iter()
          .any(|value| mpg123_text(value, utf16).next().is_some())
      })
    })
  }

  /// Whether FFmpeg takes any text from the tag — so that it does not
  /// read the ID3v1 tag (`mp3_read_header`, `libavformat/mp3dec.c`
  /// 401–402 in FFmpeg 9.0.1): from a tag it reads right, a `TXXX`, or a
  /// frame of a first value; from a version 2.3 tag it misreads, what
  /// [`Self::misread_gives_text`] finds.
  pub(crate) fn gives_text(&self) -> bool {
    if self.unsync_misread() {
      return self.misread_gives_text();
    }
    self.text.iter().any(gives_entry)
  }

  /// Whether FFmpeg takes any text from a version 2.3 tag that
  /// unsynchronisation put a zero into before its last frame's end,
  /// reading it as `id3v2_parse` does (`libavformat/id3v2.c` 906–1101 in
  /// FFmpeg 9.0.1): each frame's header as its ten bytes lie in the file,
  /// its content as the count of bytes its size states, with a zero after
  /// each `0xFF` taken out of those alone. The frames before the first
  /// zero it reads right; the frame the first zero falls in it reads cut
  /// short, or from a header of the wrong size; and what follows from
  /// wherever that leaves it — mostly a size past the tag's, where it
  /// stops. A text frame (`read_ttag`, 338–375), a `USLT` (`read_uslt`,
  /// 377–420) or a `COMM` (`read_comment`, 425–462) gives text where its
  /// strings decode (`decode_str`, 249–331); a picture, a chapter or a
  /// `PRIV` does not, for FFmpeg files a `PRIV` among the metadata only
  /// after it has read the ID3v1 tag or not (`avformat_open_input`,
  /// `libavformat/demux.c` 322–342). A frame its flags call compressed
  /// FFmpeg inflates, and nothing here is deflated: taken to give no
  /// text — and FFmpeg as built with zlib, which it is wherever zlib is
  /// found. Linear in the tag's bytes, and allocates nothing.
  fn misread_gives_text(&self) -> bool {
    let mut gives = false;
    self.misread_walk(|tag, content| {
      gives = match tag {
        b"USLT" | b"COMM" => lyrics_give_text(content),
        [b'T', ..] => text_gives_text(tag, content),
        _ => false,
      };
      gives
    });
    gives
  }

  /// Walks a version 2.3 tag FFmpeg misreads as `id3v2_parse` reads it
  /// (see [`Self::misread_gives_text`]): each frame whose content it
  /// reads — a text frame, a `USLT`, `COMM`, `GEOB`, `APIC`, `CHAP` or
  /// `PRIV`, of neither flag that it is compressed or encrypted — handed
  /// to `visit`, its identifier and its content, until `visit` answers
  /// that it has seen enough. Linear in the tag's bytes, and allocates
  /// nothing.
  fn misread_walk(&self, mut visit: impl FnMut(&[u8; 4], Content<'_, '_>) -> bool) {
    let mut bytes = Written::new(self);
    // The tag's size, the bytes after its header as written.
    let mut len = self.body_len().min(i64::MAX as u64) as i64;
    while len >= 10 {
      if bytes.zeros_left() {
        // Headers of zeros: each of no size, read past to the end.
        return;
      }
      let mut header = [0u8; 10];
      for byte in &mut header {
        match bytes.next() {
          Some(next) => *byte = next,
          None => return,
        }
      }
      let tag = [header[0], header[1], header[2], header[3]];
      let size = u32::from_be_bytes([header[4], header[5], header[6], header[7]]);
      let flags = u16::from_be_bytes([header[8], header[9]]);
      if size > 1 << 28 {
        return;
      }
      len -= 10 + size as i64;
      if len < 0 {
        return;
      }
      if size == 0 {
        continue;
      }
      let mut window = size as u64;
      // A data length indicator, version 2.4's flag, which FFmpeg reads
      // in version 2.3 too.
      if flags & 0x0001 != 0 {
        if size < 4 {
          return;
        }
        bytes.pass(4);
        window -= 4;
      }
      let encrypted = flags & 0x0004 != 0;
      let compressed = flags & 0x0008 != 0;
      let read = !encrypted
        && (tag[0] == b'T'
          || matches!(
            &tag,
            b"USLT" | b"COMM" | b"GEOB" | b"APIC" | b"CHAP" | b"PRIV"
          ));
      if read && !compressed {
        if visit(&tag, Content::new(bytes.clone(), window)) {
          return;
        }
      } else if !read && !encrypted && tag[0] == 0 {
        // Taken for the padding.
        return;
      }
      bytes.pass(window);
    }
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
        let encoding = Encoding::of(self.version, core::iter::once(picture.description));
        match at.part {
          0 => Some((
            Run::Made(self.frame_header(entry, FrameId(*b"APIC"))),
            Zone::Header,
          )),
          1 => Some((Run::Made(Made::new().put(&[encoding as u8])), Zone::Content)),
          // Of a format, by the judgment.
          2 => Some((
            Run::Raw(picture.mime_type().unwrap_or("").as_bytes()),
            Zone::Content,
          )),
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
  /// and its flags — and in version 2.4, where unsynchronisation altered
  /// the frame, the data length indicator after them.
  fn frame_header(&self, entry: Item<'a>, id: FrameId) -> Made {
    let (plain, written) = self.content_len(entry);
    let header = Made::new().put(&id.0);
    if written != plain {
      header
        .put(&self.size(written.saturating_add(4)))
        // Unsynchronised, with a data length indicator.
        .put(&[0x00, 0x03])
        .put(&synchsafe(plain))
    } else {
      header.put(&self.size(plain)).put(&[0, 0])
    }
  }

  /// Whether version 2.4's unsynchronisation alters the top-level frame
  /// `entry`: puts a zero into its content, or after it. Only such a
  /// frame is marked, and its content written so: the format says the
  /// flag "SHOULD NOT be set" on a frame the scheme leaves as it was
  /// (ID3v2.4 structure §6.1).
  fn altered(&self, entry: Item<'a>) -> bool {
    if !self.unsync_by_frame() || matches!(entry, Item::Padding) {
      return false;
    }
    let (plain, written) = self.content_len(entry);
    written != plain
  }

  /// The tag header's flags: `0x80` where unsynchronisation is applied to
  /// every frame — in version 2.3 the tag as one unit, which the scheme
  /// has altered, or `encode` would have written it without; in 2.4
  /// where it altered every top-level frame (ID3v2.4 structure §3.1).
  fn header_flags(&self) -> u8 {
    let every = match self.version {
      Id3v2Version::V3 => self.unsynchronisation,
      Id3v2Version::V4 => {
        let mut item = 0;
        let mut every = self.unsynchronisation;
        while let Some(entry) = self.item(item) {
          every &= matches!(entry, Item::Padding) || self.altered(entry);
          item += 1;
        }
        every
      }
    };
    if every { 0x80 } else { 0 }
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
          let (plain, written) = self.content_len(entry);
          let indicator = if written != plain { 4 } else { 0 };
          written.saturating_add(10 + indicator)
        }
      });
      item += 1;
    }
    total
  }
}

/// The rules of a list of text frames: each identifier well formed and a
/// text frame's, a count of values the frame holds, no string the version
/// cannot hold, no frame the format allows one of twice.
fn judge_text(
  frames: &[TextFrame<'_>],
  version: Id3v2Version,
  place: impl Fn(usize) -> Place,
) -> Result<(), Id3v2Refusal> {
  for (index, frame) in frames.iter().enumerate() {
    let at = place(index);
    if !frame.id.is_well_formed() {
      return Err(Id3v2Refusal::FrameId { at });
    }
    let user = frame.id == FrameId::TXXX;
    if frame.id.0[0] != b'T' || user != frame.description.is_some() {
      return Err(Id3v2Refusal::NotText { at });
    }
    let values = frame.values();
    if values.is_empty()
      || (version == Id3v2Version::V3 && values.len() > 1)
      || (frame.pairs() && values.len() % 2 == 1)
    {
      return Err(Id3v2Refusal::ValueCount {
        at,
        values: values.len(),
      });
    }
    if values.len() > 1 && values.last().is_some_and(|value| value.is_empty()) {
      return Err(Id3v2Refusal::EmptyValue { at });
    }
    for string in frame.strings() {
      judge_string(string, version, at)?;
    }
    if let Some(first) = frames[..index]
      .iter()
      .position(|other| frame.repeats(other))
    {
      return Err(Id3v2Refusal::Repeated {
        at,
        first: place(first),
      });
    }
  }
  Ok(())
}

/// The rules of one string: no NUL, which would end it early; no line
/// feed, which neither version allows where a frame does not say so; and
/// in version 2.3 no character past UCS-2's.
fn judge_string(string: &str, version: Id3v2Version, at: Place) -> Result<(), Id3v2Refusal> {
  if string.contains('\0') {
    return Err(Id3v2Refusal::Nul { at });
  }
  if string.contains('\n') {
    return Err(Id3v2Refusal::Newline { at });
  }
  if version == Id3v2Version::V3 && string.chars().any(|char| char > '\u{FFFF}') {
    return Err(Id3v2Refusal::Supplementary { at });
  }
  Ok(())
}

/// The most pictures FFmpeg opens a file of: a thousand streams
/// (`max_streams`), the audio's among them
/// ([`Id3v2Refusal::PictureCount`]).
const PICTURES_MAX: usize = 999;

/// Whether `data` opens as a PNG of 32×32 pixels: its eight-byte
/// signature, then its first chunk, the `IHDR` of thirteen bytes, whose
/// width and height are 32 (ISO/IEC 15948 5.2, 11.2.2) — the size the file
/// icon is (ID3v2.4 §4.14). Nothing past those 24 bytes is asked for.
fn opens_as_png_32(data: &[u8]) -> bool {
  const OPENING: [u8; 16] = *b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR";
  const SIZE: [u8; 8] = [0, 0, 0, 32, 0, 0, 0, 32];
  data.get(..16) == Some(&OPENING[..]) && data.get(16..24) == Some(&SIZE[..])
}

/// Whether libmpg123 drops values of the text frame `frame`, of a tag of
/// `version`. A list — of a version 2.4 tag, which writes it in UTF-8,
/// its values parted by a zero — that opens with an empty value and
/// holds a byte after it: libmpg123 drops the zeros a string's bytes open
/// with while more than one is left (`INT123_id3_to_utf8`,
/// `src/libmpg123/id3.c` 399–405 in mpg123 1.34.1), the value's of a
/// `TXXX` as of any text frame. And a `TXXX` of one empty value, of an
/// encoding that writes it as no byte — UTF-8, ISO-8859-1; not UTF-16,
/// which writes its byte order mark — so the frame ends at its
/// description's terminator: libmpg123 finds no value after the
/// description (`next_text`, 418–451, of a string that ends where the
/// frame does) and drops the frame, its description with it
/// (`process_extra`, 723–729). Of any other text frame it hands an empty
/// value over (`process_text`).
fn empty_values_dropped(frame: &TextFrame<'_>, version: Id3v2Version) -> bool {
  match frame.values() {
    [""] => frame.id == FrameId::TXXX && Encoding::of(version, frame.strings()) != Encoding::Utf16,
    ["", rest @ ..] => {
      // The bytes after the first value: a zero before each.
      let after = rest
        .iter()
        .fold(0usize, |len, value| len.saturating_add(1 + value.len()));
      after > 1
    }
    _ => false,
  }
}

/// ID3v1's last genre in FFmpeg's list (`ID3v1_GENRE_MAX`,
/// `libavformat/id3v1.h` in FFmpeg 9.0.1).
const GENRE_MAX: u64 = 191;

/// Whether FFmpeg hands a genre over as the name of a number it opens
/// with ([`genre_renamed`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Renamed {
  /// It does.
  Surely,
  /// It may: the number is past C's `int`.
  Perhaps,
}

/// Whether FFmpeg reads the genre `value` otherwise than written: as the
/// name of ID3v1's genre of a number it opens with — `sscanf(dst,
/// "(%d)")`, else `sscanf(dst, "%d")`, of at most [`GENRE_MAX`]
/// (`read_ttag`, `libavformat/id3v2.c` 356–360 in FFmpeg 9.0.1) — the
/// number alone as any text that opens with it. And perhaps, wherever the
/// number is past C's `int`, which `%d` converts to: C leaves that
/// conversion undefined, so the genre FFmpeg presents is the platform's to
/// make — FFmpeg on macOS presents `Rock`, index 17, of `4294967313foo`, of
/// `-4294967279tail` and of `(4294967313)` alike, and `4294967500` and
/// twenty-five nines as they are written.
fn genre_renamed(value: &str) -> Option<Renamed> {
  /// What `%d` reads: white space, a sign, and one digit or more — the
  /// number as FFmpeg's `unsigned` holds it, one below zero past every
  /// genre; `None` within, where it is past `int`; `None` without, where
  /// there is no number.
  fn number(bytes: &[u8]) -> Option<Option<u64>> {
    let mut at = bytes
      .iter()
      .position(|byte| !matches!(byte, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r'))?;
    let negative = bytes[at] == b'-';
    if matches!(bytes[at], b'+' | b'-') {
      at += 1;
    }
    let digits = bytes[at..]
      .iter()
      .take_while(|byte| byte.is_ascii_digit())
      .count();
    if digits == 0 {
      return None;
    }
    let magnitude = bytes[at..at + digits].iter().fold(0u64, |sum, digit| {
      sum.saturating_mul(10).saturating_add((digit - b'0') as u64)
    });
    // `int`'s range: to 2³¹ − 1, and below zero to −2³¹.
    let limit = if negative { 1 << 31 } else { (1 << 31) - 1 };
    if magnitude > limit {
      return Some(None);
    }
    Some(Some(if negative && magnitude > 0 {
      u64::MAX
    } else {
      magnitude
    }))
  }
  let bytes = value.as_bytes();
  let read = match bytes.split_first() {
    Some((b'(', rest)) => number(rest),
    _ => None,
  }
  .or_else(|| number(bytes));
  match read? {
    None => Some(Renamed::Perhaps),
    Some(number) if number <= GENRE_MAX => Some(Renamed::Surely),
    Some(_) => None,
  }
}

/// The keys FFmpeg takes a replay gain under from the metadata it read
/// (`ff_replaygain_export`, `libavformat/replaygain.c` 94–106 in FFmpeg
/// 9.0.1): of the track and of the album, matched with case ignored.
const GAIN_KEYS: [&[u8]; 2] = [b"REPLAYGAIN_TRACK_GAIN", b"REPLAYGAIN_ALBUM_GAIN"];

/// The replay gain FFmpeg and mpg123 take from an ID3v2 tag's `TXXX`
/// frames in place of the Xing frame's
/// ([`Uncarried::ReplayGainOverridden`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TagGain {
  /// Whether FFmpeg takes one: it then takes the Xing frame's gains and
  /// peak, all, from the tag.
  pub(crate) ffmpeg: bool,
  /// Of the track and the album, whether mpg123 takes a gain or a peak:
  /// it then takes the Xing frame's gain of that kind from the tag.
  pub(crate) mpg123: [bool; 2],
}

/// A key read a character at a time, held against each of
/// [`GAIN_KEYS`]: a character past ASCII matches none, as FFmpeg's match
/// folds the case of ASCII alone (`av_strcasecmp`).
struct GainKey {
  len: usize,
  alike: [bool; 2],
}

impl GainKey {
  const fn new() -> Self {
    Self {
      len: 0,
      alike: [true; 2],
    }
  }

  fn push(&mut self, char: u32) {
    for (alike, key) in self.alike.iter_mut().zip(GAIN_KEYS) {
      *alike = *alike
        && key.get(self.len).is_some_and(|&byte| {
          u8::try_from(char).is_ok_and(|char| char.eq_ignore_ascii_case(&byte))
        });
    }
    self.len = self.len.saturating_add(1);
  }

  /// The key of [`GAIN_KEYS`] read, by its place.
  fn kind(&self) -> Option<usize> {
    let kind = self.alike.iter().position(|&alike| alike)?;
    (self.len == GAIN_KEYS[kind].len()).then_some(kind)
  }
}

/// What FFmpeg filed under each of [`GAIN_KEYS`]: nothing, or a value,
/// and whether it reads that value.
#[derive(Default)]
struct GainFiled([Option<bool>; 2]);

impl GainFiled {
  /// A value under the key `kind`, kept where none was filed before.
  fn file(&mut self, kind: usize, read: bool) {
    self.0[kind].get_or_insert(read);
  }

  /// Whether a value is filed under each key: nothing after changes it.
  fn whole(&self) -> bool {
    self.0.iter().all(Option::is_some)
  }

  /// Whether FFmpeg takes a gain of what was filed.
  fn takes(&self) -> bool {
    self.0.contains(&Some(true))
  }
}

/// A gain's text, read a character at a time as FFmpeg's `parse_value`
/// reads it (`libavformat/replaygain.c` 38–66 in FFmpeg 9.0.1): spaces
/// and tabs skipped; a whole number `strtol` reads in base 0 — more
/// white space, a sign, then `0x` and hexadecimal, `0` and octal, or
/// decimal, saturated at a `long`'s 64 bits, and kept in an `int` of 32;
/// then, after a `.`, up to five digits of a fraction. FFmpeg reads it as
/// no gain where the whole number is past 21474, or is 21474 and the
/// fraction past .83647: past an `int32_t` of 10⁻⁵ dB. Text of no number
/// reads as 0 dB.
struct GainText {
  state: GainState,
  /// The first character after the spaces and tabs: where `strtol` reads
  /// no number, the fraction is read only after a `.` there.
  first: Option<u32>,
  negative: bool,
  /// The whole number's magnitude, saturated.
  whole: u64,
  base: u64,
  /// The fraction, in 10⁻⁵, and the weight of its next digit.
  fraction: u32,
  scale: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GainState {
  /// Spaces and tabs, `strspn`'s.
  Lead,
  /// `strtol`'s white space.
  Space,
  /// After the sign, before a digit.
  Signed,
  /// After a leading `0`: octal, or `0x`.
  Zero,
  /// After `0x`, before a hexadecimal digit.
  ZeroX,
  Digits,
  Fraction,
  Done,
}

impl GainText {
  const fn new() -> Self {
    Self {
      state: GainState::Lead,
      first: None,
      negative: false,
      whole: 0,
      base: 10,
      fraction: 0,
      scale: 10_000,
    }
  }

  fn push(&mut self, char: u32) {
    // Past ASCII, a character is no digit, sign or space of C's.
    let byte = u8::try_from(char).ok().filter(u8::is_ascii).unwrap_or(0x80);
    loop {
      match self.state {
        GainState::Lead => {
          if matches!(byte, b' ' | b'\t') {
            return;
          }
          self.first = Some(byte as u32);
          self.state = GainState::Space;
        }
        GainState::Space => {
          if matches!(byte, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r') {
            return;
          }
          self.state = GainState::Signed;
          if matches!(byte, b'+' | b'-') {
            self.negative = byte == b'-';
            return;
          }
        }
        GainState::Signed => {
          self.state = match byte {
            b'0' => GainState::Zero,
            b'1'..=b'9' => {
              self.whole = (byte - b'0') as u64;
              GainState::Digits
            }
            // No number: `strtol` leaves its end where it began.
            _ if self.first == Some(b'.' as u32) && byte == b'.' => GainState::Fraction,
            _ => GainState::Done,
          };
          return;
        }
        GainState::Zero => {
          self.state = match byte {
            b'x' | b'X' => GainState::ZeroX,
            b'0'..=b'7' => {
              self.base = 8;
              self.whole = (byte - b'0') as u64;
              GainState::Digits
            }
            b'.' => GainState::Fraction,
            _ => GainState::Done,
          };
          return;
        }
        GainState::ZeroX => {
          // `0x` of no hexadecimal digit after it reads as `0`, ended at
          // the `x`: no fraction after it.
          self.state = match (byte as char).to_digit(16) {
            Some(digit) => {
              self.base = 16;
              self.whole = digit as u64;
              GainState::Digits
            }
            None => GainState::Done,
          };
          return;
        }
        GainState::Digits => {
          match (byte as char).to_digit(self.base as u32) {
            Some(digit) => {
              self.whole = self
                .whole
                .saturating_mul(self.base)
                .saturating_add(digit as u64);
            }
            None if byte == b'.' => self.state = GainState::Fraction,
            None => self.state = GainState::Done,
          }
          return;
        }
        GainState::Fraction => {
          if byte.is_ascii_digit() && self.scale > 0 {
            self.fraction += self.scale * (byte - b'0') as u32;
            self.scale /= 10;
          } else {
            self.state = GainState::Done;
          }
          return;
        }
        GainState::Done => return,
      }
    }
  }

  /// Whether FFmpeg reads a gain of the text.
  fn read(&self) -> bool {
    // `strtol`'s `long`, saturated, then kept in an `int`.
    let long = if self.negative {
      if self.whole > 1 << 63 {
        i64::MIN
      } else {
        (self.whole as i64).wrapping_neg()
      }
    } else {
      i64::try_from(self.whole).unwrap_or(i64::MAX)
    };
    let int = long as i32;
    (int as i64).abs() <= (i32::MAX as i64 - self.fraction as i64) / 100_000
  }
}

/// The least content of a chapter's text frame whose synchsafe size
/// FFmpeg, taking it for 32 plain bits, reads as more than it is
/// (`read_chapter`, `libavformat/id3v2.c` 737–741 in FFmpeg 9.0.1).
const CHAPTER_FRAME_PLAIN: u64 = 128;

/// The code points libmpg123 hands an application of `string`, written
/// in UTF-16 behind the writer's little-endian byte order mark where
/// `utf16`, else as its own bytes — ISO-8859-1 within ASCII, or UTF-8 —
/// which it hands over as they are. Of UTF-16 (`convert_utf16bom`,
/// `src/libmpg123/id3.c` 1532–1615 in mpg123 1.34.1), as it converts the
/// text to UTF-8 unless the application asks for it plain
/// (`MPG123_PLAIN_ID3TEXT`), and always where it judges a replay gain:
/// - It takes every unit the string opens with that reads as a byte
///   order mark — U+FEFF, the writer's own `FF FE`, and U+FFFE, `FE FF` —
///   for one, the last setting the byte order (`check_bom`, 1508–1529).
/// - It reads the rest in that order: after U+FFFE, each unit's bytes
///   swapped.
/// - A lead surrogate and the trail after it make a character; a lead
///   surrogate of no trail ends the text, and a lone trail it hands over
///   as a code point of its own.
///
/// Allocates nothing.
fn mpg123_text(string: &str, utf16: bool) -> impl Iterator<Item = u32> + '_ {
  let mut units = string.encode_utf16().peekable();
  let mut swapped = false;
  while let Some(&unit) = units.peek().filter(|_| utf16) {
    match unit {
      0xFEFF => swapped = false,
      0xFFFE => swapped = true,
      _ => break,
    }
    units.next();
  }
  let mut units = units.map(move |unit| if swapped { unit.swap_bytes() } else { unit });
  core::iter::from_fn(move || {
    let unit = units.next()?;
    if unit & 0xFC00 != 0xD800 {
      return Some(u32::from(unit));
    }
    units
      .next()
      .filter(|trail| trail & 0xFC00 == 0xDC00)
      .map(|trail| 0x10000 + ((u32::from(unit) & 0x3FF) << 10) + (u32::from(trail) & 0x3FF))
  })
  .fuse()
}

/// Whether libmpg123 takes the description `description`, as
/// [`mpg123_text`] hands it over, for the key `key`: the same, ASCII's
/// case aside (`strcasecmp` of its UTF-8, `process_extra`,
/// `src/libmpg123/id3.c` 750–801 in mpg123 1.34.1). A character past
/// ASCII is bytes past it, which match no key's.
fn mpg123_names(mut description: impl Iterator<Item = u32>, key: &str) -> bool {
  key.bytes().all(|byte| {
    description
      .next()
      .is_some_and(|point| u8::try_from(point).is_ok_and(|point| point.eq_ignore_ascii_case(&byte)))
  }) && description.next().is_none()
}

/// Whether FFmpeg files the text frame `frame` among its metadata: a
/// `TXXX`, or a frame of a first value (`read_ttag`,
/// `libavformat/id3v2.c` 361–374 in FFmpeg 9.0.1).
fn gives_entry(frame: &TextFrame<'_>) -> bool {
  frame.description.is_some()
    || frame
      .values()
      .first()
      .is_some_and(|value| !value.is_empty())
}

/// The keys FFmpeg renames a frame's to: `ff_id3v2_34_metadata_conv`,
/// `id3v2_2_metadata_conv` — of the tag, not of a chapter — and
/// `ff_id3v2_4_metadata_conv` (`libavformat/id3v2.c` 48–91 in FFmpeg
/// 9.0.1), each matched with case ignored (`ff_metadata_conv`,
/// `libavformat/metadata.c` 26–55).
const RENAMED: [(&str, &str); 33] = [
  ("TALB", "album"),
  ("TCOM", "composer"),
  ("TCON", "genre"),
  ("TCOP", "copyright"),
  ("TENC", "encoded_by"),
  ("TIT2", "title"),
  ("TLAN", "language"),
  ("TPE1", "artist"),
  ("TPE2", "album_artist"),
  ("TPE3", "performer"),
  ("TPOS", "disc"),
  ("TPUB", "publisher"),
  ("TRCK", "track"),
  ("TSSE", "encoder"),
  ("USLT", "lyrics"),
  ("TCMP", "compilation"),
  ("TDRC", "date"),
  ("TDRL", "date"),
  ("TDEN", "creation_time"),
  ("TSOA", "album-sort"),
  ("TSOP", "artist-sort"),
  ("TSOT", "title-sort"),
  ("TSST", "disc_subtitle"),
  ("TIT1", "grouping"),
  // Version 2.2's, of the tag alone.
  ("TAL", "album"),
  ("TCO", "genre"),
  ("TCP", "compilation"),
  ("TT2", "title"),
  ("TEN", "encoded_by"),
  ("TP1", "artist"),
  ("TP2", "album_artist"),
  ("TP3", "performer"),
  ("TRK", "track"),
];

/// Where version 2.2's names start in [`RENAMED`].
const RENAMED_V22: usize = 24;

/// The key FFmpeg files `frame` under: a `TXXX`'s description, any other
/// frame's identifier (`read_ttag`, `libavformat/id3v2.c` 361–374 in
/// FFmpeg 9.0.1).
fn filed_key<'k>(frame: &'k TextFrame<'_>) -> &'k [u8] {
  match frame.description {
    Some(description) => description.as_bytes(),
    None => &frame.id.0,
  }
}

/// The key FFmpeg presents `key` under, once renamed — in the tag, by
/// version 2.2's names too.
fn presented_key(key: &[u8], tag: bool) -> &[u8] {
  // Every name FFmpeg renames is a frame's identifier, of three or four
  // bytes: a longer key, a `TXXX`'s description, is its own.
  if key.len() > 4 {
    return key;
  }
  let names = if tag {
    &RENAMED[..]
  } else {
    &RENAMED[..RENAMED_V22]
  };
  names
    .iter()
    .find(|(native, _)| native.as_bytes().eq_ignore_ascii_case(key))
    .map_or(key, |(_, generic)| generic.as_bytes())
}

/// What `merge_date` does with a frame (`libavformat/id3v2.c` 566–598 in
/// FFmpeg 9.0.1): the year it makes the date of, a day or time it adds
/// to it, one it drops.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Merged {
  Year,
  Part,
  Dropped(usize),
}

/// `merge_date`'s date of the frames `frames`, where it makes one: each
/// of the year, the day and the time, the frame of the first key of its
/// two FFmpeg finds — `TYER`, `TDAT`, `TIME` or version 2.2's `TYE`,
/// `TDA`, `TIM`, matched with case, of four digits — the day taken only
/// beside a year and the time only beside a day; and each frame of either
/// key, matched with case ignored, that is not the one taken, which it
/// drops. Only frames it files ([`filed`]).
fn merge_date(frames: &[TextFrame<'_>]) -> [Option<usize>; 3] {
  // The key first: whether a frame is filed takes a walk of the frames
  // before it, and few frames are of these keys.
  let find = |key: &[u8]| {
    (0..frames.len()).find(|&index| {
      filed_key(&frames[index]) == key
        && frames[index]
          .values()
          .first()
          .is_some_and(|value| value.len() == 4 && value.bytes().all(|byte| byte.is_ascii_digit()))
        && filed(frames, index)
    })
  };
  let year = find(b"TYER").or_else(|| find(b"TYE"));
  let day = year.and_then(|_| find(b"TDAT").or_else(|| find(b"TDA")));
  let time = day.and_then(|_| find(b"TIME").or_else(|| find(b"TIM")));
  [year, day, time]
}

/// The two keys of each of `merge_date`'s parts, in [`merge_date`]'s
/// order.
const DATE_KEYS: [[&[u8]; 2]; 3] = [[b"TYER", b"TYE"], [b"TDAT", b"TDA"], [b"TIME", b"TIM"]];

/// The frame before the one at `index` whose key FFmpeg files it under,
/// case ignored, and so drops it for (`read_ttag`'s
/// `AV_DICT_DONT_OVERWRITE`, `libavformat/id3v2.c` 342, 374 in FFmpeg
/// 9.0.1).
fn filed_before(frames: &[TextFrame<'_>], index: usize) -> Option<usize> {
  let key = filed_key(&frames[index]);
  (0..index).find(|&other| {
    gives_entry(&frames[other]) && filed_key(&frames[other]).eq_ignore_ascii_case(key)
  })
}

/// Whether FFmpeg files the frame at `index`: it gives an entry, and no
/// frame before it holds its key.
fn filed(frames: &[TextFrame<'_>], index: usize) -> bool {
  gives_entry(&frames[index]) && filed_before(frames, index).is_none()
}

/// The first frame of `frames` FFmpeg presents under a key that is not its
/// own, so that a reader of its API finds another frame's: a `TXXX` whose
/// description is a name FFmpeg renames, `TIT2` as `title`
/// ([`presented_key`]), or one it makes its date of in the tag, `TYER` of
/// four digits ([`merge_date`]); and the release time `TDRL`, which it
/// presents as `date`, the recording time's. Any other text frame's key is
/// the name FFmpeg gives that frame, and any other `TXXX`'s is its
/// description.
fn renamed_key(frames: &[TextFrame<'_>], tag: bool) -> Option<usize> {
  let date = if tag { merge_date(frames) } else { [None; 3] };
  (0..frames.len()).find(|&index| {
    let frame = &frames[index];
    let renamed = match frame.description {
      Some(description) => {
        presented_key(description.as_bytes(), tag) != description.as_bytes()
          || date.contains(&Some(index))
      }
      None => frame.id == FrameId(*b"TDRL"),
    };
    renamed && filed(frames, index)
  })
}

/// The first frame of `frames` FFmpeg reads under the key of an earlier
/// one, and that earlier frame: of a key a filed frame's is, case
/// ignored, which it drops (`read_ttag`'s `AV_DICT_DONT_OVERWRITE`,
/// `libavformat/id3v2.c` 342, 374 in FFmpeg 9.0.1); of a key one is
/// renamed to, where both are kept under it, or one where their values
/// are equal (`ff_metadata_conv`'s `AV_DICT_MULTIKEY | AV_DICT_DEDUP`,
/// `libavformat/metadata.c` 52); and in the tag — not a chapter —
/// `merge_date`'s, which drops a frame of a key it takes another of, and
/// overwrites a `date` with the date it makes. The year, day and time it
/// merges are the format's date, and not counted. Each frame held against
/// those before it: no set kept, nothing allocated, and the time the
/// square of the frames'.
fn shared_key(frames: &[TextFrame<'_>], tag: bool) -> Option<(usize, usize)> {
  let gives = |index: usize| gives_entry(&frames[index]);
  let date = if tag { merge_date(frames) } else { [None; 3] };
  let merged = |index: usize| -> Option<Merged> {
    if date[0] == Some(index) {
      return Some(Merged::Year);
    }
    if date[1] == Some(index) || date[2] == Some(index) {
      return Some(Merged::Part);
    }
    let key = filed_key(&frames[index]);
    // The date's keys are of three or four bytes.
    if key.len() > 4 {
      return None;
    }
    DATE_KEYS.iter().zip(date).find_map(|(keys, taken)| {
      let taken = taken?;
      keys
        .iter()
        .any(|other| other.eq_ignore_ascii_case(key))
        .then_some(Merged::Dropped(taken))
    })
  };
  let key = |index: usize| -> &[u8] {
    if merged(index) == Some(Merged::Year) {
      b"date"
    } else {
      presented_key(filed_key(&frames[index]), tag)
    }
  };
  // Each frame FFmpeg presents under a key of its own: filed, and neither
  // merged into the date nor dropped by it. Of the frames before the one
  // the walk below holds, each that gives an entry is filed — the walk
  // stops at the first that is not — so `gives` stands for `filed` there,
  // and no frame's walk is walked again.
  let presented_before = |other: usize| {
    gives(other) && !matches!(merged(other), Some(Merged::Part | Merged::Dropped(_)))
  };
  (0..frames.len()).find_map(|index| {
    if !gives(index) {
      return None;
    }
    if let Some(first) = filed_before(frames, index) {
      return Some((index, first));
    }
    // Filed.
    match merged(index) {
      Some(Merged::Dropped(taken)) => return Some((index.max(taken), index.min(taken))),
      Some(Merged::Part) => return None,
      Some(Merged::Year) | None => {}
    }
    let held = key(index);
    (0..index)
      .find(|&other| presented_before(other) && key(other).eq_ignore_ascii_case(held))
      .map(|first| (index, first))
  })
}

/// The bytes after a version 2.3 tag's header as they are written, the
/// zeros of unsynchronisation in them: each run's, and the zero after a
/// last `0xFF` ([`Unsync::finish`]). The state of a walk, which a reader
/// of a frame's content clones to read ahead.
#[derive(Clone)]
struct Written<'t, 'a> {
  tag: &'t Id3v2<'a>,
  next: Cursor,
  run: RunBytes<'a>,
  zone: Zone,
  unsync: Unsync,
  /// A byte after the zero put before it.
  held: Option<u8>,
  ended: bool,
}

/// A run's bytes not yet walked.
#[derive(Clone)]
enum RunBytes<'a> {
  Made(Made, usize),
  Raw(&'a [u8]),
  Utf16(core::str::EncodeUtf16<'a>, Option<u8>),
  Zeros(u64),
}

impl<'a> RunBytes<'a> {
  fn of(run: Run<'a>) -> Self {
    match run {
      Run::Made(made) => Self::Made(made, 0),
      Run::Raw(bytes) => Self::Raw(bytes),
      Run::Utf16(string) => Self::Utf16(string.encode_utf16(), None),
      Run::Zeros(count) => Self::Zeros(count),
    }
  }

  fn next(&mut self) -> Option<u8> {
    match self {
      Self::Made(made, at) => {
        let byte = made.as_slice().get(*at).copied()?;
        *at += 1;
        Some(byte)
      }
      Self::Raw(bytes) => {
        let (&byte, rest) = bytes.split_first()?;
        *bytes = rest;
        Some(byte)
      }
      Self::Utf16(units, high) => match high.take() {
        Some(byte) => Some(byte),
        None => {
          let [low, next] = units.next()?.to_le_bytes();
          *high = Some(next);
          Some(low)
        }
      },
      Self::Zeros(count) => {
        *count = count.checked_sub(1)?;
        Some(0)
      }
    }
  }
}

impl<'t, 'a> Written<'t, 'a> {
  fn new(tag: &'t Id3v2<'a>) -> Self {
    Self {
      tag,
      next: Cursor::START,
      run: RunBytes::Zeros(0),
      zone: Zone::Header,
      unsync: Unsync::new(),
      held: None,
      ended: false,
    }
  }

  /// Whether every byte left is a zero: the walk is in the padding, the
  /// tag's last part.
  fn zeros_left(&self) -> bool {
    self.zone == Zone::Padding
      && self.held.is_none_or(|byte| byte == 0)
      && matches!(self.run, RunBytes::Zeros(_))
  }

  /// Passes `count` bytes.
  fn pass(&mut self, count: u64) {
    for _ in 0..count {
      if self.next().is_none() {
        return;
      }
    }
  }
}

impl Iterator for Written<'_, '_> {
  type Item = u8;

  fn next(&mut self) -> Option<u8> {
    if let Some(byte) = self.held.take() {
      return Some(byte);
    }
    loop {
      if let Some(byte) = self.run.next() {
        let stuffed = self.unsync.stuffs(byte);
        self.unsync.after_ff = byte == 0xFF;
        if stuffed {
          self.held = Some(byte);
          return Some(0);
        }
        return Some(byte);
      }
      match self.tag.step(self.next) {
        Some((run, zone, next)) => {
          self.run = RunBytes::of(run);
          self.zone = zone;
          self.next = next;
        }
        None if !self.ended => {
          self.ended = true;
          if self.unsync.finish() == 1 {
            return Some(0);
          }
          return None;
        }
        None => return None,
      }
    }
  }
}

/// A frame's content as FFmpeg reads it from a version 2.3 tag
/// unsynchronisation altered: the count of bytes its size states, as they
/// lie, a zero after each `0xFF` among them taken out (`id3v2_parse`,
/// `libavformat/id3v2.c` 1002–1016 in FFmpeg 9.0.1); and how many bytes
/// are left of it, which `decode_str` counts down.
struct Content<'t, 'a> {
  bytes: Written<'t, 'a>,
  raw: u64,
  after_ff: bool,
  left: i64,
}

impl<'t, 'a> Content<'t, 'a> {
  fn new(bytes: Written<'t, 'a>, raw: u64) -> Self {
    let mut content = Self {
      bytes,
      raw,
      after_ff: false,
      left: 0,
    };
    let mut ahead = Self {
      bytes: content.bytes.clone(),
      ..content
    };
    let mut len = 0i64;
    while ahead.byte().is_some() {
      len += 1;
    }
    content.left = len;
    content
  }

  /// The next byte, without counting it down from `left`.
  fn byte(&mut self) -> Option<u8> {
    loop {
      self.raw = self.raw.checked_sub(1)?;
      let byte = self.bytes.next()?;
      if self.after_ff && byte == 0 {
        self.after_ff = false;
        continue;
      }
      self.after_ff = byte == 0xFF;
      return Some(byte);
    }
  }

  /// The next byte, counted down from `left`; zero past the content.
  fn read(&mut self) -> u8 {
    self.left -= 1;
    self.byte().unwrap_or(0)
  }

  /// `decode_str` (`libavformat/id3v2.c` 249–331 in FFmpeg 9.0.1): one
  /// string of the encoding `encoding`, each character it decodes to
  /// before its end handed to `visit` — a byte of ISO-8859-1 or UTF-8, a
  /// code point of UTF-16, so that a character past ASCII is past it
  /// either way. Whether it is not empty, or `None` where FFmpeg fails it.
  fn string(&mut self, encoding: u8, mut visit: impl FnMut(u32)) -> Option<bool> {
    if self.left == 0 {
      return Some(false);
    }
    match encoding {
      // ISO-8859-1 and UTF-8: to a NUL, or the content's end.
      0 | 3 => {
        let mut text = None;
        loop {
          let byte = self.read();
          text.get_or_insert(byte != 0);
          if byte != 0 {
            visit(byte as u32);
          }
          if self.left == 0 || byte == 0 {
            break;
          }
        }
        Some(text == Some(true))
      }
      1 | 2 => {
        let mut little = false;
        if encoding == 1 {
          if self.left < 2 {
            return None;
          }
          let mark = u16::from_be_bytes([self.read(), self.read()]);
          match mark {
            0xFFFE => little = true,
            0xFEFF => {}
            // An empty string without a byte order mark.
            0 => return Some(false),
            _ => return None,
          }
        }
        let unit = |content: &mut Self| -> u32 {
          content.left -= 2;
          if content.left < 0 {
            return 0;
          }
          let pair = [content.read_raw(), content.read_raw()];
          (if little {
            u16::from_le_bytes(pair)
          } else {
            u16::from_be_bytes(pair)
          }) as u32
        };
        let mut text = None;
        let mut char = 1u32;
        while self.left > 1 && char != 0 {
          char = unit(self);
          let high = char.wrapping_sub(0xD800);
          if high < 0x800 {
            let low = unit(self).wrapping_sub(0xDC00);
            if low > 0x3FF || high > 0x3FF {
              break;
            }
            char = low + (high << 10) + 0x10000;
          }
          text.get_or_insert(char != 0);
          if char != 0 {
            visit(char);
          }
        }
        if self.left < 0 {
          self.left += 2;
        }
        Some(text == Some(true))
      }
      // An encoding FFmpeg does not know: nothing read.
      _ => Some(false),
    }
  }

  /// The next byte, `left` counted by the caller.
  fn read_raw(&mut self) -> u8 {
    self.byte().unwrap_or(0)
  }
}

/// Whether FFmpeg files a text frame of the identifier `tag` and the
/// content `content` among its metadata (`read_ttag`,
/// `libavformat/id3v2.c` 338–375 in FFmpeg 9.0.1): a `TXXX` whose two
/// strings decode, any other frame whose string decodes and is not empty.
/// The identifier is a C string: ended by its first NUL.
fn text_gives_text(tag: &[u8; 4], mut content: Content<'_, '_>) -> bool {
  if content.left < 1 {
    return false;
  }
  let encoding = content.read();
  let Some(text) = content.string(encoding, |_| {}) else {
    return false;
  };
  let key = tag.split(|&byte| byte == 0).next().unwrap_or(&[]);
  if key == b"TXXX" || key == b"TXX" {
    return content.string(encoding, |_| {}).is_some();
  }
  text
}

/// Whether FFmpeg files a `USLT` or `COMM` of the content `content` among
/// its metadata (`read_uslt`, `libavformat/id3v2.c` 377–420, and
/// `read_comment`, 425–462, in FFmpeg 9.0.1): one of four bytes or more
/// whose two strings, after the encoding and the language, decode.
fn lyrics_give_text(mut content: Content<'_, '_>) -> bool {
  if content.left < 4 {
    return false;
  }
  let encoding = content.read();
  for _ in 0..3 {
    content.read();
  }
  content.string(encoding, |_| {}).is_some() && content.string(encoding, |_| {}).is_some()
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
/// its strings with a terminator between each two — after a `TXXX`'s
/// description, and between a list's values — and none after the frame's
/// last string, which ends where the frame does.
fn text_part<'a>(frame: &TextFrame<'a>, version: Id3v2Version, part: usize) -> Option<Run<'a>> {
  let encoding = Encoding::of(version, frame.strings());
  let Some(at) = part.checked_sub(1) else {
    return Some(Run::Made(
      Made::new().put(&[encoding as u8]).put(encoding.mark()),
    ));
  };
  match at % 2 {
    0 => frame.string(at / 2).map(|string| encoding.run(string)),
    // The next string opens with a byte order mark of its own.
    _ => frame
      .string(at / 2 + 1)
      .map(|_| Run::Made(Made::new().put(encoding.terminator()).put(encoding.mark()))),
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
  /// The encoding of a frame holding `strings`: UTF-8 in version 2.4,
  /// which reads none of them; in 2.3 ISO-8859-1 where all are ASCII,
  /// else UTF-16 (`id3v2_put_ttag`, `id3v2enc.c` 75–79).
  // The lifetime is named once, which `impl Trait` in argument position
  // does not yet allow to elide.
  #[allow(single_use_lifetimes)]
  fn of<'s>(version: Id3v2Version, mut strings: impl Iterator<Item = &'s str>) -> Self {
    match version {
      Id3v2Version::V4 => Self::Utf8,
      Id3v2Version::V3 if strings.all(str::is_ascii) => Self::Latin1,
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
  /// The tag header's flags.
  flags: u8,
  at: Cursor,
  /// The run at `at`, the zone it lies in and the place after it, where a
  /// run was begun and not finished: kept, so that a run yielded in many
  /// pieces is found once, and its frame's encoding chosen once.
  pending: Option<(Run<'a>, Zone, Cursor)>,
  /// Whether version 2.4's unsynchronisation alters a top-level frame,
  /// by the frame: kept for the frame being yielded.
  altered: Option<(usize, bool)>,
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
      flags: 0,
      at: Cursor::START,
      pending: None,
      altered: None,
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

  /// Whether the runs of `zone` in the top-level frame `item` are
  /// unsynchronised: every run of a version 2.3 tag that asks for it, and
  /// in version 2.4 the content of a frame the scheme alters.
  fn stuffed(&mut self, tag: &Id3v2<'a>, zone: Zone, item: usize) -> bool {
    if tag.unsync_whole() {
      return true;
    }
    if !tag.unsync_by_frame() || zone != Zone::Content {
      return false;
    }
    match self.altered {
      Some((known, altered)) if known == item => altered,
      _ => {
        let altered = tag.item(item).is_some_and(|entry| tag.altered(entry));
        self.altered = Some((item, altered));
        altered
      }
    }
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
      self.buffer[..3].copy_from_slice(b"ID3");
      self.buffer[3..6].copy_from_slice(&[tag.version.byte(), 0, self.flags]);
      self.buffer[6..10].copy_from_slice(&synchsafe(self.body));
      filled = 10;
    }
    loop {
      // The run begun and not finished, or the next one.
      let step = match self.pending.take() {
        Some(step) => Some(step),
        None => {
          #[cfg(test)]
          tests::STEPS.with(|steps| steps.set(steps.get() + 1));
          tag.step(self.at)
        }
      };
      let stuffed = match step {
        Some((_, zone, next)) => self.stuffed(&tag, zone, next.item),
        None => false,
      };
      if self.unit_open && !stuffed {
        // The unit's end: its last zero, where it ended on `0xFF`.
        if self.unsync.after_ff {
          if filled == Self::BUFFER {
            self.pending = step;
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
              self.pending = step;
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
        self.pending = step;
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
  use std::{cell::Cell, string::String, vec, vec::Vec};

  use proptest::prelude::*;

  use super::*;

  std::thread_local! {
    /// The runs a head has looked up on this thread ([`Id3v2::step`]).
    pub(super) static STEPS: Cell<u64> = const { Cell::new(0) };
  }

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
      let mut all: Vec<&str> = frame.description.into_iter().collect();
      all.extend_from_slice(frame.values());
      content[0] = strings(&mut content, &all);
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
    // Version 2.4 marks a frame only where the scheme altered it, and the
    // tag only where it altered every frame.
    let (mut frames, mut altered) = (0, 0);
    let mut frame = |out: &mut Vec<u8>, id: &[u8; 4], content: &[u8]| {
      out.extend_from_slice(id);
      let written = unsynchronise(content);
      frames += 1;
      if by_frame && written != content {
        altered += 1;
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
      content.extend_from_slice(picture.mime_type().unwrap().as_bytes());
      content.extend_from_slice(&[0, picture.kind as u8]);
      content[0] = strings(&mut content, &[picture.description]);
      content.extend_from_slice(picture.data);
      frame(&mut body, b"APIC", &content);
    }
    body.resize(body.len() + tag.padding as usize, 0);
    // Version 2.3 flags the tag only where a zero went in.
    let mut flagged = by_frame && altered == frames;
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
    let pictures = [Picture::new(b"BM\x03")
      .with_kind(PictureType::FrontCover)
      .with_description("c")];
    let tag = Id3v2::new().with_text(&text).with_pictures(&pictures);

    let mut v4 = Vec::new();
    v4.extend_from_slice(b"ID3\x04\x00\x00\x00\x00\x00\x41");
    v4.extend_from_slice(b"TIT2\x00\x00\x00\x03\x00\x00\x03ab");
    v4.extend_from_slice(b"TXXX\x00\x00\x00\x05\x00\x00\x03k\x00\xC3\xA9");
    v4.extend_from_slice(b"APIC\x00\x00\x00\x11\x00\x00\x03image/bmp\x00\x03c\x00BM\x03");
    v4.extend_from_slice(&[0; 10]);
    assert_eq!(v4.len(), 10 + 0x41);
    assert_eq!(collect(tag.encode().unwrap()), v4);

    let mut v3 = Vec::new();
    v3.extend_from_slice(b"ID3\x03\x00\x00\x00\x00\x00\x47");
    v3.extend_from_slice(b"TIT2\x00\x00\x00\x03\x00\x00\x00ab");
    v3.extend_from_slice(b"TXXX\x00\x00\x00\x0B\x00\x00\x01");
    v3.extend_from_slice(b"\xFF\xFEk\x00\x00\x00\xFF\xFE\xE9\x00");
    v3.extend_from_slice(b"APIC\x00\x00\x00\x11\x00\x00\x00image/bmp\x00\x03c\x00BM\x03");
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
    /// A frame's description, where it is a `TXXX`, and its values: one
    /// in version 2.3, a list of up to three in 2.4.
    text: Vec<(Option<String>, Vec<String>)>,
    /// A picture's description and bytes.
    pictures: Vec<(String, Vec<u8>)>,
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
      let values: Vec<Vec<&str>> = self
        .text
        .iter()
        .map(|(_, values)| values.iter().map(String::as_str).collect())
        .collect();
      let text: Vec<TextFrame<'_>> = self
        .text
        .iter()
        .enumerate()
        .map(
          |(index, (description, _))| match (description, &values[index][..]) {
            (Some(_), [text]) => TextFrame::user(&descriptions[index], text),
            (Some(_), list) => TextFrame::user_list(&descriptions[index], list),
            (None, [text]) => TextFrame::new(id(index), text),
            (None, list) => TextFrame::list(id(index), list),
          },
        )
        .collect();
      // Each picture's description its own: the format allows no two
      // the same.
      let picture_descriptions: Vec<String> = self
        .pictures
        .iter()
        .enumerate()
        .map(|(index, (description, _))| std::format!("{index}{description}"))
        .collect();
      let pictures: Vec<Picture<'_>> = self
        .pictures
        .iter()
        .enumerate()
        .map(|(index, (_, data))| {
          Picture::new(data)
            .with_description(&picture_descriptions[index])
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
        proptest::collection::vec(string(700 / scale), 1..4),
      ),
      0..6,
    );
    // A picture's bytes open with a format's signature.
    let data = (
      proptest::sample::select(&SIGNATURES[..]),
      bytes(2400 / scale),
    )
      .prop_map(|((signature, _), bytes)| [signature, &bytes].concat());
    let pictures = proptest::collection::vec((string(60 / scale), data), 0..3);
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
        |(v3, unsynchronisation, padding, mut text, mut pictures, mut chapters)| {
          // Version 2.3 holds one value a frame, and no character past
          // UCS-2's; a list's last value is not empty.
          let ucs2 = |string: &mut String| {
            if v3 {
              *string = string
                .chars()
                .map(|char| if char > '\u{FFFF}' { '\u{FFFD}' } else { char })
                .collect();
            }
          };
          for (description, values) in &mut text {
            if v3 {
              values.truncate(1);
            }
            if values.len() > 1 && values.last().is_some_and(String::is_empty) {
              values.last_mut().unwrap().push('x');
            }
            description.iter_mut().for_each(ucs2);
            values.iter_mut().for_each(ucs2);
          }
          for (description, _) in &mut pictures {
            ucs2(description);
          }
          for (_, _, texts) in &mut chapters {
            texts.iter_mut().for_each(ucs2);
          }
          Owned {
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
          }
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
        // The walk FFmpeg's reading of a version 2.3 tag is modelled on
        // is the tag as written.
        if tag.unsync_whole() {
          prop_assert!(Written::new(&tag).eq(streamed[10..].iter().copied()));
        }
        Ok(())
      })?;
    }

    /// **I3 — an unsynchronised tag holds no sync word, and reads back.**
    /// Nowhere in it does an `0xFF` stand before a byte of the top three
    /// bits, and it does not end on one, so no reader takes any of it for
    /// a frame; and with the zeros a reader takes out, it is the tag as it
    /// would be written plain — the whole body in version 2.3, each
    /// frame's content in 2.4, whose data length indicator is that
    /// content's length. Version 2.3 flags the tag where a zero went in,
    /// and where none did, it is the plain tag, byte for byte. Version 2.4
    /// marks a frame where a zero went into it, and writes any other as
    /// it is, unmarked (ID3v2.4 structure §6.1); and flags the tag where
    /// every frame is marked.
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
            // Frame by frame, both tags in step.
            let (mut at, mut plain_at) = (10, 10);
            let (mut frames, mut marked) = (0, 0);
            while at < written.len() && written[at] != 0 {
              let read = |bytes: &[u8]| {
                bytes.iter().fold(0usize, |len, &byte| (len << 7) | byte as usize)
              };
              let size = read(&written[at + 4..at + 8]);
              let plain_size = read(&plain[plain_at + 4..plain_at + 8]);
              let plain_content = &plain[plain_at + 10..plain_at + 10 + plain_size];
              prop_assert_eq!(&written[at..at + 4], &plain[plain_at..plain_at + 4]);
              frames += 1;
              if written[at + 8..at + 10] == [0x00, 0x03] {
                marked += 1;
                let stated = read(&written[at + 10..at + 14]);
                prop_assert_eq!(stated, plain_size);
                let content = &written[at + 14..at + 10 + size];
                prop_assert!(content != plain_content, "a frame left as it was is marked");
                prop_assert!(resynchronise(content) == plain_content);
              } else {
                prop_assert!(
                  written[at..at + 10 + size] == plain[plain_at..plain_at + 10 + plain_size],
                  "a frame unmarked is not the plain one"
                );
              }
              at += 10 + size;
              plain_at += 10 + plain_size;
            }
            prop_assert_eq!(written[5] == 0x80, marked == frames);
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
    /// buffer is lent where its frame is written as it is; a version 2.3
    /// tag the scheme alters, written through the buffer, lends nothing,
    /// and nor does a version 2.4 frame it alters — the frames marked so.
    #[test]
    fn i4_a_run_is_the_heads_buffer_or_the_callers_own_bytes(parts in owned()) {
      parts.with(|tag| {
        let within = |run: &[u8], lender: &[u8]| {
          let (run, lender) = (run.as_ptr_range(), lender.as_ptr_range());
          lender.start <= run.start && run.end <= lender.end
        };
        let strings = |frame: &TextFrame<'_>, run: &[u8]| {
          frame.values().iter().any(|value| within(run, value.as_bytes()))
            || frame.description.is_some_and(|description| within(run, description.as_bytes()))
        };
        let mut head = tag.encode().unwrap();
        // The runs lent of each picture's bytes.
        let mut lent = vec![0usize; tag.pictures.len()];
        let mut long = 0;
        while let Some(run) = head.next() {
          let picture = tag.pictures.iter().position(|picture| within(run, picture.data));
          let string = tag.text.iter().any(|frame| strings(frame, run))
            || tag.chapters.iter().flat_map(|chapter| chapter.text).any(|frame| strings(frame, run))
            || tag.pictures.iter().any(|picture| within(run, picture.description.as_bytes()));
          prop_assert!(run.len() <= Head::BUFFER || picture.is_some() || string);
          if let Some(picture) = picture {
            lent[picture] += 1;
          }
          long += (run.len() > Head::BUFFER) as usize;
        }
        // Whether each picture's frame is written altered: in version 2.3
        // the whole tag, flagged; in 2.4 the frames marked.
        let bytes = collect(tag.encode().unwrap());
        let flagged = bytes[5] == 0x80;
        if tag.version == Id3v2Version::V3 && flagged {
          prop_assert_eq!(long, 0);
          return Ok(());
        }
        let mut altered = Vec::new();
        let mut at = 10;
        while at < bytes.len() && bytes[at] != 0 {
          let size = match tag.version {
            Id3v2Version::V3 => u32::from_be_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize,
            Id3v2Version::V4 => bytes[at + 4..at + 8].iter().fold(0, |len, &byte| (len << 7) | byte as usize),
          };
          if &bytes[at..at + 4] == b"APIC" {
            altered.push(bytes[at + 8..at + 10] == [0x00, 0x03]);
          }
          at += 10 + size;
        }
        prop_assert_eq!(altered.len(), tag.pictures.len());
        for ((picture, altered), lent) in tag.pictures.iter().zip(altered).zip(lent) {
          if altered {
            prop_assert_eq!(lent, 0, "an altered frame's picture is lent");
          } else if picture.data.len() > Head::BUFFER {
            prop_assert_eq!(lent, 1, "a long picture written as it is is not lent whole");
          }
        }
        Ok(())
      })?;
    }
  }

  /// **I5 — a picture too long for the buffer is yielded as it is: one
  /// run, the caller's own slice.** Not copied, and not in pieces.
  #[test]
  fn i5_a_picture_is_yielded_as_the_callers_own_slice() {
    let mut data = vec![0xFFu8; 100_000];
    data[1] = 0xD8;
    let pictures = [Picture::new(&data).with_kind(PictureType::FrontCover)];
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

    let picture = |picture| refused(Id3v2::new().with_pictures(&[Picture::new(b"BM"), picture]));
    assert_eq!(
      picture(Picture::new(&[]).with_description("a\0")),
      Id3v2Refusal::Nul {
        at: Place::Picture(1)
      }
    );
    // A picture of no format; a file icon that opens as no 32×32 PNG.
    assert_eq!(
      picture(Picture::new(&[]).with_description("b")),
      Id3v2Refusal::PictureFormat { picture: 1 }
    );
    assert_eq!(
      picture(
        Picture::new(b"\x89PNG\r\n\x1a\n")
          .with_kind(PictureType::FileIcon)
          .with_description("b")
      ),
      Id3v2Refusal::FileIcon { picture: 1 }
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

    // The pictures FFmpeg opens a file of. Each is held against those
    // before it, which is slow under Miri.
    let descriptions: Vec<String> = (0..1000).map(|index| std::format!("{index}")).collect();
    let pictures: Vec<Picture<'_>> = descriptions
      .iter()
      .map(|description| Picture::new(b"BM").with_description(description))
      .collect();
    assert_eq!(
      Id3v2::new().with_pictures(&pictures).encode().unwrap_err(),
      Id3v2Refusal::PictureCount { pictures: 1000 }
    );
    if !cfg!(miri) {
      let tag = Id3v2::new().with_pictures(&pictures[..999]);
      assert!(collect(tag.encode().unwrap()) == reference(&tag));
    }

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

  /// **I9 — the format's rules on strings, lists and pictures are refused
  /// by name, and what they allow is taken.** A newline in any string of
  /// either version; a character past U+FFFF in version 2.3, at the edge
  /// U+FFFF taken and U+10000 refused, and taken in 2.4; a list of no
  /// value, of more than one in version 2.3, of an odd count in a `TMCL`
  /// or `TIPL`, or ending in an empty value — at top level and in a
  /// chapter. Two pictures of one type and one description, and two of one
  /// file icon type; but two front covers of their own descriptions, the
  /// two icon types once each, and two types of one description, taken. A
  /// version 2.3 picture description of 64 characters, taken, and of 65
  /// refused, which 2.4 takes.
  #[test]
  fn i9_the_formats_rules_on_strings_lists_and_pictures() {
    fn v3(tag: Id3v2<'_>) -> Id3v2<'_> {
      tag.with_version(Id3v2Version::V3)
    }
    let refused = |tag: Id3v2<'_>| tag.encode().map(|head| head.len()).unwrap_err();
    let taken = |tag: Id3v2<'_>| {
      let head = tag.encode().expect("a tag within the rules");
      assert!(collect(head) == reference(&tag));
    };
    let at = Place::Text(0);
    let one = |frame| [frame];

    // Newlines, in each string a frame holds.
    for version in [Id3v2Version::V3, Id3v2Version::V4] {
      let tag = Id3v2::new().with_version(version);
      for frame in [
        TextFrame::new(FrameId::TIT2, "a\nb"),
        TextFrame::user("a\n", "b"),
        TextFrame::user("a", "\n"),
      ] {
        assert_eq!(
          refused(tag.with_text(&one(frame))),
          Id3v2Refusal::Newline { at }
        );
      }
      let pictures = [Picture::new(&[]).with_description("a\nb")];
      assert_eq!(
        refused(tag.with_pictures(&pictures)),
        Id3v2Refusal::Newline {
          at: Place::Picture(0)
        }
      );
      // A carriage return is no newline the format names.
      taken(tag.with_text(&one(TextFrame::new(FrameId::TIT2, "a\rb"))));
    }

    // UCS-2's edge.
    taken(v3(Id3v2::new()).with_text(&one(TextFrame::new(FrameId::TIT2, "a\u{FFFF}"))));
    for frame in [
      TextFrame::new(FrameId::TIT2, "a\u{10000}"),
      TextFrame::user("\u{1F980}", "b"),
    ] {
      assert_eq!(
        refused(v3(Id3v2::new()).with_text(&one(frame))),
        Id3v2Refusal::Supplementary { at }
      );
      taken(Id3v2::new().with_text(&one(frame)));
    }
    let crab = [Picture::new(&[]).with_description("\u{1F980}")];
    assert_eq!(
      refused(v3(Id3v2::new()).with_pictures(&crab)),
      Id3v2Refusal::Supplementary {
        at: Place::Picture(0)
      }
    );

    // Lists.
    let none: [&str; 0] = [];
    let two = ["Alice", "Bob"];
    let three = ["piano", "Alice", "drums"];
    let pair = ["piano", "Alice"];
    let empty_last = ["Alice", ""];
    let empty_first = ["", "Alice"];
    for (frame, version, refusal) in [
      (
        TextFrame::list(FrameId::TPE1, &none),
        Id3v2Version::V4,
        Some(Id3v2Refusal::ValueCount { at, values: 0 }),
      ),
      (
        TextFrame::list(FrameId::TPE1, &two),
        Id3v2Version::V3,
        Some(Id3v2Refusal::ValueCount { at, values: 2 }),
      ),
      (
        TextFrame::user_list("k", &two),
        Id3v2Version::V3,
        Some(Id3v2Refusal::ValueCount { at, values: 2 }),
      ),
      (
        TextFrame::list(FrameId::new(*b"TMCL"), &three),
        Id3v2Version::V4,
        Some(Id3v2Refusal::ValueCount { at, values: 3 }),
      ),
      (
        TextFrame::new(FrameId::new(*b"TIPL"), "producer"),
        Id3v2Version::V4,
        Some(Id3v2Refusal::ValueCount { at, values: 1 }),
      ),
      (
        TextFrame::list(FrameId::TPE1, &empty_last),
        Id3v2Version::V4,
        Some(Id3v2Refusal::EmptyValue { at }),
      ),
      (TextFrame::list(FrameId::TPE1, &two), Id3v2Version::V4, None),
      (TextFrame::user_list("k", &two), Id3v2Version::V4, None),
      (
        TextFrame::list(FrameId::new(*b"TMCL"), &pair),
        Id3v2Version::V4,
        None,
      ),
      (
        TextFrame::list(FrameId::new(*b"TIPL"), &pair),
        Id3v2Version::V4,
        None,
      ),
      (
        TextFrame::list(FrameId::TPE1, &empty_first),
        Id3v2Version::V4,
        None,
      ),
      // A list of one is a string.
      (
        TextFrame::list(FrameId::TPE1, &two[..1]),
        Id3v2Version::V3,
        None,
      ),
    ] {
      let tag = Id3v2::new()
        .with_version(version)
        .with_text(core::slice::from_ref(&frame));
      match refusal {
        Some(refusal) => assert_eq!(refused(tag), refusal, "{frame:?}"),
        None => taken(tag),
      }
    }
    // The list's bytes: a terminator between each two values, none after
    // the last; and a list of one is the string's frame, byte for byte.
    let tag = Id3v2::new().with_padding(0);
    let musicians = [TextFrame::list(FrameId::new(*b"TMCL"), &pair)];
    let bytes = collect(tag.with_text(&musicians).encode().unwrap());
    assert_eq!(
      &bytes[10..],
      b"TMCL\x00\x00\x00\x0C\x00\x00\x03piano\x00Alice"
    );
    assert!(
      collect(
        tag
          .with_text(&[TextFrame::list(FrameId::TPE1, &two[..1])])
          .encode()
          .unwrap()
      ) == collect(
        tag
          .with_text(&[TextFrame::new(FrameId::TPE1, "Alice")])
          .encode()
          .unwrap()
      )
    );
    // In a chapter, the same rules.
    let odd = [TextFrame::list(FrameId::new(*b"TMCL"), &three)];
    let chapters = [Chapter::new(0, 1, &odd)];
    assert_eq!(
      refused(Id3v2::new().with_chapters(&chapters)),
      Id3v2Refusal::ValueCount {
        at: Place::ChapterText {
          chapter: 0,
          frame: 0
        },
        values: 3
      }
    );
    let chapters = [Chapter::new(0, 1, &musicians)];
    taken(Id3v2::new().with_chapters(&chapters));

    // Pictures: the 32×32 file icon of a PNG's opening of that size.
    let picture = |kind, description| {
      let data: &[u8] = if kind == PictureType::FileIcon {
        ICON
      } else {
        b"BM"
      };
      Picture::new(data)
        .with_kind(kind)
        .with_description(description)
    };
    let repeated = Id3v2Refusal::Repeated {
      at: Place::Picture(1),
      first: Place::Picture(0),
    };
    for pictures in [
      [
        picture(PictureType::FrontCover, ""),
        picture(PictureType::FrontCover, ""),
      ],
      [
        picture(PictureType::FrontCover, "a"),
        picture(PictureType::FrontCover, "a"),
      ],
      [
        picture(PictureType::FileIcon, "a"),
        picture(PictureType::FileIcon, "b"),
      ],
      [
        picture(PictureType::OtherFileIcon, "a"),
        picture(PictureType::OtherFileIcon, "b"),
      ],
    ] {
      for version in [Id3v2Version::V3, Id3v2Version::V4] {
        assert_eq!(
          refused(Id3v2::new().with_version(version).with_pictures(&pictures)),
          repeated
        );
      }
    }
    for pictures in [
      [
        picture(PictureType::FrontCover, "a"),
        picture(PictureType::FrontCover, "b"),
      ],
      [
        picture(PictureType::FileIcon, "a"),
        picture(PictureType::OtherFileIcon, "b"),
      ],
      // One description and two types, as FFmpeg writes a front and a back
      // cover.
      [
        picture(PictureType::FrontCover, ""),
        picture(PictureType::BackCover, ""),
      ],
      [
        picture(PictureType::FileIcon, "a"),
        picture(PictureType::OtherFileIcon, "a"),
      ],
    ] {
      taken(v3(Id3v2::new()).with_pictures(&pictures));
      taken(Id3v2::new().with_pictures(&pictures));
    }
    let long = "é".repeat(65);
    let pictures = [picture(PictureType::FrontCover, &long[..128])];
    taken(v3(Id3v2::new()).with_pictures(&pictures));
    let pictures = [picture(PictureType::FrontCover, &long)];
    assert_eq!(
      refused(v3(Id3v2::new()).with_pictures(&pictures)),
      Id3v2Refusal::DescriptionLen {
        picture: 0,
        chars: 65
      }
    );
    taken(Id3v2::new().with_pictures(&pictures));
  }

  /// **I10 — a long string is found and its encoding chosen once, however
  /// many runs it is yielded in.** A version 2.3 frame of an ASCII prefix
  /// and one `é` — UTF-16, through the buffer, in pieces — and the same
  /// unsynchronised: the head looks up as many runs for a prefix twice as
  /// long, while it yields twice as many; and what it yields is the plain
  /// encoder's. Version 2.4's UTF-8, which holds no `0xFF` for the scheme
  /// to alter, is lent whole, unsynchronised or not.
  #[test]
  fn i10_a_long_string_is_found_once() {
    let steps = |prefix: usize, version, unsynchronisation| {
      let text = std::format!("{}é", "a".repeat(prefix));
      let frames = [TextFrame::new(FrameId::TIT2, &text)];
      let tag = Id3v2::new()
        .with_version(version)
        .with_unsynchronisation(unsynchronisation)
        .with_text(&frames);
      let mut head = tag.encode().unwrap();
      STEPS.with(|steps| steps.set(0));
      let (mut runs, mut bytes) = (0u64, Vec::new());
      while let Some(run) = head.next() {
        runs += 1;
        bytes.extend_from_slice(run);
      }
      assert!(bytes == reference(&tag));
      (STEPS.with(Cell::get), runs)
    };
    let prefix = if cfg!(miri) {
      4 * Head::BUFFER
    } else {
      64 * Head::BUFFER
    };
    for (version, unsynchronisation) in [
      (Id3v2Version::V3, false),
      (Id3v2Version::V3, true),
      (Id3v2Version::V4, true),
    ] {
      let (once, runs) = steps(prefix, version, unsynchronisation);
      let (twice, more) = steps(2 * prefix, version, unsynchronisation);
      assert_eq!(once, twice, "{version:?}, {unsynchronisation}");
      match version {
        Id3v2Version::V3 => {
          assert!(
            more > runs + runs / 2,
            "{version:?}: {runs} runs, then {more}"
          );
        }
        Id3v2Version::V4 => assert_eq!((runs, more), (3, 3)),
      }
    }
  }

  /// A PNG's opening, of 32×32 pixels: its signature and its `IHDR`'s
  /// length, name, width and height.
  const ICON: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x20\0\0\0\x20";

  /// **I19 — a file icon opens with the header of a PNG of 32×32 pixels,
  /// or the tag is refused by name.** The PNG's signature, then its first
  /// chunk, an `IHDR` of thirteen bytes, of width and height 32 — judged of
  /// the type alone, in both versions; any other picture type holds a
  /// picture of any size and format (I21). Bytes of no format are refused
  /// as such, of any type. The header's size is what is judged, and no
  /// whole picture: those twenty-four bytes are taken alone, which no
  /// decoder makes a picture of, as with anything after them.
  #[test]
  fn i19_a_file_icon_opens_as_a_32_by_32_png() {
    let icon = |data: &[u8], kind: PictureType, version: Id3v2Version| {
      let pictures = [Picture::new(data).with_kind(kind)];
      Id3v2::new()
        .with_version(version)
        .with_pictures(&pictures)
        .encode()
        .map(|_| ())
    };
    let sized = |width: u8, height: u8| {
      let mut data = ICON.to_vec();
      data[19] = width;
      data[23] = height;
      data
    };
    let mut renamed = ICON.to_vec();
    renamed[12] = b'i';
    let mut long = ICON.to_vec();
    long[11] = 14;
    let mut unsigned = ICON.to_vec();
    unsigned[1] = b'p';
    let mut wide = sized(32, 32);
    wide[18] = 1;
    for version in [Id3v2Version::V3, Id3v2Version::V4] {
      assert_eq!(ICON.len(), 24);
      assert_eq!(icon(ICON, PictureType::FileIcon, version), Ok(()));
      let mut whole = ICON.to_vec();
      whole.extend_from_slice(&[0; 100]);
      assert_eq!(icon(&whole, PictureType::FileIcon, version), Ok(()));
      for data in [
        sized(16, 16),
        sized(32, 16),
        sized(16, 32),
        sized(33, 32),
        wide.clone(),
        renamed.clone(),
        long.clone(),
        ICON[..23].to_vec(),
        b"GIF89a".to_vec(),
      ] {
        assert_eq!(
          icon(&data, PictureType::FileIcon, version),
          Err(Id3v2Refusal::FileIcon { picture: 0 }),
          "{data:x?}"
        );
        for kind in [PictureType::OtherFileIcon, PictureType::Other] {
          assert_eq!(icon(&data, kind, version), Ok(()), "{kind:?}");
        }
      }
      for byte in 0..=20 {
        let kind = PictureType::from_byte(byte).unwrap();
        for data in [&[][..], &unsigned] {
          assert_eq!(
            icon(data, kind, version),
            Err(Id3v2Refusal::PictureFormat { picture: 0 }),
            "{kind:?}, {data:x?}"
          );
        }
      }
    }
  }

  /// **I20 — what libmpg123 hands over otherwise, and the descriptions
  /// FFmpeg trims, are reported, each kind at its first.** A version
  /// 2.4 list — a text frame's values or a `TXXX`'s — that opens with an
  /// empty value and holds a byte after it; not one of an empty value
  /// later, nor any of a chapter's. A `TXXX` of one empty value, of
  /// version 2.4 or of 2.3's ISO-8859-1, described or not; not of 2.3's
  /// UTF-16, nor a `TXXX` of a value, nor a text frame of an empty one.
  /// Chapters, where there are any. A picture's description ending in a
  /// space — not one of a space within, nor an empty one. Of two frames or
  /// pictures of a kind, the first is named.
  #[test]
  fn i20_what_mpg123_drops_and_the_descriptions_ffmpeg_trims_are_reported() {
    let report = |tag: Id3v2<'_>| {
      let mut report = Report::new();
      tag.misread(&mut report);
      report
    };
    let dropped = |tag: Id3v2<'_>| {
      report(tag).uncarried().iter().find_map(|line| match line {
        Uncarried::Id3v2EmptyValuesDropped { at } => Some(*at),
        _ => None,
      })
    };
    for (values, lost) in [
      (&["", "second"][..], true),
      (&["", "", "x"], true),
      (&["", "x", "y"], true),
      (&["x", "", "y"], false),
      (&["x", "y"], false),
      (&[""], false),
      (&["first"], false),
    ] {
      let text = [
        TextFrame::new(FrameId::TALB, "album"),
        TextFrame::list(FrameId::TIT2, values),
      ];
      let expected = lost.then_some(Place::Text(1));
      assert_eq!(
        dropped(Id3v2::new().with_text(&text)),
        expected,
        "{values:?}"
      );
      let user = [
        TextFrame::new(FrameId::TALB, "album"),
        TextFrame::user_list("custom", values),
      ];
      // A `TXXX` of an empty value alone ends at its description.
      let expected = (lost || values == [""]).then_some(Place::Text(1));
      assert_eq!(
        dropped(Id3v2::new().with_text(&user)),
        expected,
        "{values:?}"
      );
      // libmpg123 reads no chapter: its own line.
      let chapters = [Chapter::new(0, 1, &text)];
      assert_eq!(dropped(Id3v2::new().with_chapters(&chapters)), None);
      let chapters = [Chapter::new(0, 1, &user)];
      assert_eq!(dropped(Id3v2::new().with_chapters(&chapters)), None);
    }
    // A `TXXX` of one empty value: in UTF-8 and ISO-8859-1 no byte after
    // its description's terminator, and dropped; in UTF-16 its byte order
    // mark, and handed over.
    for (version, description, lost) in [
      (Id3v2Version::V4, "custom", true),
      (Id3v2Version::V4, "", true),
      (Id3v2Version::V4, "c\u{fc}stom", true),
      (Id3v2Version::V3, "custom", true),
      (Id3v2Version::V3, "", true),
      (Id3v2Version::V3, "c\u{fc}stom", false),
    ] {
      let tag = Id3v2::new().with_version(version);
      let user = [
        TextFrame::new(FrameId::TALB, "album"),
        TextFrame::user(description, ""),
      ];
      assert_eq!(
        dropped(tag.with_text(&user)),
        lost.then_some(Place::Text(1)),
        "{version:?}, {description:?}"
      );
      let valued = [
        TextFrame::new(FrameId::TALB, "album"),
        TextFrame::user(description, "v"),
      ];
      assert_eq!(
        dropped(tag.with_text(&valued)),
        None,
        "{version:?}, {description:?}"
      );
      let text = [
        TextFrame::new(FrameId::TALB, "album"),
        TextFrame::new(FrameId::TIT2, ""),
      ];
      assert_eq!(
        dropped(tag.with_text(&text)),
        None,
        "{version:?}, {description:?}"
      );
    }
    // Of two frames it drops values of, the first is named.
    for text in [
      [
        TextFrame::new(FrameId::TALB, "album"),
        TextFrame::user("custom", ""),
        TextFrame::list(FrameId::TIT2, &["", "x"]),
      ],
      [
        TextFrame::new(FrameId::TALB, "album"),
        TextFrame::list(FrameId::TIT2, &["", "x"]),
        TextFrame::user("custom", ""),
      ],
    ] {
      assert_eq!(
        dropped(Id3v2::new().with_text(&text)),
        Some(Place::Text(1)),
        "{text:?}"
      );
    }
    let text = [TextFrame::new(FrameId::TIT2, "title")];
    let chapters = [Chapter::new(0, 500, &text)];
    assert!(
      report(Id3v2::new().with_chapters(&chapters))
        .uncarried()
        .contains(&Uncarried::Id3v2ChaptersUnread)
    );
    assert!(report(Id3v2::new().with_text(&text)).is_empty());

    let picture = |description| Picture::new(b"BM").with_description(description);
    for (description, trimmed) in [
      ("Cover  ", true),
      (" ", true),
      ("   ", true),
      ("Cover", false),
      ("Co ver", false),
      (" Cover", false),
      ("", false),
      ("Cover\u{3000}", false),
    ] {
      let pictures = [picture("a"), picture(description)];
      let expected: &[Uncarried] = if trimmed {
        &[Uncarried::Id3v2DescriptionTrimmed { picture: 1 }]
      } else {
        &[]
      };
      assert_eq!(
        report(Id3v2::new().with_pictures(&pictures)).uncarried(),
        expected,
        "{description:?}"
      );
    }
    // Of two pictures of a kind, the first is named.
    let pictures = [picture("a"), picture("b "), picture("c  ")];
    assert_eq!(
      report(Id3v2::new().with_pictures(&pictures)).uncarried(),
      [Uncarried::Id3v2DescriptionTrimmed { picture: 1 }]
    );
  }

  /// The signatures a picture's bytes may open with, and the MIME type of
  /// each.
  const SIGNATURES: [(&[u8], &str); 10] = [
    (b"\xFF\xD8\xFF", "image/jpeg"),
    (b"\x89PNG\r\n\x1a\n", "image/png"),
    (b"GIF87a", "image/gif"),
    (b"GIF89a", "image/gif"),
    (b"BM", "image/bmp"),
    (b"II*\0", "image/tiff"),
    (b"MM\0*", "image/tiff"),
    (b"RIFF\x12\x34\x56\x78WEBP", "image/webp"),
    (b"\xFF\x0A", "image/jxl"),
    (b"\0\0\0\x0CJXL \r\n\x87\n", "image/jxl"),
  ];

  /// **I21 — a picture's MIME type is its bytes', and a picture of no
  /// format is refused by name.** Each signature, alone and before other
  /// bytes, names its format's MIME type, and the tag is written with it;
  /// a signature cut short, or of any one byte changed, names none — but
  /// the four bytes of a WebP's length, which are no part of it — and its
  /// tag is refused, the first such picture named. So are a picture of no
  /// byte, and of an SVG, an AVIF, a PDF and the URL the format's `-->`
  /// links to, none of which FFmpeg reads an attached picture of.
  #[test]
  fn i21_a_pictures_mime_type_is_its_bytes() {
    let judged = |data: &[u8]| {
      let pictures = [
        Picture::new(b"BM"),
        Picture::new(data).with_description("b"),
      ];
      let tag = Id3v2::new().with_pictures(&pictures);
      let head = tag.encode()?;
      assert!(collect(head) == reference(&tag));
      Ok(pictures[1].mime_type())
    };
    let refused = Err(Id3v2Refusal::PictureFormat { picture: 1 });
    for (signature, mime_type) in SIGNATURES {
      let what = signature.escape_ascii();
      assert_eq!(judged(signature), Ok(Some(mime_type)), "{what}");
      let longer = [signature, b"\0 more"].concat();
      assert_eq!(judged(&longer), Ok(Some(mime_type)), "{what}");
      let cut = &signature[..signature.len() - 1];
      assert_eq!(Picture::new(cut).mime_type(), None, "{what}");
      assert_eq!(judged(cut), refused, "{what}");
      for at in 0..signature.len() {
        let mut other = signature.to_vec();
        other[at] ^= 0x80;
        let length = mime_type == "image/webp" && (4..8).contains(&at);
        let expected = if length { Ok(Some(mime_type)) } else { refused };
        assert_eq!(judged(&other), expected, "{what}, byte {at}");
      }
    }
    for data in [
      &b""[..],
      b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
      b"\0\0\0\x1CftypAVIF",
      b"%PDF-1.7",
      b"https://example.com/cover.jpg",
      b"GIF88a",
    ] {
      assert_eq!(judged(data), refused, "{}", data.escape_ascii());
    }
  }

  /// **I11 — what FFmpeg reads otherwise is reported, each kind at its
  /// first frame.** A text frame whose first value is empty, and is no
  /// `TXXX`; a list; a genre that is a number of ID3v1's list or opens
  /// with one — as FFmpeg's two `sscanf` read it, a sign and white space
  /// included — or with a number past C's `int`, whose `%d` conversion is
  /// undefined, at top level, then in chapters. A `TXXX` of an empty value
  /// FFmpeg reads as written, and none of its lines names it; libmpg123
  /// drops such a `TXXX`, its own line (I20).
  #[test]
  fn i11_what_ffmpeg_reads_otherwise_is_reported() {
    let (surely, perhaps) = (Some(Renamed::Surely), Some(Renamed::Perhaps));
    for (value, renamed) in [
      ("80s Pop", surely),
      ("(4)Eurodisco", surely),
      ("(17", surely),
      (" 17", surely),
      ("+5 x", surely),
      ("-0", surely),
      ("191x", surely),
      ("17", surely),
      ("(17)", surely),
      ("017", surely),
      ("0", surely),
      ("191", surely),
      ("(191)", surely),
      ("192", None),
      ("(192)", None),
      ("192x", None),
      ("-1x", None),
      ("Rock", None),
      ("", None),
      ("( 4)", surely),
      // Past `int`, where C leaves `%d` undefined: FFmpeg may, the number
      // alone too — on macOS it presents `Rock` of the first three, and
      // the last two as they are written.
      ("4294967313foo", perhaps),
      ("-4294967279tail", perhaps),
      ("(4294967313)", perhaps),
      ("4294967313", perhaps),
      ("99999999999999999999x", perhaps),
      ("2147483648x", perhaps),
      ("2147483648", perhaps),
      ("(2147483648)", perhaps),
      ("-2147483649x", perhaps),
      ("(-2147483649)", perhaps),
      ("4294967500", perhaps),
      ("9999999999999999999999999", perhaps),
      // Within it, as before: past the list, or below zero.
      ("2147483647x", None),
      ("2147483647", None),
      ("-2147483648x", None),
      ("(-2147483648)", None),
    ] {
      assert_eq!(genre_renamed(value), renamed, "{value:?}");
    }

    let report = |tag: Id3v2<'_>| {
      let mut report = Report::new();
      tag.misread(&mut report);
      report
    };
    let list = ["a", "b"];
    let text = [
      TextFrame::user("k", ""),
      TextFrame::new(FrameId::TCON, "Rock"),
      TextFrame::new(FrameId::TALB, "x"),
      TextFrame::new(FrameId::TIT2, ""),
      TextFrame::list(FrameId::TPE1, &list),
      TextFrame::new(FrameId::TPE2, ""),
    ];
    let genre = [TextFrame::new(FrameId::TCON, "80s Pop")];
    let chapters = [Chapter::new(0, 1, &genre)];
    let tag = Id3v2::new().with_text(&text).with_chapters(&chapters);
    assert_eq!(
      report(tag).uncarried(),
      [
        Uncarried::Id3v2EmptyText { at: Place::Text(3) },
        Uncarried::Id3v2ValuesUnread { at: Place::Text(4) },
        Uncarried::Id3v2GenreRenamed {
          at: Place::ChapterText {
            chapter: 0,
            frame: 0
          },
        },
        Uncarried::Id3v2ChapterUntitled { chapter: 0 },
        Uncarried::Id3v2EmptyValuesDropped { at: Place::Text(0) },
        Uncarried::Id3v2ChaptersUnread,
      ]
    );
    assert!(tag.gives_text());
    // Nothing of FFmpeg's: the `TXXX` libmpg123 drops is its own (I20).
    assert_eq!(
      report(Id3v2::new().with_text(&text[..3])).uncarried(),
      [Uncarried::Id3v2EmptyValuesDropped { at: Place::Text(0) }]
    );
    // Text FFmpeg drops is none to it.
    assert!(!Id3v2::new().with_text(&text[3..4]).gives_text());
    assert!(Id3v2::new().with_text(&text[..1]).gives_text());
    assert!(!Id3v2::new().with_chapters(&chapters).gives_text());

    // A number alone, which FFmpeg presents the name of.
    let number = [TextFrame::new(FrameId::TCON, "17")];
    assert_eq!(
      report(Id3v2::new().with_text(&number)).uncarried(),
      [Uncarried::Id3v2GenreRenamed { at: Place::Text(0) }]
    );

    // Pairs are a list, of which FFmpeg reads the first value.
    let pairs = ["piano", "Alice"];
    let musicians = [TextFrame::list(FrameId::new(*b"TMCL"), &pairs)];
    assert_eq!(
      report(Id3v2::new().with_text(&musicians)).uncarried(),
      [Uncarried::Id3v2ValuesUnread { at: Place::Text(0) }]
    );

    // A key another frame's is read under: by case, by FFmpeg's own
    // names, by `merge_date` — and the year, day and time it merges,
    // which are the format's date, not.
    let shared = |text: &[TextFrame<'_>]| shared_key(text, true);
    let user = TextFrame::user;
    fn new<'a>(id: &[u8; 4], text: &'a str) -> TextFrame<'a> {
      TextFrame::new(FrameId::new(*id), text)
    }
    for (text, expected) in [
      (&[user("Mood", "a"), user("mood", "b")][..], Some((1, 0))),
      (&[user("Mood", "a"), user("Mood ", "b")], None),
      (&[new(b"TPE1", "a"), user("artist", "b")], Some((1, 0))),
      (&[new(b"TPE1", "a"), user("ARTIST", "b")], Some((1, 0))),
      (&[new(b"TPE1", "a"), user("TPE1", "b")], Some((1, 0))),
      (&[new(b"TPE1", ""), user("TPE1", "b")], None),
      (&[new(b"TDRC", "2020"), new(b"TDRL", "2021")], Some((1, 0))),
      (&[new(b"TDRC", "2020"), new(b"TDRL", "2020")], Some((1, 0))),
      (&[new(b"TIT2", "a"), user("TT2", "b")], Some((1, 0))),
      (
        &[new(b"TIT2", "a"), user("lyrics", "b"), user("USLT", "c")],
        Some((2, 1)),
      ),
      (
        &[new(b"TIT2", "a"), new(b"TIT3", "b"), new(b"TPE2", "c")],
        None,
      ),
      // `merge_date`.
      (
        &[
          new(b"TYER", "2020"),
          new(b"TDAT", "0105"),
          new(b"TIME", "1230"),
        ],
        None,
      ),
      (
        &[new(b"TDRC", "2020-05-01"), new(b"TYER", "2020")],
        Some((1, 0)),
      ),
      (&[new(b"TYER", "2020"), user("date", "x")], Some((1, 0))),
      (&[new(b"TYER", "20201"), new(b"TDRC", "2020")], None),
      (&[new(b"TYER", "2020"), user("TYE", "2021")], Some((1, 0))),
      (&[user("TYE", "2021"), new(b"TYER", "2020")], Some((1, 0))),
      (&[user("tyer", "2021"), user("TYE", "2020")], Some((1, 0))),
      (&[user("tyer", "2021"), user("TYE", "x")], None),
      (
        &[
          new(b"TYER", "2020"),
          new(b"TDAT", "15"),
          user("TDA", "0105"),
        ],
        Some((2, 1)),
      ),
      (
        &[
          new(b"TYER", "2020"),
          new(b"TDAT", "15"),
          new(b"TIME", "1230"),
        ],
        None,
      ),
      (
        &[
          new(b"TYER", "2020"),
          new(b"TDAT", "0105"),
          user("time", "1230"),
        ],
        None,
      ),
      // A day and a time `merge_date` takes only beside a year: without
      // one, each frame keeps its key, and a `TXXX` of version 2.2's
      // name its own.
      (
        &[new(b"TIT2", "t"), new(b"TDAT", "0105"), user("TDA", "x")],
        None,
      ),
      (
        &[
          new(b"TIT2", "t"),
          new(b"TDAT", "0105"),
          new(b"TIME", "1230"),
          user("TIM", "y"),
        ],
        None,
      ),
      (
        &[
          new(b"TIT2", "t"),
          new(b"TYER", "2020"),
          new(b"TDAT", "0105"),
          user("TDA", "x"),
        ],
        Some((3, 2)),
      ),
    ] {
      assert_eq!(shared(text), expected, "{text:?}");
    }
    // In a chapter, neither version 2.2's names nor `merge_date`.
    assert_eq!(
      shared_key(&[new(b"TIT2", "a"), user("TT2", "b")], false),
      None
    );
    assert_eq!(
      shared_key(&[new(b"TDRC", "2020"), new(b"TYER", "2020")], false),
      None
    );
    let chapter_text = [new(b"TIT2", "a"), user("Title", "b")];
    let chapters = [
      Chapter::new(0, 1, &genre[..0]),
      Chapter::new(1, 2, &chapter_text),
    ];
    assert_eq!(
      report(Id3v2::new().with_chapters(&chapters)).uncarried(),
      [
        Uncarried::Id3v2KeyShared {
          at: Place::ChapterText {
            chapter: 1,
            frame: 1
          },
          first: Place::ChapterText {
            chapter: 1,
            frame: 0
          },
        },
        Uncarried::Id3v2ChapterUntitled { chapter: 0 },
        Uncarried::Id3v2ChaptersUnread,
      ]
    );

    // A version 2.4 chapter's frame of 128 bytes or more: its encoding
    // byte and 127 of ASCII, or 43 characters of three bytes.
    let ascii = |len| "x".repeat(len);
    for (title, version, misread) in [
      (ascii(126), Id3v2Version::V4, false),
      (ascii(127), Id3v2Version::V4, true),
      ("章".repeat(42), Id3v2Version::V4, false),
      ("章".repeat(43), Id3v2Version::V4, true),
      (ascii(127), Id3v2Version::V3, false),
      (ascii(4000), Id3v2Version::V3, false),
    ] {
      let short = [new(b"TIT2", "a")];
      let long = [new(b"TIT2", &title)];
      let chapters = [Chapter::new(0, 1, &short), Chapter::new(1, 2, &long)];
      let tag = Id3v2::new().with_version(version).with_chapters(&chapters);
      let expected: Vec<Uncarried> = misread
        .then_some(Uncarried::Id3v2ChapterMisread {
          at: Place::ChapterText {
            chapter: 1,
            frame: 0,
          },
        })
        .into_iter()
        .chain([Uncarried::Id3v2ChaptersUnread])
        .collect();
      assert_eq!(
        report(tag).uncarried(),
        expected.as_slice(),
        "{version:?}, {} bytes",
        title.len()
      );
    }
  }

  /// **I23 — a line names a place FFmpeg hands back, changed.** A chapter
  /// of a version 2.4 tag holding a frame of 128 bytes or more, or a list
  /// before another frame, FFmpeg drops or misreads, which its own line
  /// says: no other names a key, a genre, a list, an empty text or a title
  /// of it, and each names the first of the chapters FFmpeg reads. Of
  /// version 2.3 both chapters are read, and the first is named. Of a
  /// version 2.3 tag unsynchronisation put a zero into, what stands before
  /// the first zero is named, and nothing after it. Of a frame FFmpeg drops
  /// for one before it of its key, the shared key is named, and neither its
  /// genre nor its list. And a genre of a number past C's `int`, which
  /// FFmpeg may hand over as written, is named only where no other is
  /// renamed.
  #[test]
  fn i23_a_line_names_a_place_ffmpeg_hands_back() {
    let user = TextFrame::user;
    fn new<'a>(id: &[u8; 4], text: &'a str) -> TextFrame<'a> {
      TextFrame::new(FrameId::new(*id), text)
    }
    let in_chapter = |chapter, frame| Place::ChapterText { chapter, frame };
    let report = |tag: Id3v2<'_>| {
      let mut report = Report::new();
      tag.misread(&mut report);
      report.uncarried().to_vec()
    };

    // The review's: a chapter FFmpeg drops, alone and before one it reads.
    let long = "a".repeat(130);
    let dropped = [user("TIT2", &long), new(b"TCON", "17")];
    let read = [user("TIT2", "short"), new(b"TCON", "17")];
    let chapters = [
      Chapter::new(0, 400, &dropped),
      Chapter::new(400, 800, &read),
    ];
    let v3 = |chapters| {
      Id3v2::new()
        .with_version(Id3v2Version::V3)
        .with_chapters(chapters)
    };
    let v4 = |chapters| Id3v2::new().with_chapters(chapters);
    let unread = Uncarried::Id3v2ChaptersUnread;
    let misread = Uncarried::Id3v2ChapterMisread {
      at: in_chapter(0, 0),
    };
    let key_and_genre = |chapter| {
      [
        Uncarried::Id3v2GenreRenamed {
          at: in_chapter(chapter, 1),
        },
        Uncarried::Id3v2KeyRenamed {
          at: in_chapter(chapter, 0),
        },
      ]
    };
    assert_eq!(report(v4(&chapters[..1])), [misread, unread]);
    assert_eq!(
      report(v4(&chapters)),
      [&key_and_genre(1)[..], &[misread, unread]].concat()
    );
    for chapters in [&chapters[..1], &chapters] {
      assert_eq!(
        report(v3(chapters)),
        [&key_and_genre(0)[..], &[unread]].concat()
      );
    }

    // Every other line of a chapter's frames, the same: an empty text, a
    // list, a shared key, no title.
    let values = ["a", "b"];
    let each = |text| {
      [
        new(b"TPE1", text),
        new(b"TALB", ""),
        user("k", "a"),
        user("K", "b"),
        TextFrame::list(FrameId::TPE2, &values),
      ]
    };
    let (dropped, read) = (each(&long), each("short"));
    let chapters = [
      Chapter::new(0, 400, &dropped),
      Chapter::new(400, 800, &read),
    ];
    let lines = |chapter| {
      [
        Uncarried::Id3v2EmptyText {
          at: in_chapter(chapter, 1),
        },
        Uncarried::Id3v2ValuesUnread {
          at: in_chapter(chapter, 4),
        },
        Uncarried::Id3v2KeyShared {
          at: in_chapter(chapter, 3),
          first: in_chapter(chapter, 2),
        },
      ]
    };
    let untitled = |chapter| Uncarried::Id3v2ChapterUntitled { chapter };
    assert_eq!(report(v4(&chapters[..1])), [misread, unread]);
    assert_eq!(
      report(v4(&chapters)),
      [&lines(1)[..], &[misread, untitled(1), unread]].concat()
    );
    assert_eq!(
      report(v4(&chapters[1..])),
      [&lines(0)[..], &[untitled(0), unread]].concat()
    );

    // A list before another frame of its chapter, after which FFmpeg loses
    // its place as after a long frame; and as the last, which is read.
    let list = TextFrame::list(FrameId::TPE2, &values);
    let title = new(b"TIT2", "a");
    for (text, lines) in [
      (
        [title, list, new(b"TCON", "17")],
        &[Uncarried::Id3v2ChapterMisread {
          at: in_chapter(0, 1),
        }][..],
      ),
      (
        [title, new(b"TCON", "17"), list],
        &[
          Uncarried::Id3v2ValuesUnread {
            at: in_chapter(0, 2),
          },
          Uncarried::Id3v2GenreRenamed {
            at: in_chapter(0, 1),
          },
        ],
      ),
    ] {
      let chapters = [Chapter::new(0, 400, &text)];
      let tag = Id3v2::new().with_chapters(&chapters);
      assert_eq!(report(tag), [lines, &[unread]].concat());
    }

    // A version 2.3 tag with a zero put into a text frame, `U+FFEE`'s bytes
    // `EE FF` before the next character's `E0`: the frames after it are
    // lost, and so are the chapters and the pictures.
    let altered = "\u{FFEE}\u{20E0}";
    let cover = [Picture::new(b"BM").with_description("Cover  ")];
    let genre = [new(b"TCON", "17")];
    let chapters = [Chapter::new(0, 1, &genre)];
    let whole = |text| {
      Id3v2::new()
        .with_version(Id3v2Version::V3)
        .with_unsynchronisation(true)
        .with_text(text)
        .with_chapters(&chapters)
        .with_pictures(&cover)
    };
    let before = [
      user("TIT2", "a"),
      new(b"TCON", "17"),
      new(b"TALB", ""),
      user("k", "a"),
      user("K", "b"),
      new(b"TPE1", altered),
    ];
    let after = [
      new(b"TPE1", altered),
      user("TIT2", "a"),
      new(b"TCON", "17"),
      new(b"TALB", ""),
      user("k", "a"),
      user("K", "b"),
    ];
    assert_eq!(whole(&before).first_zero(), Some(5));
    assert_eq!(whole(&after).first_zero(), Some(0));
    assert_eq!(
      report(whole(&before)),
      [
        Uncarried::Id3v2EmptyText { at: Place::Text(2) },
        Uncarried::Id3v2GenreRenamed { at: Place::Text(1) },
        Uncarried::Id3v2KeyShared {
          at: Place::Text(4),
          first: Place::Text(3),
        },
        Uncarried::Id3v2KeyRenamed { at: Place::Text(0) },
      ]
    );
    assert_eq!(report(whole(&after)), []);
    // A picture before the one the zero falls in, and that one.
    let pictures = [
      Picture::new(b"BM").with_description("Cover  "),
      Picture::new(b"BM\xFF\xE0").with_description("Back "),
    ];
    for (from, expected) in [
      (0, &[Uncarried::Id3v2DescriptionTrimmed { picture: 0 }][..]),
      (1, &[]),
    ] {
      let tag = Id3v2::new()
        .with_version(Id3v2Version::V3)
        .with_unsynchronisation(true)
        .with_pictures(&pictures[from..]);
      assert_eq!(tag.first_zero(), Some(1 - from));
      assert_eq!(report(tag), expected);
    }

    // A frame FFmpeg drops for one before it of its key.
    let of = |text: &[TextFrame<'_>]| report(Id3v2::new().with_text(text));
    let shared = Uncarried::Id3v2KeyShared {
      at: Place::Text(1),
      first: Place::Text(0),
    };
    let renamed = Uncarried::Id3v2KeyRenamed { at: Place::Text(0) };
    assert_eq!(
      of(&[user("tcon", "Pop"), new(b"TCON", "17")]),
      [shared, renamed]
    );
    assert_eq!(
      of(&[user("tpe1", "a"), TextFrame::list(FrameId::TPE1, &values)]),
      [shared, renamed]
    );

    // A genre FFmpeg may rename, and one it does, in either order.
    let genre = |at| Uncarried::Id3v2GenreRenamed { at };
    let (perhaps, surely) = ([new(b"TCON", "4294967500")], [new(b"TCON", "17")]);
    let titled = [new(b"TIT2", "a"), surely[0]];
    let chapters = [Chapter::new(0, 1, &titled)];
    let tag = Id3v2::new().with_text(&perhaps);
    assert_eq!(report(tag), [genre(Place::Text(0))]);
    assert_eq!(
      report(tag.with_chapters(&chapters)),
      [genre(in_chapter(0, 1)), unread]
    );
    let titled = [new(b"TIT2", "a"), perhaps[0]];
    let chapters = [Chapter::new(0, 1, &titled)];
    assert_eq!(
      report(Id3v2::new().with_text(&surely).with_chapters(&chapters)),
      [genre(Place::Text(0)), unread]
    );
  }

  /// **I22 — a frame FFmpeg presents under another frame's key is
  /// reported, the first of the tag's and then the chapters'.** A `TXXX`
  /// described by a name FFmpeg renames, case aside, version 2.2's in the
  /// tag alone — not by the name it gives, nor by one no frame has; a
  /// `TXXX` it makes its date of, in the tag and matched with case, where
  /// its value is four digits and the frames it needs are there; and the
  /// release time. Not a frame it drops, for an empty value or for one
  /// before it of its key ([`Uncarried::Id3v2KeyShared`]), nor any other
  /// frame's own name.
  #[test]
  fn i22_a_frame_read_under_anothers_key_is_reported() {
    fn new<'a>(id: &[u8; 4], text: &'a str) -> TextFrame<'a> {
      TextFrame::new(FrameId::new(*id), text)
    }
    let user = TextFrame::user;
    let year = new(b"TYER", "2024");
    let day = new(b"TDAT", "0105");
    for (text, tag, chapter) in [
      (&[user("TIT2", "a")][..], Some(0), Some(0)),
      (&[user("tit2", "")], Some(0), Some(0)),
      (&[user("TCMP", "1")], Some(0), Some(0)),
      (&[user("k", "a"), user("USLT", "b")], Some(1), Some(1)),
      (&[user("TPE1", "a"), user("TALB", "b")], Some(0), Some(0)),
      (&[user("TT2", "a")], Some(0), None),
      (&[user("trk", "1")], Some(0), None),
      (&[user("title", "a")], None, None),
      (&[user("TIT2 ", "a")], None, None),
      (&[user("TIT3", "a")], None, None),
      (&[user("TLEN", "a")], None, None),
      (&[user("", "a")], None, None),
      (&[new(b"TDRL", "2024")], Some(0), Some(0)),
      (&[new(b"TDRL", "")], None, None),
      (&[new(b"TDRC", "2024")], None, None),
      (&[new(b"TCMP", "1"), new(b"TIT2", "a")], None, None),
      (&[new(b"TIT2", "a"), user("tit2", "b")], None, None),
      (&[new(b"TIT2", ""), user("TIT2", "b")], Some(1), Some(1)),
      (&[user("TYER", "2024")], Some(0), None),
      (&[user("TYE", "2024")], Some(0), None),
      (&[user("tyer", "2024")], None, None),
      (&[user("TYER", "2024 x")], None, None),
      (&[user("TYER", "202x")], None, None),
      (&[user("TDAT", "0105")], None, None),
      (&[year, user("TDAT", "0105")], Some(1), None),
      (&[year, user("TDA", "0105")], Some(1), None),
      (&[year, user("TIME", "1230")], None, None),
      (&[year, day, user("TIME", "1230")], Some(2), None),
      (&[year, day, new(b"TIME", "1230")], None, None),
    ] {
      assert_eq!(renamed_key(text, true), tag, "{text:?}");
      assert_eq!(renamed_key(text, false), chapter, "{text:?}");
      let named = |tag: Id3v2<'_>| {
        let mut report = Report::new();
        tag.misread(&mut report);
        report.uncarried().iter().find_map(|line| match line {
          Uncarried::Id3v2KeyRenamed { at } => Some(*at),
          _ => None,
        })
      };
      let titled = [new(b"TIT2", "a")];
      let chapters = [Chapter::new(0, 1, &titled), Chapter::new(1, 2, text)];
      let at = chapter.map(|frame| Place::ChapterText { chapter: 1, frame });
      assert_eq!(named(Id3v2::new().with_chapters(&chapters)), at, "{text:?}");
      assert_eq!(
        named(Id3v2::new().with_text(text).with_chapters(&chapters)),
        tag.map(Place::Text).or(at),
        "{text:?}"
      );
    }
  }

  /// **I12 — FFmpeg takes text from a version 2.3 tag it misreads where
  /// its reading finds some.** Unsynchronisation of the whole tag puts a
  /// zero into a frame; the frames before it FFmpeg reads right, the one
  /// it falls in it reads cut short, and after it reads from the wrong
  /// place. A title before an altered picture gives text; a chapter
  /// alone gives none; a UTF-16 title of one character, cut short, is
  /// empty to it, of two is not; a `TXXX` cut short still decodes; and
  /// of a picture whose last bytes FFmpeg reads as frames, a header of
  /// no size — which it passes — and a title gives the title, and a
  /// header that opens with a zero — taken for the padding, where it
  /// stops — and a title gives none. A first frame whose size the scheme
  /// puts zeros into, `00 FF FF EC` or `EB`, below 16 MiB: FFmpeg reads
  /// the size's last byte as flags, encrypted and compressed or
  /// compressed with a data length indicator, and passes the frame — no
  /// text, so it reads the ID3v1 tag (review 5's 38).
  #[test]
  fn i12_text_ffmpeg_takes_from_a_tag_it_misreads() {
    let picture = [Picture::new(&[b'B', b'M', 0xFF, 0xE0])];
    let before = [TextFrame::new(FrameId::TIT2, "before")];
    let chapter = [TextFrame::new(FrameId::TIT2, "chapter")];
    let chapters = [Chapter::new(0, 1, &chapter)];
    let one = [TextFrame::new(FrameId::TIT2, "é")];
    let two = [TextFrame::new(FrameId::TIT2, "éa")];
    let user = [TextFrame::user("é", "x")];
    let passing: [u8; 80] = landing(LANDED);
    let landed = [Picture::new(&passing)];
    let stopping: [u8; 92] = landing(STOPPED);
    let stopped = [Picture::new(&stopping)];
    fn v3(tag: Id3v2<'_>) -> Id3v2<'_> {
      tag
        .with_version(Id3v2Version::V3)
        .with_unsynchronisation(true)
    }
    for (tag, gives) in [
      (
        v3(Id3v2::new().with_text(&before).with_pictures(&picture)),
        true,
      ),
      (v3(Id3v2::new().with_pictures(&picture)), false),
      (v3(Id3v2::new().with_chapters(&chapters)), false),
      (v3(Id3v2::new().with_text(&one)), false),
      (v3(Id3v2::new().with_text(&two)), true),
      (v3(Id3v2::new().with_text(&user)), true),
      (v3(Id3v2::new().with_pictures(&landed)), true),
      (v3(Id3v2::new().with_pictures(&stopped)), false),
    ] {
      assert!(tag.unsync_misread(), "{tag:?}");
      assert_eq!(tag.gives_text(), gives, "{tag:?}");
    }
    // Without the title, nothing; the header of no size passed all the
    // same.
    let empty: [u8; 80] = landing(&[b"ZZZZ".as_slice(), &[0; 22]].concat());
    let landed = [Picture::new(&empty)];
    assert!(!v3(Id3v2::new().with_pictures(&landed)).gives_text());
    // Each way FFmpeg reads a frame it lands on, the law B6's too.
    for (tail, gives) in LANDINGS {
      let data = [b"BM", &[0xFF, 0xE0].repeat(tail.len())[..], tail].concat();
      let landed = [Picture::new(&data)];
      let tag = v3(Id3v2::new().with_pictures(&landed));
      assert!(tag.unsync_misread(), "{}", tail.escape_ascii());
      assert_eq!(tag.gives_text(), gives, "{}", tail.escape_ascii());
    }
    // A title of the size `00 FF FF EC`, and one of `00 FF FF EB`, both
    // below 16 MiB: written `00 FF 00 FF 00 EC`, which FFmpeg reads as the
    // size `0x00FF00FF` and the flags `0x00EC`, and passes the frame, to
    // land in its text at a size past the tag's. 16 MiB a frame: too slow
    // under Miri, where the walk is the one the rows above take.
    if !cfg!(miri) {
      let text = "x".repeat(0x00FF_FFEC - 1);
      for len in [text.len(), text.len() - 1] {
        let title = [TextFrame::new(FrameId::TIT2, &text[..len])];
        let tag = v3(Id3v2::new().with_text(&title));
        assert!(tag.unsync_misread(), "{len}");
        assert!(!tag.gives_text(), "{len}");
      }
    }
  }

  /// Frames FFmpeg lands on, after a picture of as many `FF E0` pairs as
  /// each has bytes ([`landing`]), and whether it takes text of each: a
  /// data length indicator's four bytes passed before the text; a frame
  /// its flags call encrypted, or compressed, which gives none, beside
  /// one of neither; a `TXXX` of a description of `00 00` for a byte
  /// order mark, empty, and one of an encoding FFmpeg does not know,
  /// whose strings are empty, both filed; a text of ISO-8859-1 that
  /// opens with its end, empty; one of UTF-16 whose high surrogate no low
  /// one follows, cut there and empty, beside one of two characters; a
  /// `COMM` of two bytes, too short to read, beside one of four.
  const LANDINGS: [(&[u8], bool); 11] = [
    (b"TIT2\0\0\0\x08\0\x01\0\0\0\x04\0hi\0", true),
    (b"TIT2\0\0\0\x04\0\x04\0hi\0", false),
    (b"TIT2\0\0\0\x04\0\x08\0hi\0", false),
    (b"TIT2\0\0\0\x04\0\0\0hi\0", true),
    (b"TXXX\0\0\0\x09\0\0\x01\0\0\xFE\xFF\x01\x68\0\0", true),
    (b"TXXX\0\0\0\x04\0\0\x05ab\0", true),
    (b"TIT2\0\0\0\x04\0\0\0\0hi", false),
    (b"TIT2\0\0\0\x07\0\0\x01\xFE\xFF\xD8\0\0\x41", false),
    (b"TIT2\0\0\0\x07\0\0\x01\xFE\xFF\x01\x68\0\x41", true),
    (b"COMM\0\0\0\x02\0\0\0e", false),
    (b"COMM\0\0\0\x04\0\0\0eng", true),
  ];

  /// **I14 — a gain's text FFmpeg reads no gain of is found.** As
  /// `parse_value` reads it: past ±21474.83647 dB in whole or fraction,
  /// in decimal, hexadecimal and octal, after spaces, tabs, a vertical tab
  /// or a sign; within it, and text of no number, read — a number past a
  /// `long` saturated and then cut to an `int`, so read as its low 32
  /// bits, and digits of the fraction past five, or after `0x` with no
  /// digit, or after an octal number's `8`, not read.
  #[test]
  fn i14_a_gain_ffmpeg_reads_none_of_is_found() {
    for (text, read) in [
      ("", true),
      ("-12.00 dB", true),
      ("21474", true),
      ("21474.83647", true),
      ("21474.836479", true),
      ("21474.8364", true),
      ("21474.83648", false),
      ("21474.9", false),
      ("21475", false),
      ("-21475", false),
      ("-21474.83647", true),
      ("+21475", false),
      (" \t-21475", false),
      ("\x0B21475", false),
      ("\x0B.5", true),
      (".5", true),
      ("0x53E3", false),
      ("0x53E2", true),
      ("-0X53E3", false),
      ("051743", false),
      ("051742", true),
      ("08", true),
      ("021475", true),
      ("0x", true),
      ("0x.99999", true),
      ("0.99999", true),
      ("4294967308", true),
      ("-4294967308", true),
      ("2147483648", false),
      ("99999999999999999999", true),
      ("-99999999999999999999", true),
      ("21475abc", false),
      ("abc", true),
      ("- 21475", true),
      ("é21475", true),
      ("\u{FF12}1475", true),
    ] {
      let mut value = GainText::new();
      text.chars().for_each(|char| value.push(char as u32));
      assert_eq!(value.read(), read, "{text:?}");
    }
  }

  /// **I15 — the replay gain each reader takes from the tag is found.**
  /// FFmpeg: the first `TXXX` of `REPLAYGAIN_TRACK_GAIN` or `_ALBUM_GAIN`,
  /// case aside, of a value it reads, an empty one and a list's first
  /// among them — not its last — of a tag it reads or the frames before a
  /// misread one's first zero, past a first of the other kind it reads no
  /// value of, or of another key; not a peak alone, nor a `TXXX` of
  /// another key, nor one it lands on whose value it cannot decode.
  /// mpg123: a gain or a peak of each kind, of a value not
  /// empty, of a tag it does not skip — the description and the value as
  /// libmpg123 converts them, of version 2.3's UTF-16 without the
  /// characters a string opens with that it takes for byte order marks,
  /// the rest swapped after U+FFFE.
  #[test]
  fn i15_the_gain_each_reader_takes_from_the_tag_is_found() {
    let user = TextFrame::user;
    let (v3, v4) = (Id3v2Version::V3, Id3v2Version::V4);
    let late = ["", "-3"];
    // FFmpeg reads a list's first value alone: of these, the gain, and no
    // gain (review 5's 40b).
    let first = ["-3", "21475"];
    let last = ["21475", "-3"];
    for (version, text, ffmpeg, mpg123) in [
      (v4, &[user("mood", "-3")][..], false, [false; 2]),
      (
        v4,
        &[user("REPLAYGAIN_TRACK_GAINS", "-3")],
        false,
        [false; 2],
      ),
      (v4, &[user("REPLAYGAIN_TRACK_GAI", "-3")], false, [false; 2]),
      (v4, &[user("REPLAYGAIN_ALBUM", "-3")], false, [false; 2]),
      (
        v4,
        &[user("REPLAYGAIN_TRACK_GAIN", "-3")],
        true,
        [true, false],
      ),
      (
        v3,
        &[user("replaygain_track_gain", "-3")],
        true,
        [true, false],
      ),
      (
        v4,
        &[user("REPLAYGAIN_ALBUM_GAIN", "-3")],
        true,
        [false, true],
      ),
      (
        v4,
        &[user("REPLAYGAIN_TRACK_PEAK", "0.5")],
        false,
        [true, false],
      ),
      (
        v4,
        &[user("replaygain_album_peak", "0.5")],
        false,
        [false, true],
      ),
      (v4, &[user("REPLAYGAIN_TRACK_GAIN", "")], true, [false; 2]),
      (v4, &[user("REPLAYGAIN_TRACK_PEAK", "")], false, [false; 2]),
      (
        v4,
        &[user("REPLAYGAIN_TRACK_GAIN", "21475")],
        false,
        [true, false],
      ),
      (
        v4,
        &[
          user("REPLAYGAIN_TRACK_GAIN", "21475"),
          user("replaygain_track_gain", "-3"),
        ],
        false,
        [true, false],
      ),
      (
        v4,
        &[
          user("REPLAYGAIN_TRACK_GAIN", "21475"),
          user("REPLAYGAIN_ALBUM_GAIN", "-3"),
        ],
        true,
        [true, true],
      ),
      (
        v4,
        &[TextFrame::user_list("REPLAYGAIN_TRACK_GAIN", &late)],
        true,
        [true, false],
      ),
      (
        v4,
        &[TextFrame::user_list("REPLAYGAIN_TRACK_GAIN", &first)],
        true,
        [true, false],
      ),
      (
        v4,
        &[TextFrame::user_list("REPLAYGAIN_TRACK_GAIN", &last)],
        false,
        [true, false],
      ),
    ] {
      let tag = Id3v2::new().with_version(version).with_text(text);
      assert_eq!(
        tag.replay_gain(),
        TagGain { ffmpeg, mpg123 },
        "{version:?} {text:?}"
      );
      // Unsynchronised, of version 2.4, alike; of version 2.3, mpg123
      // skips it, and FFmpeg reads it right, as nothing here holds a
      // `0xFF`.
      let unsynchronised = tag.with_unsynchronisation(true);
      let skipped = version == v3 && unsynchronised.unsync_skipped();
      assert_eq!(
        unsynchronised.replay_gain(),
        TagGain {
          ffmpeg,
          mpg123: if skipped { [false; 2] } else { mpg123 },
        },
        "{version:?} {text:?}, unsynchronised"
      );
    }
    // Of version 2.3's UTF-16, mpg123 judges a description and a value as
    // libmpg123 converts them, without the characters a string opens with
    // that it takes for byte order marks, the rest swapped after U+FFFE
    // (review 6's 41); FFmpeg reads them as written. Version 2.4's UTF-8
    // both read as written.
    let swapped: String = core::iter::once('\u{FFFE}')
      .chain(
        "REPLAYGAIN_TRACK_GAIN"
          .chars()
          .map(|char| char::from_u32(u32::from(char) << 8).unwrap()),
      )
      .collect();
    for (version, text, ffmpeg, mpg123) in [
      (
        v3,
        user("\u{FEFF}REPLAYGAIN_TRACK_GAIN", "-3"),
        false,
        [true, false],
      ),
      (
        v4,
        user("\u{FEFF}REPLAYGAIN_TRACK_GAIN", "-3"),
        false,
        [false; 2],
      ),
      (
        v3,
        user("\u{FEFF}\u{FEFF}replaygain_album_peak", "0.5"),
        false,
        [false, true],
      ),
      (v3, user(&swapped, "-3"), false, [true, false]),
      (
        v3,
        user("\u{FFFE}REPLAYGAIN_TRACK_GAIN", "-3"),
        false,
        [false; 2],
      ),
      (
        v3,
        user("REPLAYGAIN_TRACK_GAIN\u{FEFF}", "-3"),
        false,
        [false; 2],
      ),
      (
        v3,
        user("REPLAYGAIN_TRACK_PEAK", "\u{FEFF}"),
        false,
        [false; 2],
      ),
      (
        v4,
        user("REPLAYGAIN_TRACK_PEAK", "\u{FEFF}"),
        false,
        [true, false],
      ),
      (
        v3,
        user("REPLAYGAIN_TRACK_GAIN", "\u{FEFF}\u{FFFE}"),
        true,
        [false; 2],
      ),
      (
        v3,
        user("REPLAYGAIN_TRACK_GAIN", "\u{FEFF}-3"),
        true,
        [true, false],
      ),
    ] {
      let text = [text];
      let tag = Id3v2::new().with_version(version).with_text(&text);
      assert_eq!(
        tag.replay_gain(),
        TagGain { ffmpeg, mpg123 },
        "{version:?} {text:?}"
      );
    }
    // A version 2.3 tag FFmpeg misreads: the gain before the first zero
    // it takes, the one after not; mpg123 neither, as it skips the tag.
    // Past a first `TXXX` of one kind of a value FFmpeg reads none of, the
    // other kind's it takes — the walk stops once both kinds are filed,
    // not one (review 5's 40a). A `TXXX` of another key it files under
    // that key, whether it reads a value of it or not: no gain, and none
    // in the gain's way.
    let gain = user("REPLAYGAIN_TRACK_GAIN", "-3");
    let zero = TextFrame::new(FrameId::TIT2, "ÿà");
    let track_past = user("REPLAYGAIN_TRACK_GAIN", "21475");
    let album = user("REPLAYGAIN_ALBUM_GAIN", "-3");
    let album_past = user("REPLAYGAIN_ALBUM_GAIN", "21475");
    let other = user("mood", "-3");
    let other_past = user("mood", "21475");
    for (text, ffmpeg) in [
      (&[gain, zero][..], true),
      (&[zero, gain], false),
      (&[album_past, gain, zero], true),
      (&[track_past, album, zero], true),
      (&[gain, album_past, zero], true),
      (&[track_past, album_past, zero], false),
      (&[track_past, gain, zero], false),
      (&[other, zero], false),
      (&[other_past, gain, zero], true),
    ] {
      let tag = Id3v2::new()
        .with_version(v3)
        .with_unsynchronisation(true)
        .with_text(text);
      assert!(tag.unsync_misread() && tag.unsync_skipped());
      assert_eq!(
        tag.replay_gain(),
        TagGain {
          ffmpeg,
          mpg123: [false; 2]
        },
        "{text:?}"
      );
    }
    // A picture's tail FFmpeg lands on, a `TXXX` after the first zero it
    // reads all the same, and a text frame before the picture, which it
    // reads right: of the key, the first filed is the gain it takes, or
    // refuses.
    for (first, landed, ffmpeg) in [
      (None, &b"21475"[..], false),
      (None, b"-3", true),
      (Some("21475"), b"-3", false),
      (Some("-3"), b"21475", true),
    ] {
      let mut tail = b"TXXX\0\0\0\0\0\0\0REPLAYGAIN_TRACK_GAIN\0".to_vec();
      tail.extend_from_slice(landed);
      tail[7] = (tail.len() - 10) as u8;
      let data = [b"BM", &[0xFF, 0xE0].repeat(tail.len())[..], &tail].concat();
      let pictures = [Picture::new(&data)];
      let text: Vec<TextFrame<'_>> = first
        .map(|value| user("REPLAYGAIN_TRACK_GAIN", value))
        .into_iter()
        .collect();
      let tag = Id3v2::new()
        .with_version(v3)
        .with_unsynchronisation(true)
        .with_text(&text)
        .with_pictures(&pictures);
      assert!(tag.unsync_misread());
      assert_eq!(
        tag.replay_gain().ffmpeg,
        ffmpeg,
        "{first:?}, {}",
        landed.escape_ascii()
      );
    }
    // A UTF-16 `TXXX` it lands on, read short by the zeros its byte order
    // marks take: of a value of no byte order mark FFmpeg knows, or too
    // short for one, it decodes no value, skips the frame, and takes no
    // gain; of one it decodes, it takes it (review 5's 40c).
    for (value, ffmpeg) in [
      (&[0xAA, 0xAA, b'-', 0, b'3', 0][..], false),
      (b"AA", false),
      (&[0xFF, 0xFE, b'-', 0, b'3', 0, b' ', 0], true),
    ] {
      let tail = utf16_gain(value);
      let data = [b"BM", &[0xFF, 0xE0].repeat(tail.len())[..], &tail].concat();
      let pictures = [Picture::new(&data)];
      let tag = Id3v2::new()
        .with_version(v3)
        .with_unsynchronisation(true)
        .with_pictures(&pictures);
      assert!(tag.unsync_misread());
      assert_eq!(tag.replay_gain().ffmpeg, ffmpeg, "{}", value.escape_ascii());
    }
  }

  /// A `TXXX` of UTF-16, its description `REPLAYGAIN_TRACK_GAIN` of a
  /// little-endian byte order mark, and its value `value`'s bytes as they
  /// are.
  fn utf16_gain(value: &[u8]) -> Vec<u8> {
    let mut content = vec![1, 0xFF, 0xFE];
    for unit in "REPLAYGAIN_TRACK_GAIN".encode_utf16() {
      content.extend_from_slice(&unit.to_le_bytes());
    }
    content.extend_from_slice(&[0, 0]);
    content.extend_from_slice(value);
    let mut frame = b"TXXX".to_vec();
    frame.extend_from_slice(&(content.len() as u32).to_be_bytes());
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(&content);
    frame
  }

  /// **I16 — the first chapter FFmpeg titles with its element identifier
  /// is found, of those it reads right.** A chapter of no frame, of a
  /// `TXXX` of another description, of an empty title, of version 2.2's
  /// name, which a chapter does not rename; not one of a title, of a
  /// `TXXX` FFmpeg files under `title`, an empty one among them; the
  /// second where the first has a title; not one of a version 2.4 frame
  /// FFmpeg misreads, nor of a version 2.3 tag it misreads — of which
  /// every chapter holds the first zero or follows it, the one it falls
  /// in read short (law B6).
  #[test]
  fn i16_the_untitled_chapter_is_found() {
    let user = TextFrame::user;
    let new = |text| TextFrame::new(FrameId::TIT2, text);
    for (text, untitled) in [
      (&[][..], true),
      (&[user("mood", "calm")], true),
      (&[new("")], true),
      (&[user("TT2", "t")], true),
      (&[new("t")], false),
      (&[user("Title", "t")], false),
      (&[user("tit2", "t")], false),
      (&[user("title", "")], false),
    ] {
      let chapters = [Chapter::new(0, 1, text)];
      let tag = Id3v2::new().with_chapters(&chapters);
      assert_eq!(
        tag.untitled_chapter(tag.first_zero()),
        untitled.then_some(0),
        "{text:?}"
      );
    }
    let titled = [new("t")];
    let chapters = [Chapter::new(0, 1, &titled), Chapter::new(1, 2, &[])];
    assert_eq!(
      Id3v2::new().with_chapters(&chapters).untitled_chapter(None),
      Some(1)
    );
    // Of a version 2.4 frame FFmpeg misreads: that chapter is not read
    // right, though version 2.3 reads it.
    let long = "x".repeat(200);
    let mood = [user("mood", &long)];
    let chapters = [Chapter::new(0, 1, &mood)];
    for (version, untitled) in [(Id3v2Version::V4, None), (Id3v2Version::V3, Some(0))] {
      let tag = Id3v2::new().with_version(version).with_chapters(&chapters);
      assert_eq!(
        tag.untitled_chapter(tag.first_zero()),
        untitled,
        "{version:?}"
      );
    }
    // Of a version 2.3 tag FFmpeg misreads, none: a chapter's offsets,
    // eight bytes of `0xFF`, take zeros from unsynchronisation, so every
    // chapter's frame holds the first zero or follows it.
    let chapters = [Chapter::new(0, 1, &[])];
    let picture = [Picture::new(&[b'B', b'M', 0xFF, 0xE0])];
    let v3 = Id3v2::new()
      .with_version(Id3v2Version::V3)
      .with_unsynchronisation(true)
      .with_chapters(&chapters);
    for tag in [v3, v3.with_pictures(&picture)] {
      assert_eq!(tag.first_zero(), Some(1), "{tag:?}");
      assert_eq!(tag.untitled_chapter(tag.first_zero()), None, "{tag:?}");
    }
  }

  /// **I18 — the strings libmpg123 takes a byte order mark from are
  /// found, and read as it reads them.** Of UTF-16, the units a string
  /// opens with that read as byte order marks — U+FEFF, U+FFFE — dropped,
  /// the last setting the order, the rest swapped after U+FFFE, a lead
  /// surrogate of no trail ending the text and a lone trail kept; of
  /// ISO-8859-1 and UTF-8, the string as it is. A description names a key
  /// whole, ASCII's case aside. Of a version 2.3 tag mpg123 reads, the
  /// first text frame of a value or a description that opens with either
  /// character, then the first such picture; the character later in a
  /// string, none; none of version 2.4, of a tag mpg123 skips, nor of a
  /// chapter, which it does not read (law B9).
  #[test]
  fn i18_the_strings_libmpg123_takes_a_byte_order_mark_from_are_found() {
    let points = |string: &str| string.chars().map(u32::from).collect::<Vec<u32>>();
    for (string, read) in [
      ("\u{FEFF}abc", points("abc")),
      ("\u{FEFF}", vec![]),
      ("\u{FEFF}\u{FEFF}x", points("x")),
      ("\u{FFFE}abc", points("愀戀挀")),
      ("\u{FFFE}\u{FEFF}x", points("x")),
      ("\u{FEFF}\u{FFFE}x", points("砀")),
      ("\u{FFFE}\u{D8}\u{DC}", points("\u{10000}")),
      ("\u{FFFE}\u{D8}x", vec![]),
      ("\u{FFFE}a\u{D8}", vec![0x6100]),
      ("\u{FFFE}\u{DC}x", vec![0xDC00, 0x7800]),
      ("a\u{FEFF}b", points("a\u{FEFF}b")),
      ("☃abc", points("☃abc")),
      ("🦀\u{FEFF}", points("🦀\u{FEFF}")),
    ] {
      assert_eq!(
        mpg123_text(string, true).collect::<Vec<u32>>(),
        read,
        "{string:?}"
      );
    }
    for string in ["\u{FEFF}abc", "\u{FFFE}abc", "🦀"] {
      assert_eq!(
        mpg123_text(string, false).collect::<Vec<u32>>(),
        points(string),
        "{string:?}"
      );
    }
    for (description, names) in [
      ("REPLAYGAIN_TRACK_GAIN", true),
      ("replaygain_Track_gain", true),
      ("REPLAYGAIN_TRACK_GAINS", false),
      ("REPLAYGAIN_TRACK_GAI", false),
      ("REPLAYGAIN_TRACK_GA\u{130}N", false),
      ("REPLAYGAIN_TRACK_GA\u{149}N", false),
      ("", false),
    ] {
      assert_eq!(
        mpg123_names(mpg123_text(description, false), "REPLAYGAIN_TRACK_GAIN"),
        names,
        "{description:?}"
      );
    }

    let title = |text| TextFrame::new(FrameId::TIT2, text);
    let user = TextFrame::user;
    let cover = |description| Picture::new(b"BM").with_description(description);
    let (v3, v4) = (Id3v2Version::V3, Id3v2Version::V4);
    for (text, pictures, at) in [
      (&[title("abc")][..], &[][..], None),
      (&[title("\u{FEFF}abc")], &[], Some(Place::Text(0))),
      (&[title("\u{FFFE}abc")], &[], Some(Place::Text(0))),
      (&[title("a\u{FEFF}")], &[], None),
      (
        &[title("☃"), user("\u{FEFF}key", "value")],
        &[],
        Some(Place::Text(1)),
      ),
      (&[user("key", "\u{FFFE}value")], &[], Some(Place::Text(0))),
      (
        &[title("☃")],
        &[cover("x"), cover("\u{FEFF}y")],
        Some(Place::Picture(1)),
      ),
      (
        &[title("x"), title("\u{FEFF}")],
        &[cover("\u{FEFF}y")],
        Some(Place::Text(1)),
      ),
      (&[title("x")], &[cover("☃\u{FEFF}")], None),
    ] {
      let tag = Id3v2::new()
        .with_version(v3)
        .with_text(text)
        .with_pictures(pictures);
      assert_eq!(tag.byte_order_mark(), at, "{text:?} {pictures:?}");
      assert_eq!(
        tag.with_version(v4).byte_order_mark(),
        None,
        "{text:?} {pictures:?}"
      );
    }
    // Of a tag mpg123 skips, none: it reads none of it.
    let text = [title("\u{FEFF}ÿà")];
    let tag = Id3v2::new().with_version(v3).with_text(&text);
    assert_eq!(tag.byte_order_mark(), Some(Place::Text(0)));
    let skipped = tag.with_unsynchronisation(true);
    assert!(skipped.unsync_skipped());
    assert_eq!(skipped.byte_order_mark(), None);
    // Of a chapter's frame, none: it reads no chapter.
    let own = [title("\u{FEFF}chapter")];
    let chapters = [Chapter::new(0, 1000, &own)];
    let text = [title("x")];
    let tag = Id3v2::new()
      .with_version(v3)
      .with_text(&text)
      .with_chapters(&chapters);
    assert_eq!(tag.byte_order_mark(), None);
  }

  /// A header of no size, and a title.
  const LANDED: &[u8] = b"ZZZZ\0\0\0\0\0\0TIT2\0\0\0\x06\0\0\0hello";
  /// A header that opens with a zero, of four bytes, and a title.
  const STOPPED: &[u8] = b"\0PAD\0\0\0\x04\0\0xxxxTIT2\0\0\0\x06\0\0\0hello";

  /// A picture of a BMP's signature, as many `FF E0` pairs as `tail` has
  /// bytes — the zeros unsynchronisation puts in, which FFmpeg's reader of
  /// version 2.3 takes for the frame's last bytes, and reads as frames —
  /// and then `tail`. The `B6` law holds FFmpeg to both tails.
  fn landing<const N: usize>(tail: &[u8]) -> [u8; N] {
    let data = [b"BM", &[0xFF, 0xE0].repeat(tail.len())[..], tail].concat();
    data
      .try_into()
      .expect("three bytes a byte of the tail, and two")
  }
}
