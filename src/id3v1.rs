//! The ID3v1 tag: 128 bytes after the last frame.
//!
//! | offset | bytes | field |
//! |---|---|---|
//! | 0 | 3 | `TAG` |
//! | 3 | 30 | the title |
//! | 33 | 30 | the artist |
//! | 63 | 30 | the album |
//! | 93 | 4 | the year |
//! | 97 | 30 | the comment — or, of ID3v1.1, 28 bytes, a zero and the track number |
//! | 127 | 1 | the genre, `0xFF` for none |
//!
//! Each text field is ISO-8859-1, filled with zeros. A field has no place
//! for more than its bytes, nor for a character ISO-8859-1 does not hold:
//! the tag is written with the field cut, or with `?` for the character,
//! and each is **reported**, by the field's name
//! ([`Uncarried::Id3v1Cut`], [`Uncarried::Id3v1Respelled`]) — nothing is
//! refused, as the ID3v2 tag carries the same text whole.
//!
//! FFmpeg's MP3 muxer does otherwise, and says so in its own option's
//! help: it copies each field's UTF-8 bytes, cut at the field's width
//! wherever that falls in a character (`id3v1_create_tag`,
//! `libavformat/mp3enc.c` 42–93 in FFmpeg 9.0.1; "ID3v1 tags are written
//! in UTF-8 which may not be supported by most software", 513). For text
//! within ASCII the two write the same bytes. FFmpeg's muxer also writes
//! no tag where it has no field to put in it (`id3v1_create_tag(...) >
//! 0`, `mp3enc.c` 485); here [`Id3v1::new`] asked for is written, its
//! fields empty and its genre none — the caller asked for the tag.
//!
//! **FFmpeg's reader reads a field past ASCII otherwise.** It copies a
//! field's bytes into its UTF-8 metadata as they are, so `Déjà vu`
//! written as ISO-8859-1 reads as `D�j� vu`, and it drops the spaces a
//! field ends with (`get_string`, `libavformat/id3v1.c` 221–248). It
//! reads the ID3v1 tag only where the ID3v2 tag gives it no text
//! (`mp3dec.c` 401–402), and there a field it reads otherwise is
//! reported by name ([`Uncarried::Id3v1Misread`]). So is a genre past
//! the last of its list, 191, which it reads as none (`parse_tag`,
//! `libavformat/id3v1.c` 272–274): the byte is the format's, and a
//! reader with a longer list reads it. The bytes stay the format's:
//! ExifTool reads them as written.
//!
//! **So does mpg123's, field by field.** It prints a field's bytes with
//! each past ASCII as U+FFFD (`unknown2utf8`, `src/local.c` 113–156 in
//! mpg123 1.34.1), and a genre past the last of its list, 147, as
//! `Unknown` (`print_id3_tag`, `src/metaprint.c` 284–292). It prints the
//! ID3v1 field where the ID3v2 tag gives it none of that field, and the
//! comment always (`id3_gap`, 58–68, 169–176), and there each is
//! reported too.

use core::num::NonZeroU8;

use crate::report::{Id3v1Field, Reader, Report, Uncarried};

/// The last genre of FFmpeg's list, and of Winamp's (`ID3v1_GENRE_MAX`,
/// `libavformat/id3v1.h` in FFmpeg 9.0.1): FFmpeg reads a genre past it
/// as none.
pub const GENRE_MAX: u8 = 191;

/// The bytes of an ID3v1 tag.
pub const ID3V1_LEN: usize = 128;

/// mpg123's last genre of ID3v1's list, `SynthPop` (`genre_count`,
/// `src/genre.c` 161, 274 in mpg123 1.34.1): it prints a genre past it,
/// but none (`0xFF`), as `Unknown`.
const MPG123_GENRE_MAX: u8 = 147;

/// What of an ID3v1 tag each reader reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Readers {
  /// Whether FFmpeg reads the tag, all of it: where the ID3v2 tag gives
  /// it no text (`mp3_read_header`, `libavformat/mp3dec.c` 401–402 in
  /// FFmpeg 9.0.1).
  pub(crate) ffmpeg: bool,
  /// Of each field, in [`Id3v1Field`]'s order, whether mpg123 prints it:
  /// where the ID3v2 tag gives it none of the field
  /// ([`Id3v2::mpg123_gaps`](crate::Id3v2)).
  pub(crate) mpg123: [bool; 6],
}

