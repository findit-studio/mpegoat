//! The CRC-16 of the LAME tag: over the audio, and over the tag itself.
//!
//! It is CRC-16/ARC — the polynomial x¹⁶ + x¹⁵ + x² + 1 bit-reflected
//! (`0xA001`), a start of zero, no final xor — as LAME's `CRC_update_lookup`
//! computes it (`libmp3lame/VbrTag.c`) and FFmpeg's `AV_CRC_16_ANSI_LE`
//! (`libavformat/mp3enc.c` 363, 465 in FFmpeg 9.0.1). Its check value, of
//! the nine bytes `123456789`, is `0xBB3D`.
//!
//! [`crc16`] continues a checksum over more bytes, so a stream is summed
//! frame by frame as it is written, in no memory of its own.
//!
//! # Slicing by eight
//!
//! [`crc16`] reads eight bytes a step and looks each up in a table of its
//! own — eight tables of 256 checksums, four kibibytes, computed at
//! compile time from the polynomial — and the last bytes short of eight
//! one table a byte, as LAME does ([`bytewise`]). It is the same code on
//! every target.

/// The polynomial x¹⁶ + x¹⁵ + x² + 1 without its leading term,
/// bit-reflected: what a byte-wise or bit-wise update xors in.
const POLY_REFLECTED: u16 = 0xA001;

/// The slicing's tables: `TABLES[k][b]` is the checksum of the byte `b`
/// followed by `k` zero bytes. Four kibibytes.
static TABLES: [[u16; 256]; 8] = tables();

const fn tables() -> [[u16; 256]; 8] {
  let mut tables = [[0u16; 256]; 8];
  let mut byte = 0;
  while byte < 256 {
    let mut crc = byte as u16;
    let mut bit = 0;
    while bit < 8 {
      crc = if crc & 1 != 0 {
        (crc >> 1) ^ POLY_REFLECTED
      } else {
        crc >> 1
      };
      bit += 1;
    }
    tables[0][byte] = crc;
    byte += 1;
  }
  let mut k = 1;
  while k < 8 {
    let mut byte = 0;
    while byte < 256 {
      let before = tables[k - 1][byte];
      tables[k][byte] = (before >> 8) ^ tables[0][(before & 0xFF) as usize];
      byte += 1;
    }
    k += 1;
  }
  tables
}

/// Continues the checksum `crc` over `bytes`: slicing by eight, then a
/// byte at a time. A checksum starts at zero.
pub fn crc16(mut crc: u16, bytes: &[u8]) -> u16 {
  let mut chunks = bytes.chunks_exact(8);
  for chunk in &mut chunks {
    let low = crc ^ u16::from_le_bytes([chunk[0], chunk[1]]);
    crc = TABLES[7][(low & 0xFF) as usize]
      ^ TABLES[6][(low >> 8) as usize]
      ^ TABLES[5][chunk[2] as usize]
      ^ TABLES[4][chunk[3] as usize]
      ^ TABLES[3][chunk[4] as usize]
      ^ TABLES[2][chunk[5] as usize]
      ^ TABLES[1][chunk[6] as usize]
      ^ TABLES[0][chunk[7] as usize];
  }
  bytewise(crc, chunks.remainder())
}

/// Continues the checksum `crc` over `bytes` a byte at a time, by one
/// table: LAME's `CRC_update_lookup`. The benchmark's baseline.
pub fn bytewise(mut crc: u16, bytes: &[u8]) -> u16 {
  for &byte in bytes {
    crc = (crc >> 8) ^ TABLES[0][((crc ^ byte as u16) & 0xFF) as usize];
  }
  crc
}

#[cfg(test)]
mod tests {
  use std::vec::Vec;

  use proptest::prelude::*;

  use super::*;

  /// The definition: a bit at a time, with no table.
  fn bitwise(mut crc: u16, bytes: &[u8]) -> u16 {
    for &byte in bytes {
      crc ^= byte as u16;
      for _ in 0..8 {
        crc = if crc & 1 != 0 {
          (crc >> 1) ^ POLY_REFLECTED
        } else {
          crc >> 1
        };
      }
    }
    crc
  }

