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
//! ExifTool reads them as written, and libmpg123 hands them to an
//! application as they are, beside any ID3v2 tag (`mpg123_id3`, mpg123
//! 1.34.1) — the charset and the genre's name are the application's.

use core::num::NonZeroU8;

use crate::report::{Id3v1Field, Report, Uncarried};

/// The last genre of FFmpeg's list, and of Winamp's (`ID3v1_GENRE_MAX`,
/// `libavformat/id3v1.h` in FFmpeg 9.0.1): FFmpeg reads a genre past it
/// as none.
pub const GENRE_MAX: u8 = 191;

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

  /// Sets the genre's index in ID3v1's list (consuming builder): 255
  /// for none. FFmpeg's list ends at 191 ([`GENRE_MAX`]); a genre past it
  /// FFmpeg reads as none, and is reported where FFmpeg reads the tag
  /// ([`Uncarried::Id3v1Misread`]).
  #[must_use]
  pub const fn with_genre(mut self, genre: u8) -> Self {
    self.genre = Some(genre);
    self
  }

  /// The tag's 128 bytes, each field's loss added to `report` — and,
  /// where `ffmpeg_reads` it, as FFmpeg does where the ID3v2 tag gives it
  /// no text, what FFmpeg reads otherwise; where it does not, that FFmpeg
  /// reads none of what it would have.
  pub(crate) fn encode(&self, report: &mut Report, ffmpeg_reads: bool) -> [u8; ID3V1_LEN] {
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
      if ffmpeg_reads && misread(place) {
        report.push(Uncarried::Id3v1Misread { field });
      }
    }
    if let Some(track) = self.track {
      // Byte 125 stays zero: ID3v1.1's mark.
      tag[126] = track.get();
    }
    tag[127] = self.genre.unwrap_or(0xFF);
    if ffmpeg_reads && (GENRE_MAX + 1..0xFF).contains(&tag[127]) {
      report.push(Uncarried::Id3v1Misread {
        field: Id3v1Field::Genre,
      });
    }
    if !ffmpeg_reads && ffmpeg_takes_any(&tag) {
      report.push(Uncarried::Id3v1Unread);
    }
    tag
  }
}