impl Readers {
  /// Beside no ID3v2 tag: each reader reads every field.
  pub(crate) const ALL: Self = Self {
    ffmpeg: true,
    mpg123: [true; 6],
  };
}

/// An ID3v1 tag: five texts, a track number and a genre.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Id3v1<'a> {
  title: &'a str,
  artist: &'a str,
  album: &'a str,
  year: &'a str,
  comment: &'a str,
  track: Option<NonZeroU8>,
  genre: Option<u8>,
}

impl<'a> Id3v1<'a> {
  /// A tag of empty fields, no track and no genre.
  pub const fn new() -> Self {
    Self {
      title: "",
      artist: "",
      album: "",
      year: "",
      comment: "",
      track: None,
      genre: None,
    }
  }

  /// The title.
  pub const fn title(&self) -> &'a str {
    self.title
  }

  /// The artist.
  pub const fn artist(&self) -> &'a str {
    self.artist
  }

  /// The album.
  pub const fn album(&self) -> &'a str {
    self.album
  }

  /// The year.
  pub const fn year(&self) -> &'a str {
    self.year
  }

  /// The comment.
  pub const fn comment(&self) -> &'a str {
    self.comment
  }

  /// The track number, which makes the tag ID3v1.1 and its comment 28
  /// bytes.
  pub const fn track(&self) -> Option<NonZeroU8> {
    self.track
  }

  /// The genre's index in ID3v1's list.
  pub const fn genre(&self) -> Option<u8> {
    self.genre
  }

  /// Sets the title (consuming builder).
  #[must_use]
  pub const fn with_title(mut self, title: &'a str) -> Self {
    self.title = title;
    self
  }

  /// Sets the artist (consuming builder).
  #[must_use]
  pub const fn with_artist(mut self, artist: &'a str) -> Self {
    self.artist = artist;
    self
  }

  /// Sets the album (consuming builder).
  #[must_use]
  pub const fn with_album(mut self, album: &'a str) -> Self {
    self.album = album;
    self
  }

  /// Sets the year (consuming builder).
  #[must_use]
  pub const fn with_year(mut self, year: &'a str) -> Self {
    self.year = year;
    self
  }

  /// Sets the comment (consuming builder).
  #[must_use]
  pub const fn with_comment(mut self, comment: &'a str) -> Self {
    self.comment = comment;
    self
  }

  /// Sets the track number (consuming builder).
  #[must_use]
  pub const fn with_track(mut self, track: NonZeroU8) -> Self {
    self.track = Some(track);
    self
  }

  /// Sets the genre's index in ID3v1's list (consuming builder): 255
  /// for none. FFmpeg's list ends at 191 ([`GENRE_MAX`]); a genre past it
  /// FFmpeg reads as none, and is reported where FFmpeg reads the tag
  /// ([`Uncarried::Id3v1Misread`]).
  #[must_use]
  pub const fn with_genre(mut self, genre: u8) -> Self {
    self.genre = Some(genre);
    self
  }

  /// The tag's 128 bytes, each field's loss added to `report` — and what
  /// each reader reads otherwise of the fields it reads, of `readers`.
  pub(crate) fn encode(&self, report: &mut Report, readers: Readers) -> [u8; ID3V1_LEN] {
    let mut tag = [0u8; ID3V1_LEN];
    tag[..3].copy_from_slice(b"TAG");
    let comment_len = if self.track.is_some() { 28 } else { 30 };
    let fields = [
      (Id3v1Field::Title, self.title, 3, 30),
      (Id3v1Field::Artist, self.artist, 33, 30),
      (Id3v1Field::Album, self.album, 63, 30),
      (Id3v1Field::Year, self.year, 93, 4),
      (Id3v1Field::Comment, self.comment, 97, comment_len),
    ];
    for (field, text, at, len) in fields {
      let place = &mut tag[at..at + len];
      let (cut, respelled) = latin1(place, text);
      if cut {
        report.push(Uncarried::Id3v1Cut { field });
      }
      if respelled {
        report.push(Uncarried::Id3v1Respelled { field });
      }
      let written = written(place);
      if readers.ffmpeg && (!written.is_ascii() || written.last() == Some(&b' ')) {
        report.push(Uncarried::Id3v1Misread {
          field,
          reader: Reader::Ffmpeg,
        });
      }
      if readers.mpg123[field as usize] && !written.is_ascii() {
        report.push(Uncarried::Id3v1Misread {
          field,
          reader: Reader::Mpg123,
        });
      }
    }
    if let Some(track) = self.track {
      // Byte 125 stays zero: ID3v1.1's mark.
      tag[126] = track.get();
    }
    let genre = self.genre.unwrap_or(0xFF);
    tag[127] = genre;
    let field = Id3v1Field::Genre;
    if readers.ffmpeg && (GENRE_MAX + 1..0xFF).contains(&genre) {
      report.push(Uncarried::Id3v1Misread {
        field,
        reader: Reader::Ffmpeg,
      });
    }
    if readers.mpg123[field as usize] && (MPG123_GENRE_MAX + 1..0xFF).contains(&genre) {
      report.push(Uncarried::Id3v1Misread {
        field,
        reader: Reader::Mpg123,
      });
    }
    tag
  }
}