  /// Bytes of no pattern, the same on every run.
  fn noise(len: usize, mut seed: u32) -> Vec<u8> {
    (0..len)
      .map(|_| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
      })
      .collect()
  }

  /// The lengths the laws walk: every one to 300 — each remainder of
  /// eight, many times over — and the frames a writer sums, or, under
  /// Miri, enough of them to meet every remainder.
  fn lengths() -> impl Iterator<Item = usize> {
    let step = if cfg!(miri) { 7 } else { 1 };
    let longer: &[usize] = if cfg!(miri) {
      &[417, 1441]
    } else {
      &[417, 1440, 1441, 4096 + 5]
    };
    (0..=300).step_by(step).chain(longer.iter().copied())
  }

  /// **C1 — the checksum is CRC-16/ARC.** Its check value, of the nine
  /// bytes `123456789`, is `0xBB3D`, by the definition, by one table a
  /// byte and by slicing by eight; and a checksum continued over two
  /// runs is the checksum of them joined.
  #[test]
  fn c1_the_checksum_is_crc16_arc() {
    let roads: [fn(u16, &[u8]) -> u16; 3] = [bitwise, bytewise, crc16];
    for road in roads {
      assert_eq!(road(0, b"123456789"), 0xBB3D);
      assert_eq!(road(0, b""), 0);
      let joined = road(0, b"123456789abcdefghijklmnopqrstuvwxyz");
      let (first, second) = b"123456789abcdefghijklmnopqrstuvwxyz".split_at(13);
      assert_eq!(road(road(0, first), second), joined);
    }
  }

  /// **C2 — the checksum is the definition's, over every length and
  /// alignment.** Slicing by eight and one table a byte, each from a
  /// start of zero and from a checksum already begun, over runs of every
  /// length to 300 bytes and some longer, at each of sixteen alignments
  /// of the buffer.
  #[test]
  fn c2_the_checksum_is_the_definitions() {
    let data = noise(4096 + 5 + 16, 0x9E37_79B9);
    let alignments = if cfg!(miri) { 2 } else { 16 };
    for len in lengths() {
      for align in 0..alignments {
        let bytes = &data[align..align + len];
        let starts: &[u16] = if cfg!(miri) {
          &[0, 0x1D0F]
        } else {
          &[0, 0xFFFF, 0x1D0F, 0x8005]
        };
        for &start in starts {
          let expected = bitwise(start, bytes);
          assert_eq!(crc16(start, bytes), expected, "crc16, {len} at {align}");
          assert_eq!(
            bytewise(start, bytes),
            expected,
            "bytewise, {len} at {align}"
          );
        }
      }
    }
  }

  proptest! {
    #![proptest_config(ProptestConfig {
      cases: if cfg!(miri) { 4 } else { 512 },
      failure_persistence: None,
      ..ProptestConfig::default()
    })]

    /// **C3 — of any bytes, from any start, cut anywhere, the checksum is
    /// the definition's.** Any run of bytes to two thousand, from any
    /// checksum already begun: slicing by eight and one table a byte
    /// answer as the definition does; and the run cut into any pieces and
    /// summed piece by piece — as a writer sums a stream's frames — is the
    /// run summed whole.
    #[test]
    fn c3_any_bytes_cut_anywhere_sum_to_the_definitions_answer(
      bytes in proptest::collection::vec(any::<u8>(), 0..if cfg!(miri) { 200 } else { 2000 }),
      start in any::<u16>(),
      cuts in proptest::collection::vec(any::<prop::sample::Index>(), 0..8),
    ) {
      let expected = bitwise(start, &bytes);
      prop_assert_eq!(crc16(start, &bytes), expected);
      prop_assert_eq!(bytewise(start, &bytes), expected);
      let mut cuts: Vec<usize> = cuts.iter().map(|cut| cut.index(bytes.len() + 1)).collect();
      cuts.sort_unstable();
      let (mut sum, mut from) = (start, 0);
      for cut in cuts.into_iter().chain([bytes.len()]) {
        sum = crc16(sum, &bytes[from..cut]);
        from = cut;
      }
      prop_assert_eq!(sum, expected);
    }
  }
}