/// Whether FFmpeg takes anything of the tag `tag` where it reads it
/// (`parse_tag`, `libavformat/id3v1.c` 256–277 in FFmpeg 9.0.1): a field
/// of a byte other than a space before its first zero, a track number —
/// ID3v1.1's zero, then a byte that is not — or a genre within its list.
fn ffmpeg_takes_any(tag: &[u8; ID3V1_LEN]) -> bool {
  let text = [(3, 30), (33, 30), (63, 30), (93, 4), (97, 30)]
    .into_iter()
    .any(|(at, len)| {
      tag[at..at + len]
        .iter()
        .take_while(|&&byte| byte != 0)
        .any(|&byte| byte != b' ')
    });
  text || (tag[125] == 0 && tag[126] != 0) || tag[127] <= GENRE_MAX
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

/// Whether FFmpeg reads the field `place` otherwise than it is written:
/// it copies the bytes to the first zero into its UTF-8 metadata as they
/// are, and drops the spaces they end with (`get_string`,
/// `libavformat/id3v1.c` 221–248 in FFmpeg 9.0.1) — so a byte past ASCII,
/// or a last byte that is a space, is read otherwise.
fn misread(place: &[u8]) -> bool {
  let end = place
    .iter()
    .position(|&byte| byte == 0)
    .unwrap_or(place.len());
  let written = &place[..end];
  !written.is_ascii() || written.last() == Some(&b' ')
}

#[cfg(test)]
mod tests {
  use std::{string::String, vec::Vec};

  use proptest::prelude::*;

  use super::*;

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
    /// order; and, where FFmpeg reads the tag, as misread exactly where
    /// a byte written is past ASCII or the last is a space, and the genre
    /// exactly where it is 192 to 254, past FFmpeg's list and not none;
    /// where it does not, the tag as unread exactly where a field holds a
    /// byte other than a space, or there is a track, or a genre within
    /// the list.
    #[test]
    fn t3_every_tag_is_its_fields_and_its_losses(
      texts in proptest::array::uniform5(text()),
      track in proptest::option::of(1u8..=255),
      genre in proptest::option::of(any::<u8>()),
      ffmpeg_reads in any::<bool>(),
    ) {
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
      let bytes = tag.encode(&mut report, ffmpeg_reads);

      prop_assert_eq!(&bytes[..3], b"TAG");
      let places = [
        (Id3v1Field::Title, 3, 30),
        (Id3v1Field::Artist, 33, 30),
        (Id3v1Field::Album, 63, 30),
        (Id3v1Field::Year, 93, 4),
        (Id3v1Field::Comment, 97, if track.is_some() { 28 } else { 30 }),
      ];
      let mut losses = Vec::new();
      let mut held = track.is_some() || genre.is_some_and(|genre| genre <= 191);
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
        if ffmpeg_reads && (expected.iter().any(|&byte| byte >= 0x80) || expected.last() == Some(&b' ')) {
          losses.push(Uncarried::Id3v1Misread { field });
        }
        held |= expected.iter().any(|&byte| byte != b' ');
      }
      if ffmpeg_reads && genre.is_some_and(|genre| (192..=254).contains(&genre)) {
        losses.push(Uncarried::Id3v1Misread { field: Id3v1Field::Genre });
      }
      if !ffmpeg_reads && held {
        losses.push(Uncarried::Id3v1Unread);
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
      .encode(&mut report, false);
    // Beside ID3v2 text, FFmpeg reads none of it: that alone is reported.
    assert_eq!(report.uncarried(), [Uncarried::Id3v1Unread]);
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
    let tag = Id3v1::new().with_title(thirty).encode(&mut report, true);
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
      .encode(&mut report, true);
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

  /// **T4 — a field FFmpeg reads otherwise is reported by its name, where
  /// FFmpeg reads the tag.** A character past ASCII — written as its one
  /// ISO-8859-1 byte, which FFmpeg's UTF-8 metadata holds as no character
  /// — and spaces at a field's end, which FFmpeg drops, a field of spaces
  /// alone with them; not a space within, nor a field FFmpeg does not
  /// read as the ID3v2 tag gives it text.
  #[test]
  fn t4_a_field_ffmpeg_reads_otherwise_is_reported_by_its_name() {
    let tag = Id3v1::new()
      .with_title("Déjà vu")
      .with_artist("hello  ")
      .with_album("ÿ")
      .with_year("    ")
      .with_comment("two words");
    let mut report = Report::new();
    let bytes = tag.encode(&mut report, true);
    assert_eq!(&bytes[3..10], b"D\xE9j\xE0 vu");
    assert_eq!(&bytes[33..40], b"hello  ");
    assert_eq!(
      report.uncarried(),
      [
        Uncarried::Id3v1Misread {
          field: Id3v1Field::Title
        },
        Uncarried::Id3v1Misread {
          field: Id3v1Field::Artist
        },
        Uncarried::Id3v1Misread {
          field: Id3v1Field::Album
        },
        Uncarried::Id3v1Misread {
          field: Id3v1Field::Year
        },
      ]
    );
    let mut report = Report::new();
    assert_eq!(tag.encode(&mut report, false), bytes);
    assert_eq!(report.uncarried(), [Uncarried::Id3v1Unread]);
  }

  /// **T5 — an ID3v1 tag FFmpeg reads none of, beside ID3v2 text, is
  /// reported where it holds anything FFmpeg would have read.** A field
  /// of a byte other than a space, a track, a genre within FFmpeg's list
  /// — each alone; not a tag of empty fields, of fields of spaces, and of
  /// no genre or one past the list; and nothing of it where FFmpeg reads
  /// the tag. A comment's last two bytes are its own where no track is
  /// written: 28 spaces then `ab` is held, 28 spaces alone not.
  #[test]
  fn t5_a_tag_ffmpeg_reads_none_of_is_reported() {
    let unread = |tag: Id3v1<'_>, ffmpeg_reads: bool| {
      let mut report = Report::new();
      tag.encode(&mut report, ffmpeg_reads);
      report.uncarried().contains(&Uncarried::Id3v1Unread)
    };
    // 28 spaces, then the two bytes ID3v1.1 gives the track.
    const SPACED: &str = "                            ab";
    assert_eq!(SPACED.find('a'), Some(28));
    let held = [
      Id3v1::new().with_comment(SPACED),
      Id3v1::new().with_title("Only in v1"),
      Id3v1::new().with_artist(" x"),
      Id3v1::new().with_album("x "),
      Id3v1::new().with_year("1999"),
      Id3v1::new().with_comment("c"),
      Id3v1::new().with_track(NonZeroU8::new(1).unwrap()),
      Id3v1::new().with_genre(0),
      Id3v1::new().with_genre(GENRE_MAX),
    ];
    for tag in held {
      assert!(unread(tag, false), "{tag:?}");
      assert!(!unread(tag, true), "{tag:?}");
    }
    let empty = [
      Id3v1::new(),
      Id3v1::new().with_comment(SPACED.split_at(28).0),
      Id3v1::new().with_title("   ").with_year("    "),
      Id3v1::new().with_genre(GENRE_MAX + 1),
      Id3v1::new().with_genre(0xFF),
    ];
    for tag in empty {
      assert!(!unread(tag, false), "{tag:?}");
    }
  }
}
