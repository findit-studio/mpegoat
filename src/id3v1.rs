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
//! within ASCII the two write the same bytes.

use core::num::NonZeroU8;

use crate::report::{Id3v1Field, Report, Uncarried};

/// The bytes of an ID3v1 tag.
pub const ID3V1_LEN: usize = 128;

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

  /// Sets the genre's index in ID3v1's list (consuming builder).
  #[must_use]
  pub const fn with_genre(mut self, genre: u8) -> Self {
    self.genre = Some(genre);
    self
  }

  /// The tag's 128 bytes, each field's loss added to `report`.
  pub(crate) fn encode(&self, report: &mut Report) -> [u8; ID3V1_LEN] {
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
      let (cut, respelled) = latin1(&mut tag[at..at + len], text);
      if cut {
        report.push(Uncarried::Id3v1Cut { field });
      }
      if respelled {
        report.push(Uncarried::Id3v1Respelled { field });
      }
    }
    if let Some(track) = self.track {
      // Byte 125 stays zero: ID3v1.1's mark.
      tag[126] = track.get();
    }
    tag[127] = self.genre.unwrap_or(0xFF);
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

#[cfg(test)]
mod tests {
  use super::*;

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
      .encode(&mut report);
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
    let tag = Id3v1::new().with_title(thirty).encode(&mut report);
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
      .encode(&mut report);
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
}