/// Writes `text` into `field` as ISO-8859-1: whether it was cut at the
/// field's end, and whether a character the charset does not hold — or a
/// NUL, which would end the field — was written as `?`.
fn latin1(field: &mut [u8], text: &str) -> (bool, bool) {
  let mut respelled = false;
  let mut chars = text.chars();
  for byte in field.iter_mut() {
    let Some(char) = chars.next() else {
      return (false, respelled);
    };
    *byte = match char as u32 {
      code @ 1..=0xFF => code as u8,
      _ => {
        respelled = true;
        b'?'
      }
    };
  }
  (chars.next().is_some(), respelled)
}

/// The bytes of the field `place` a reader reads: those to the first
/// zero. FFmpeg copies them into its UTF-8 metadata as they are, and
/// drops the spaces they end with (`get_string`, `libavformat/id3v1.c`
/// 221–248 in FFmpeg 9.0.1); mpg123 prints each past ASCII as U+FFFD
/// (`unknown2utf8`, `src/local.c` 113–156 in mpg123 1.34.1). So a byte
/// past ASCII each reads otherwise, and FFmpeg a last byte that is a
/// space.
fn written(place: &[u8]) -> &[u8] {
  let end = place
    .iter()
    .position(|&byte| byte == 0)
    .unwrap_or(place.len());
  &place[..end]
}

#[cfg(test)]
mod tests {
  use std::{string::String, vec::Vec};

  use proptest::prelude::*;

  use super::*;

  /// Neither reader reads the tag: an ID3v2 tag gives each its text.
  const NONE: Readers = Readers {
    ffmpeg: false,
    mpg123: [false; 6],
  };

  /// A field's text: ASCII, the rest of ISO-8859-1, characters past it,
  /// and a NUL now and then, of any length about a field's.
  fn text() -> impl Strategy<Value = String> {
    let char = prop_oneof![
      6 => (0x20u8..0x7F).prop_map(char::from),
      3 => (0xA0u8..=0xFF).prop_map(char::from),
      2 => prop_oneof![Just('☃'), Just('𝄞'), Just('Ā'), Just('日')],
      1 => Just('\0'),
    ];
    proptest::collection::vec(char, 0..40).prop_map(String::from_iter)
  }

  proptest! {
    #![proptest_config(ProptestConfig {
      cases: if cfg!(miri) { 6 } else { 1024 },
      failure_persistence: None,
      ..ProptestConfig::default()
    })]

    /// **T3 — every tag is its fields in ISO-8859-1, each in its place,
    /// and every loss is reported by its field's name and no other.** Of
    /// any five texts, track and genre: the tag opens with `TAG`; each
    /// field, read back as a reader reads it — to its width or its first
    /// zero — is the text's characters to as many as the field holds, a
    /// `?` for each ISO-8859-1 has none for; a track takes the comment's
    /// last two bytes, a zero before it; the genre is the last byte, 255
    /// for none; and the report lists a field as cut exactly where its
    /// text had more characters than its place, and as respelled exactly
    /// where one of those written was not ISO-8859-1's — in the fields'
    /// order; and, where FFmpeg reads the tag, as misread by it exactly
    /// where a byte written is past ASCII or the last is a space, and the
    /// genre exactly where it is 192 to 254, past FFmpeg's list and not
    /// none; and, of each field mpg123 prints, as misread by it exactly
    /// where a byte written is past ASCII, and the genre exactly where it
    /// is 148 to 254, past mpg123's list and not none.
    #[test]
    fn t3_every_tag_is_its_fields_and_its_losses(
      texts in proptest::array::uniform5(text()),
      track in proptest::option::of(1u8..=255),
      genre in proptest::option::of(any::<u8>()),
      ffmpeg in any::<bool>(),
      mpg123 in proptest::array::uniform6(any::<bool>()),
    ) {
      let readers = Readers { ffmpeg, mpg123 };
      let mut tag = Id3v1::new()
        .with_title(&texts[0])
        .with_artist(&texts[1])
        .with_album(&texts[2])
        .with_year(&texts[3])
        .with_comment(&texts[4]);
      if let Some(track) = track {
        tag = tag.with_track(NonZeroU8::new(track).unwrap());
      }
      if let Some(genre) = genre {
        tag = tag.with_genre(genre);
      }
      let mut report = Report::new();
      let bytes = tag.encode(&mut report, readers);

      prop_assert_eq!(&bytes[..3], b"TAG");
      let places = [
        (Id3v1Field::Title, 3, 30),
        (Id3v1Field::Artist, 33, 30),
        (Id3v1Field::Album, 63, 30),
        (Id3v1Field::Year, 93, 4),
        (Id3v1Field::Comment, 97, if track.is_some() { 28 } else { 30 }),
      ];
      let mut losses = Vec::new();
      for ((field, at, width), text) in places.into_iter().zip(&texts) {
        let written: Vec<char> = text.chars().take(width).collect();
        let expected: Vec<u8> = written
          .iter()
          .map(|&char| match char as u32 {
            code @ 1..=0xFF => code as u8,
            _ => b'?',
          })
          .collect();
        let place = &bytes[at..at + width];
        let end = place.iter().position(|&byte| byte == 0).unwrap_or(width);
        prop_assert_eq!(&place[..end], &expected[..], "{:?}", field);
        prop_assert!(place[end..].iter().all(|&byte| byte == 0), "{:?}", field);
        if text.chars().count() > width {
          losses.push(Uncarried::Id3v1Cut { field });
        }
        if written.iter().any(|&char| !(1..=0xFF).contains(&(char as u32))) {
          losses.push(Uncarried::Id3v1Respelled { field });
        }
        let past_ascii = expected.iter().any(|&byte| byte >= 0x80);
        if ffmpeg && (past_ascii || expected.last() == Some(&b' ')) {
          losses.push(Uncarried::Id3v1Misread { field, reader: Reader::Ffmpeg });
        }
        if mpg123[field as usize] && past_ascii {
          losses.push(Uncarried::Id3v1Misread { field, reader: Reader::Mpg123 });
        }
      }
      let field = Id3v1Field::Genre;
      if ffmpeg && genre.is_some_and(|genre| (192..=254).contains(&genre)) {
        losses.push(Uncarried::Id3v1Misread { field, reader: Reader::Ffmpeg });
      }
      if mpg123[5] && genre.is_some_and(|genre| (148..=254).contains(&genre)) {
        losses.push(Uncarried::Id3v1Misread { field, reader: Reader::Mpg123 });
      }
      prop_assert_eq!(report.uncarried(), &losses[..]);
      match track {
        Some(track) => prop_assert_eq!(&bytes[125..127], &[0, track][..]),
        // No track: a reader takes one only from a zero and a byte that
        // is not.
        None => prop_assert!(bytes[125] != 0 || bytes[126] == 0),
      }
      prop_assert_eq!(bytes[127], genre.unwrap_or(0xFF));
    }
  }

  /// **T1 — a tag within its fields is written whole, and nothing is
  /// reported.**
  #[test]
  fn t1_a_tag_within_its_fields_is_written_whole() {
    let mut report = Report::new();
    let tag = Id3v1::new()
      .with_title("Title")
      .with_artist("Artiste é")
      .with_album("Album")
      .with_year("2026")
      .with_comment("Comment")
      .with_genre(17)
      .encode(&mut report, NONE);
    assert!(report.is_empty(), "{report:?}");
    assert_eq!(&tag[..3], b"TAG");
    assert_eq!(&tag[3..8], b"Title");
    assert!(tag[8..33].iter().all(|&byte| byte == 0));
    assert_eq!(&tag[33..42], b"Artiste \xE9");
    assert_eq!(&tag[63..68], b"Album");
    assert_eq!(&tag[93..97], b"2026");
    assert_eq!(&tag[97..104], b"Comment");
    assert!(
      tag[104..127].iter().all(|&byte| byte == 0),
      "ID3v1.0: no track"
    );
    assert_eq!(tag[127], 17);

    // A field of exactly its width is whole.
    let thirty = "123456789012345678901234567890";
    let mut report = Report::new();
    let tag = Id3v1::new()
      .with_title(thirty)
      .encode(&mut report, Readers::ALL);
    assert!(report.is_empty());
    assert_eq!(&tag[3..33], thirty.as_bytes());
    assert_eq!(tag[127], 0xFF, "no genre");
  }

  /// **T2 — a field cut or respelled is reported by its name.**
  #[test]
  fn t2_a_field_cut_or_respelled_is_reported_by_its_name() {
    let mut report = Report::new();
    let tag = Id3v1::new()
      .with_title("1234567890123456789012345678901")
      .with_artist("日本語")
      .with_album("a\0b")
      .with_year("2026-12-09")
      .with_comment("12345678901234567890123456789")
      .with_track(NonZeroU8::new(7).unwrap())
      .encode(&mut report, Readers::ALL);
    assert_eq!(
      report.uncarried(),
      [
        Uncarried::Id3v1Cut {
          field: Id3v1Field::Title
        },
        Uncarried::Id3v1Respelled {
          field: Id3v1Field::Artist
        },
        Uncarried::Id3v1Respelled {
          field: Id3v1Field::Album
        },
        Uncarried::Id3v1Cut {
          field: Id3v1Field::Year
        },
        Uncarried::Id3v1Cut {
          field: Id3v1Field::Comment
        },
      ]
    );
    assert_eq!(&tag[3..33], b"123456789012345678901234567890");
    assert_eq!(&tag[33..37], b"???\0");
    assert_eq!(&tag[63..67], b"a?b\0");
    assert_eq!(&tag[93..97], b"2026");
    // ID3v1.1: 28 bytes of comment, a zero, the track.
    assert_eq!(&tag[97..125], b"1234567890123456789012345678");
    assert_eq!(tag[125..127], [0, 7]);
  }

  /// **T4 — a field a reader reads otherwise is reported by its name and
  /// the reader's, where the reader reads it.** A character past ASCII —
  /// written as its one ISO-8859-1 byte, which FFmpeg's UTF-8 metadata
  /// holds as no character, and mpg123 prints as U+FFFD — to each; spaces
  /// at a field's end, which FFmpeg drops, a field of spaces alone with
  /// them, to FFmpeg alone; a genre of 148 to 191, past mpg123's list and
  /// within FFmpeg's, to mpg123 alone; not a space within, nor a field a
  /// reader does not read as the ID3v2 tag gives it that text.
  #[test]
  fn t4_a_field_a_reader_reads_otherwise_is_reported_by_its_name() {
    let tag = Id3v1::new()
      .with_title("Déjà vu")
      .with_artist("hello  ")
      .with_album("ÿ")
      .with_year("    ")
      .with_comment("two words")
      .with_genre(148);
    let misread = |field, reader| Uncarried::Id3v1Misread { field, reader };
    let (ffmpeg, mpg123) = (Reader::Ffmpeg, Reader::Mpg123);
    let mut report = Report::new();
    let bytes = tag.encode(&mut report, Readers::ALL);
    assert_eq!(&bytes[3..10], b"D\xE9j\xE0 vu");
    assert_eq!(&bytes[33..40], b"hello  ");
    assert_eq!(bytes[127], 148);
    assert_eq!(
      report.uncarried(),
      [
        misread(Id3v1Field::Title, ffmpeg),
        misread(Id3v1Field::Title, mpg123),
        misread(Id3v1Field::Artist, ffmpeg),
        misread(Id3v1Field::Album, ffmpeg),
        misread(Id3v1Field::Album, mpg123),
        misread(Id3v1Field::Year, ffmpeg),
        misread(Id3v1Field::Genre, mpg123),
      ]
    );
    // mpg123 alone, of the album and the genre the ID3v2 tag does not
    // give it.
    let mut report = Report::new();
    let readers = Readers {
      ffmpeg: false,
      mpg123: [false, false, true, false, false, true],
    };
    assert_eq!(tag.encode(&mut report, readers), bytes);
    assert_eq!(
      report.uncarried(),
      [
        misread(Id3v1Field::Album, mpg123),
        misread(Id3v1Field::Genre, mpg123),
      ]
    );
    let mut report = Report::new();
    assert_eq!(tag.encode(&mut report, NONE), bytes);
    assert!(report.is_empty(), "{report:?}");
  }
}
