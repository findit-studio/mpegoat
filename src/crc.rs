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
//! # Two roads, one answer
//!
//! | road | where | how |
//! |---|---|---|
//! | [`Backend::Scalar`] | every target | slicing by eight: eight table lookups for eight bytes ([`scalar`]) |
//! | [`Backend::Pclmulqdq`] | x86-64 with PCLMULQDQ and SSSE3 | folding by carry-less multiplication, 64 bytes a step |
//! | [`Backend::Pmull`] | AArch64 with PMULL (`aes`), little-endian | the same folding |
//!
//! [`crc16`] takes the fastest the CPU has ([`backend`]): asked at run time
//! with `std`, read from the target's compile-time features without it. A
//! run under 16 bytes takes the scalar road on every CPU, as the folding
//! needs one whole block. Building with `--cfg mpegoat_force_scalar` holds
//! every call to the scalar road. Law C2 holds the two roads to one answer
//! over every length and alignment.
//!
//! **What the folding gains is a part of the sum, not a faster muxer.**
//! `benches/crc16.rs` measures the two roads over one buffer, where the
//! folding is three to thirteen times the scalar road; `benches/writer.rs`
//! measures a frame through the writer, where that is a tenth to a fifth
//! of a microsecond a frame — some 40 ns against some 165 ns for a
//! 128 kbit/s frame on an Apple M4 Pro — and two or three hundredths of a
//! second over an hour of audio. An encoder spends about a thousand
//! times that on the same frame (LAME some 180 µs, on the same machine),
//! and a write to a file hides it.
//!
//! Under Miri the x86-64 folding runs wherever the target's features hold
//! it (`-C target-feature=+pclmulqdq,+ssse3`), which is how its `unsafe`
//! is checked on a machine that is not one; Miri has no PMULL, so there
//! the AArch64 folding is held off, and the folding in portable
//! arithmetic the laws keep (`simd::soft`) stands for it.
//!
//! # The folding
//!
//! A bit-reflected CRC reads a message as a polynomial over GF(2) whose
//! first byte's lowest bit is its highest coefficient, and is the
//! remainder of that polynomial times x¹⁶ by P. A 128-bit register holds
//! sixteen bytes as they lie in memory, bit `b` the coefficient of
//! x^(127 − b). Multiplying two such 64-bit halves without carries gives
//! their product times x, so each constant is the bit reversal of
//! x^(n − 1) mod P for a multiplication by x^n mod P
//! (Gopal and others, *Fast CRC Computation for Generic Polynomials Using
//! PCLMULQDQ Instruction*, Intel, 2009). A register `S` is carried over the
//! next block `D` as `S·x¹²⁸ + D`: its high-degree half times
//! x¹⁹² mod P, its low-degree half times x¹²⁸ mod P, and `D` — still 128
//! bits, congruent mod P. Four registers fold side by side, 512 bits
//! ahead, then into one. A last run short of a block is folded by
//! splitting the register and the run at the last sixteen bytes
//! (`shuffles`). The one register left is reduced by three more folds —
//! to 80 bits, 48, then 32 — and a Barrett reduction, with no table
//! (`reduce`): the tables are the scalar road's, and a frame is summed
//! once every 26 ms of audio, by when they have left the cache.
//!
//! Every constant is computed at compile time from the polynomial
//! (`x_pow_mod`, `quotient`), none written down.

/// The polynomial x¹⁶ + x¹⁵ + x² + 1, bit `j` its coefficient of x^j: what
/// the folding's constants are computed from, where there is a folding.
#[cfg(any(
  test,
  all(target_arch = "x86_64", not(mpegoat_force_scalar)),
  all(
    target_arch = "aarch64",
    target_endian = "little",
    not(mpegoat_force_scalar),
    not(miri)
  )
))]
const POLY: u32 = 0x1_8005;

/// The bytes of one register of the folding: a run shorter than this is
/// the scalar road's on every CPU.
const BLOCK: usize = 16;

/// The same polynomial without its leading term, bit-reflected: what a
/// byte-wise or bit-wise update xors in.
const POLY_REFLECTED: u16 = 0xA001;

/// The scalar road's tables: `TABLES[k][b]` is the checksum of the byte `b`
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

/// The road [`crc16`] takes on this CPU ([`backend`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Backend {
  /// Slicing by eight, on every target.
  Scalar,
  /// Folding by `PCLMULQDQ`, on x86-64.
  Pclmulqdq,
  /// Folding by `PMULL`, on AArch64.
  Pmull,
}

/// The road [`crc16`] takes on this CPU for a run of 16 bytes or more: the
/// carry-less multiply where the CPU has one, else the scalar road. With
/// `std` the CPU is asked at run time; without it the answer is the
/// target's compile-time features. `--cfg mpegoat_force_scalar` answers
/// [`Backend::Scalar`] everywhere.
#[allow(unreachable_code)]
pub fn backend() -> Backend {
  #[cfg(all(target_arch = "x86_64", not(mpegoat_force_scalar), feature = "std"))]
  if std::arch::is_x86_feature_detected!("pclmulqdq")
    && std::arch::is_x86_feature_detected!("ssse3")
  {
    return Backend::Pclmulqdq;
  }
  #[cfg(all(
    target_arch = "x86_64",
    not(mpegoat_force_scalar),
    not(feature = "std"),
    target_feature = "pclmulqdq",
    target_feature = "ssse3"
  ))]
  {
    return Backend::Pclmulqdq;
  }
  #[cfg(all(
    target_arch = "aarch64",
    target_endian = "little",
    not(mpegoat_force_scalar),
    not(miri),
    feature = "std"
  ))]
  if std::arch::is_aarch64_feature_detected!("aes") {
    return Backend::Pmull;
  }
  #[cfg(all(
    target_arch = "aarch64",
    target_endian = "little",
    not(mpegoat_force_scalar),
    not(miri),
    not(feature = "std"),
    target_feature = "aes",
    target_feature = "neon"
  ))]
  {
    return Backend::Pmull;
  }
  Backend::Scalar
}

/// Continues the checksum `crc` over `bytes`, by the fastest road the CPU
/// has ([`backend`]). A checksum starts at zero.
#[inline]
#[allow(unsafe_code)]
pub fn crc16(crc: u16, bytes: &[u8]) -> u16 {
  if bytes.len() < BLOCK {
    return scalar(crc, bytes);
  }
  match backend() {
    // SAFETY: `backend` answers `Pclmulqdq` only where the CPU has
    // PCLMULQDQ and SSSE3 — asked at run time, or held by the target's
    // features — which, with x86-64's own SSE2, is every feature the
    // function is compiled with.
    #[cfg(all(target_arch = "x86_64", not(mpegoat_force_scalar)))]
    Backend::Pclmulqdq => unsafe { simd::x86_64::crc16(crc, bytes) },
    // SAFETY: `backend` answers `Pmull` only where the CPU has `aes`,
    // which holds PMULL — asked at run time, or held by the target's
    // features — and NEON is AArch64's own.
    #[cfg(all(
      target_arch = "aarch64",
      target_endian = "little",
      not(mpegoat_force_scalar),
      not(miri)
    ))]
    Backend::Pmull => unsafe { simd::aarch64::crc16(crc, bytes) },
    _ => scalar(crc, bytes),
  }
}

/// Continues the checksum `crc` over `bytes` on the scalar road: slicing by
/// eight, then a byte at a time. The answer every other road is held to.
pub fn scalar(mut crc: u16, bytes: &[u8]) -> u16 {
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

/// The folding's arithmetic and its two instruction sets: compiled where
/// one of the two is, and for the laws.
#[cfg(any(
  test,
  all(target_arch = "x86_64", not(mpegoat_force_scalar)),
  all(
    target_arch = "aarch64",
    target_endian = "little",
    not(mpegoat_force_scalar),
    not(miri)
  )
))]
mod simd {
  use super::POLY;

  /// x^`n` mod P, bit `j` the coefficient of x^j.
  pub(super) const fn x_pow_mod(n: u32) -> u64 {
    let mut r: u32 = 1;
    let mut i = 0;
    while i < n {
      r <<= 1;
      if r & 0x1_0000 != 0 {
        r ^= POLY;
      }
      i += 1;
    }
    r as u64
  }

  /// The quotient of x^`n` by P, bit `j` the coefficient of x^j: Barrett's
  /// constant.
  pub(super) const fn quotient(n: u32) -> u64 {
    let mut q: u64 = 0;
    let mut r: u32 = 0;
    // Long division of the one term x^n, from its highest coefficient.
    let mut i = n as i64;
    while i >= 0 {
      r = (r << 1) | (i == n as i64) as u32;
      q <<= 1;
      if r & 0x1_0000 != 0 {
        r ^= POLY;
        q |= 1;
      }
      i -= 1;
    }
    q
  }

  /// The constant a reflected register is multiplied by, without carries,
  /// to multiply what it holds by x^`n` mod P: the bit reversal of
  /// x^(`n` − 1) mod P, as the multiplication itself gives one x.
  pub(super) const fn fold_by(n: u32) -> u64 {
    x_pow_mod(n - 1).reverse_bits()
  }

  /// Folding four registers ahead: the high-degree half over 512 + 64 bits.
  pub(super) const K512_LO: u64 = fold_by(512 + 64);
  /// Folding four registers ahead: the low-degree half over 512 bits.
  pub(super) const K512_HI: u64 = fold_by(512);
  /// Folding one register ahead: the high-degree half over 128 + 64 bits.
  pub(super) const K128_LO: u64 = fold_by(128 + 64);
  /// Folding one register ahead: the low-degree half over 128 bits.
  pub(super) const K128_HI: u64 = fold_by(128);
  /// The reduction's first fold: the high-degree half over 64 + 16 bits.
  const K80: u64 = fold_by(64 + 16);
  /// The reduction's second fold: the top 32 of 80 bits over 48.
  const K48: u64 = fold_by(48);
  /// The reduction's third fold: the top 16 of 48 bits over 32.
  const K32: u64 = fold_by(32);
  /// Barrett's constant, the quotient of x³² by P, bit-reflected.
  const MU: u64 = quotient(32).reverse_bits();
  /// P itself, bit-reflected.
  const P: u64 = (POLY as u64).reverse_bits();

  /// The byte shuffles a last run short of a block is folded by. Sixteen
  /// indices read at offset `n` move a register's first `n` bytes to its
  /// end, the rest zero; read at offset `16 + n` they move its last
  /// `16 − n` bytes to its start, the rest `0x80` — an index both
  /// `PSHUFB` and `TBL` answer zero for, and whose sign is the mask of
  /// the bytes the run's own fill.
  pub(super) const SHUFFLES: [u8; 48] = shuffles();

  const fn shuffles() -> [u8; 48] {
    let mut table = [0x80u8; 48];
    let mut i = 0;
    while i < 16 {
      table[16 + i] = i as u8;
      i += 1;
    }
    table
  }

  /// Reduces one register — `lo` its first eight bytes, the high-degree
  /// half, and `hi` its last — to the checksum: what it holds, times x¹⁶,
  /// mod P. `clmul` multiplies two 64-bit halves without carries.
  ///
  /// Three folds bring the 128 bits to 80, 48 and 32, each by multiplying
  /// the bits above the mark by the power of x they stand at, mod P; then
  /// Barrett's reduction takes the 32 to 16: the quotient's estimate from
  /// the high sixteen and ⌊x³² ÷ P⌋, and the remainder as the low sixteen
  /// less that quotient times P.
  #[inline(always)]
  pub(super) fn reduce(lo: u64, hi: u64, clmul: impl Fn(u64, u64) -> u128) -> u16 {
    // 128 bits to 80: the high-degree half times x^80, beside the
    // low-degree half times x^16.
    let v = clmul(lo, K80) ^ ((hi as u128) << 48);
    // 80 bits to 48: degrees 79 to 48 times x^48.
    let v = clmul((v >> 16) as u64, K48) ^ (v & !((1u128 << 80) - 1));
    // 48 bits to 32: degrees 47 to 32 times x^32.
    let v = clmul((v >> 32) as u64, K32) ^ (v & !((1u128 << 96) - 1));
    // Barrett: degrees 31 to 16 times the quotient of x^32 by P, its
    // degrees 32 to 17 the quotient of what is held by P.
    let q = (clmul((v >> 48) as u64, MU) >> 47) as u64;
    // What is held, less the quotient times P: the low sixteen degrees.
    ((v >> 112) ^ (clmul(q, P) >> 111)) as u16
  }

  #[cfg(all(target_arch = "x86_64", not(mpegoat_force_scalar)))]
  pub(super) mod x86_64 {
    use core::arch::x86_64::{
      __m128i, _mm_and_si128, _mm_andnot_si128, _mm_clmulepi64_si128, _mm_cmpgt_epi8,
      _mm_cvtsi32_si128, _mm_cvtsi128_si64, _mm_or_si128, _mm_set_epi64x, _mm_setzero_si128,
      _mm_shuffle_epi8, _mm_unpackhi_epi64, _mm_xor_si128,
    };

    use super::{super::BLOCK, K128_HI, K128_LO, K512_HI, K512_LO, SHUFFLES, reduce};

    /// Sixteen bytes as a register, as they lie in memory.
    #[inline]
    #[target_feature(enable = "pclmulqdq,ssse3")]
    fn load(bytes: &[u8]) -> __m128i {
      let (lo, hi) = bytes[..BLOCK].split_at(8);
      // Both halves are eight bytes, by the slice above.
      let lo = i64::from_le_bytes([lo[0], lo[1], lo[2], lo[3], lo[4], lo[5], lo[6], lo[7]]);
      let hi = i64::from_le_bytes([hi[0], hi[1], hi[2], hi[3], hi[4], hi[5], hi[6], hi[7]]);
      _mm_set_epi64x(hi, lo)
    }

    /// `x` carried ahead by the distance `k` holds, and `next` beside it.
    #[inline]
    #[target_feature(enable = "pclmulqdq,ssse3")]
    fn fold(x: __m128i, k: __m128i, next: __m128i) -> __m128i {
      let lo = _mm_clmulepi64_si128(x, k, 0x00);
      let hi = _mm_clmulepi64_si128(x, k, 0x11);
      _mm_xor_si128(_mm_xor_si128(lo, hi), next)
    }

    /// Two 64-bit halves multiplied without carries.
    #[inline]
    #[target_feature(enable = "pclmulqdq,ssse3")]
    fn clmul(a: u64, b: u64) -> u128 {
      let product = _mm_clmulepi64_si128(
        _mm_set_epi64x(0, a as i64),
        _mm_set_epi64x(0, b as i64),
        0x00,
      );
      let lo = _mm_cvtsi128_si64(product) as u64;
      let hi = _mm_cvtsi128_si64(_mm_unpackhi_epi64(product, product)) as u64;
      ((hi as u128) << 64) | lo as u128
    }

    /// Continues `crc` over `bytes`, sixteen or more, by `PCLMULQDQ`.
    ///
    /// Every load is a bounds-checked slice read, so the function holds no
    /// memory unsafety of its own: it is `unsafe` to call only for the
    /// instructions it is compiled with, which the CPU must have.
    #[target_feature(enable = "pclmulqdq,ssse3")]
    pub(in super::super) fn crc16(crc: u16, bytes: &[u8]) -> u16 {
      debug_assert!(bytes.len() >= BLOCK);
      let k128 = _mm_set_epi64x(K128_HI as i64, K128_LO as i64);
      // The checksum so far is the first two bytes' to carry.
      let mut x = _mm_xor_si128(load(bytes), _mm_cvtsi32_si128(crc as i32));
      let mut rest = &bytes[BLOCK..];

      if rest.len() >= 3 * BLOCK {
        let k512 = _mm_set_epi64x(K512_HI as i64, K512_LO as i64);
        let (mut x1, mut x2, mut x3) = (load(rest), load(&rest[BLOCK..]), load(&rest[2 * BLOCK..]));
        rest = &rest[3 * BLOCK..];
        let mut blocks = rest.chunks_exact(4 * BLOCK);
        for block in &mut blocks {
          x = fold(x, k512, load(block));
          x1 = fold(x1, k512, load(&block[BLOCK..]));
          x2 = fold(x2, k512, load(&block[2 * BLOCK..]));
          x3 = fold(x3, k512, load(&block[3 * BLOCK..]));
        }
        rest = blocks.remainder();
        x = fold(x, k128, x1);
        x = fold(x, k128, x2);
        x = fold(x, k128, x3);
      }

      let mut blocks = rest.chunks_exact(BLOCK);
      for block in &mut blocks {
        x = fold(x, k128, load(block));
      }
      let n = blocks.remainder().len();
      if n != 0 {
        // The register and the run are 16 + n bytes: the first n are
        // carried a block ahead, over the last sixteen — the register's
        // rest, then the run, read from the input's last sixteen bytes.
        let tail = load(&bytes[bytes.len() - BLOCK..]);
        let first = _mm_shuffle_epi8(x, load(&SHUFFLES[n..]));
        let rest_at = load(&SHUFFLES[BLOCK + n..]);
        let run = _mm_cmpgt_epi8(_mm_setzero_si128(), rest_at);
        let last = _mm_or_si128(
          _mm_andnot_si128(run, _mm_shuffle_epi8(x, rest_at)),
          _mm_and_si128(run, tail),
        );
        x = fold(first, k128, last);
      }

      let lo = _mm_cvtsi128_si64(x) as u64;
      let hi = _mm_cvtsi128_si64(_mm_unpackhi_epi64(x, x)) as u64;
      reduce(lo, hi, |a, b| clmul(a, b))
    }
  }

  #[cfg(all(
    target_arch = "aarch64",
    target_endian = "little",
    not(mpegoat_force_scalar),
    not(miri)
  ))]
  pub(super) mod aarch64 {
    use core::arch::aarch64::{
      uint8x16_t, vandq_u8, vbicq_u8, vcltzq_s8, vcombine_u64, vcreate_u64, veorq_u8,
      vgetq_lane_u64, vmull_p64, vorrq_u8, vqtbl1q_u8, vreinterpretq_s8_u8, vreinterpretq_u8_p128,
      vreinterpretq_u8_u64, vreinterpretq_u64_u8,
    };

    use super::{super::BLOCK, K128_HI, K128_LO, K512_HI, K512_LO, SHUFFLES, reduce};

    /// Sixteen bytes as a register, as they lie in memory.
    #[inline]
    #[target_feature(enable = "neon,aes")]
    fn load(bytes: &[u8]) -> uint8x16_t {
      let (lo, hi) = bytes[..BLOCK].split_at(8);
      // Both halves are eight bytes, by the slice above.
      let lo = u64::from_le_bytes([lo[0], lo[1], lo[2], lo[3], lo[4], lo[5], lo[6], lo[7]]);
      let hi = u64::from_le_bytes([hi[0], hi[1], hi[2], hi[3], hi[4], hi[5], hi[6], hi[7]]);
      vreinterpretq_u8_u64(vcombine_u64(vcreate_u64(lo), vcreate_u64(hi)))
    }

    /// `x` carried ahead by the distance the two constants hold, and `next`
    /// beside it.
    #[inline]
    #[target_feature(enable = "neon,aes")]
    fn fold(x: uint8x16_t, k_lo: u64, k_hi: u64, next: uint8x16_t) -> uint8x16_t {
      let halves = vreinterpretq_u64_u8(x);
      let lo = vreinterpretq_u8_p128(vmull_p64(vgetq_lane_u64::<0>(halves), k_lo));
      let hi = vreinterpretq_u8_p128(vmull_p64(vgetq_lane_u64::<1>(halves), k_hi));
      veorq_u8(veorq_u8(lo, hi), next)
    }

    /// Continues `crc` over `bytes`, sixteen or more, by `PMULL`.
    ///
    /// Every load is a bounds-checked slice read, so the function holds no
    /// memory unsafety of its own: it is `unsafe` to call only for the
    /// instructions it is compiled with, which the CPU must have.
    #[target_feature(enable = "neon,aes")]
    pub(in super::super) fn crc16(crc: u16, bytes: &[u8]) -> u16 {
      debug_assert!(bytes.len() >= BLOCK);
      // The checksum so far is the first two bytes' to carry.
      let start = vreinterpretq_u8_u64(vcombine_u64(vcreate_u64(crc as u64), vcreate_u64(0)));
      let mut x = veorq_u8(load(bytes), start);
      let mut rest = &bytes[BLOCK..];

      if rest.len() >= 3 * BLOCK {
        let (mut x1, mut x2, mut x3) = (load(rest), load(&rest[BLOCK..]), load(&rest[2 * BLOCK..]));
        rest = &rest[3 * BLOCK..];
        let mut blocks = rest.chunks_exact(4 * BLOCK);
        for block in &mut blocks {
          x = fold(x, K512_LO, K512_HI, load(block));
          x1 = fold(x1, K512_LO, K512_HI, load(&block[BLOCK..]));
          x2 = fold(x2, K512_LO, K512_HI, load(&block[2 * BLOCK..]));
          x3 = fold(x3, K512_LO, K512_HI, load(&block[3 * BLOCK..]));
        }
        rest = blocks.remainder();
        x = fold(x, K128_LO, K128_HI, x1);
        x = fold(x, K128_LO, K128_HI, x2);
        x = fold(x, K128_LO, K128_HI, x3);
      }

      let mut blocks = rest.chunks_exact(BLOCK);
      for block in &mut blocks {
        x = fold(x, K128_LO, K128_HI, load(block));
      }
      let n = blocks.remainder().len();
      if n != 0 {
        // The register and the run are 16 + n bytes: the first n are
        // carried a block ahead, over the last sixteen — the register's
        // rest, then the run, read from the input's last sixteen bytes.
        let tail = load(&bytes[bytes.len() - BLOCK..]);
        let first = vqtbl1q_u8(x, load(&SHUFFLES[n..]));
        let rest_at = load(&SHUFFLES[BLOCK + n..]);
        let run = vcltzq_s8(vreinterpretq_s8_u8(rest_at));
        let last = vorrq_u8(vbicq_u8(vqtbl1q_u8(x, rest_at), run), vandq_u8(tail, run));
        x = fold(first, K128_LO, K128_HI, last);
      }

      let halves = vreinterpretq_u64_u8(x);
      reduce(
        vgetq_lane_u64::<0>(halves),
        vgetq_lane_u64::<1>(halves),
        |a, b| vmull_p64(a, b),
      )
    }
  }

  #[cfg(test)]
  pub(super) mod soft {
    //! The folding in portable arithmetic, for the laws: the same
    //! registers, constants and steps as the two instruction sets', the
    //! multiplication a loop. It proves the arithmetic on every target,
    //! those among them where the instructions themselves cannot run.

    use super::{super::BLOCK, K128_HI, K128_LO, K512_HI, K512_LO, SHUFFLES, reduce};

    /// Two 64-bit halves multiplied without carries.
    pub(in super::super) fn clmul(a: u64, b: u64) -> u128 {
      let mut product = 0u128;
      let mut bit = 0;
      while bit < 64 {
        if b >> bit & 1 != 0 {
          product ^= (a as u128) << bit;
        }
        bit += 1;
      }
      product
    }

    fn load(bytes: &[u8]) -> u128 {
      let mut block = [0u8; BLOCK];
      block.copy_from_slice(&bytes[..BLOCK]);
      u128::from_le_bytes(block)
    }

    fn fold(x: u128, k_lo: u64, k_hi: u64, next: u128) -> u128 {
      clmul(x as u64, k_lo) ^ clmul((x >> 64) as u64, k_hi) ^ next
    }

    /// `PSHUFB`, and `TBL`: each byte the one its index names, or zero for
    /// an index past the register.
    fn shuffle(x: u128, indices: &[u8]) -> u128 {
      let x = x.to_le_bytes();
      let mut out = [0u8; BLOCK];
      for (out, &index) in out.iter_mut().zip(indices) {
        *out = if index < 16 { x[index as usize] } else { 0 };
      }
      u128::from_le_bytes(out)
    }

    pub(in super::super) fn crc16(crc: u16, bytes: &[u8]) -> u16 {
      assert!(bytes.len() >= BLOCK);
      let mut x = load(bytes) ^ crc as u128;
      let mut rest = &bytes[BLOCK..];
      if rest.len() >= 3 * BLOCK {
        let (mut x1, mut x2, mut x3) = (load(rest), load(&rest[BLOCK..]), load(&rest[2 * BLOCK..]));
        rest = &rest[3 * BLOCK..];
        let mut blocks = rest.chunks_exact(4 * BLOCK);
        for block in &mut blocks {
          x = fold(x, K512_LO, K512_HI, load(block));
          x1 = fold(x1, K512_LO, K512_HI, load(&block[BLOCK..]));
          x2 = fold(x2, K512_LO, K512_HI, load(&block[2 * BLOCK..]));
          x3 = fold(x3, K512_LO, K512_HI, load(&block[3 * BLOCK..]));
        }
        rest = blocks.remainder();
        x = fold(x, K128_LO, K128_HI, x1);
        x = fold(x, K128_LO, K128_HI, x2);
        x = fold(x, K128_LO, K128_HI, x3);
      }
      let mut blocks = rest.chunks_exact(BLOCK);
      for block in &mut blocks {
        x = fold(x, K128_LO, K128_HI, load(block));
      }
      let n = blocks.remainder().len();
      if n != 0 {
        let tail = load(&bytes[bytes.len() - BLOCK..]);
        let first = shuffle(x, &SHUFFLES[n..n + BLOCK]);
        let rest_at = &SHUFFLES[BLOCK + n..2 * BLOCK + n];
        let mut run = [0u8; BLOCK];
        for (run, &index) in run.iter_mut().zip(rest_at) {
          *run = if index & 0x80 != 0 { 0xFF } else { 0 };
        }
        let run = u128::from_le_bytes(run);
        let last = (shuffle(x, rest_at) & !run) | (tail & run);
        x = fold(first, K128_LO, K128_HI, last);
      }
      reduce(x as u64, (x >> 64) as u64, clmul)
    }
  }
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

  /// The lengths the laws walk: every one to 300 — past four blocks of
  /// four registers, with every remainder of a block and of a register —
  /// or, under Miri, enough of them to meet every branch.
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
  /// bytes `123456789`, is `0xBB3D`, by every road; and a checksum
  /// continued over two runs is the checksum of them joined.
  #[test]
  fn c1_the_checksum_is_crc16_arc() {
    let roads: [fn(u16, &[u8]) -> u16; 4] = [bitwise, bytewise, scalar, crc16];
    for road in roads {
      assert_eq!(road(0, b"123456789"), 0xBB3D);
      assert_eq!(road(0, b""), 0);
      let joined = road(0, b"123456789abcdefghijklmnopqrstuvwxyz");
      let (first, second) = b"123456789abcdefghijklmnopqrstuvwxyz".split_at(13);
      assert_eq!(road(road(0, first), second), joined);
    }
  }

  /// **C2 — every road gives the definition's answer, over every length
  /// and alignment.** The scalar road, the dispatched road — the CPU's
  /// carry-less multiply where it has one — and the folding in portable
  /// arithmetic, each from a start of zero and from a checksum already
  /// begun, over runs of every length to 300 bytes and some longer, at
  /// each of sixteen alignments of the buffer.
  #[test]
  fn c2_every_road_gives_the_definitions_answer() {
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
          assert_eq!(scalar(start, bytes), expected, "scalar, {len} at {align}");
          assert_eq!(
            bytewise(start, bytes),
            expected,
            "bytewise, {len} at {align}"
          );
          assert_eq!(
            crc16(start, bytes),
            expected,
            "{:?}, {len} at {align}",
            backend()
          );
          if len >= BLOCK {
            assert_eq!(
              simd::soft::crc16(start, bytes),
              expected,
              "soft, {len} at {align}"
            );
          }
        }
      }
    }
  }

  /// **C3 — the instruction set the CPU has is the one tested.** Where
  /// this target can fold and nothing holds it to the scalar road, the
  /// dispatcher takes the carry-less multiply, so C2 tested it — and the
  /// function itself, called directly, answers as the definition does.
  /// A target with no folding has no such law.
  #[test]
  #[cfg(all(
    not(mpegoat_force_scalar),
    any(
      target_arch = "x86_64",
      all(target_arch = "aarch64", target_endian = "little", not(miri))
    )
  ))]
  fn c3_the_instruction_set_the_cpu_has_is_the_one_tested() {
    let data = noise(if cfg!(miri) { 300 } else { 2048 }, 0x1234_5678);
    #[cfg(target_arch = "x86_64")]
    if std::arch::is_x86_feature_detected!("pclmulqdq")
      && std::arch::is_x86_feature_detected!("ssse3")
    {
      assert_eq!(backend(), Backend::Pclmulqdq);
      for len in (16..data.len()).step_by(3) {
        // SAFETY: the two features were found just above.
        #[allow(unsafe_code)]
        let folded = unsafe { simd::x86_64::crc16(0xA5A5, &data[..len]) };
        assert_eq!(folded, bitwise(0xA5A5, &data[..len]), "{len}");
      }
    }
    #[cfg(all(target_arch = "aarch64", target_endian = "little", not(miri)))]
    if std::arch::is_aarch64_feature_detected!("aes") {
      assert_eq!(backend(), Backend::Pmull);
      for len in (16..data.len()).step_by(3) {
        // SAFETY: the feature was found just above.
        #[allow(unsafe_code)]
        let folded = unsafe { simd::aarch64::crc16(0xA5A5, &data[..len]) };
        assert_eq!(folded, bitwise(0xA5A5, &data[..len]), "{len}");
      }
    }
  }

  /// **C4 — the reduction is the remainder.** One register, of any 128
  /// bits, reduces to the checksum of its sixteen bytes.
  #[test]
  fn c4_the_reduction_is_the_remainder() {
    let data = noise(16 * 64, 0xDEAD_BEEF);
    for block in data.chunks_exact(16) {
      let lo = u64::from_le_bytes(block[..8].try_into().unwrap());
      let hi = u64::from_le_bytes(block[8..].try_into().unwrap());
      assert_eq!(simd::reduce(lo, hi, simd::soft::clmul), bitwise(0, block));
    }
    // The edges: nothing, everything, and each single bit.
    assert_eq!(simd::reduce(0, 0, simd::soft::clmul), 0);
    assert_eq!(
      simd::reduce(u64::MAX, u64::MAX, simd::soft::clmul),
      bitwise(0, &[0xFF; 16])
    );
    for bit in 0..128 {
      let block = (1u128 << bit).to_le_bytes();
      assert_eq!(
        simd::reduce(
          (1u128 << bit) as u64,
          ((1u128 << bit) >> 64) as u64,
          simd::soft::clmul
        ),
        bitwise(0, &block),
        "bit {bit}"
      );
    }
  }

  /// **C5 — the constants are the polynomial's.** x^n mod P by the
  /// definition, and Barrett's quotient times P within one remainder of
  /// x³².
  #[test]
  fn c5_the_constants_are_the_polynomials() {
    assert_eq!(simd::x_pow_mod(0), 1);
    assert_eq!(simd::x_pow_mod(15), 0x8000);
    // x^16 = x^15 + x^2 + 1 mod P.
    assert_eq!(simd::x_pow_mod(16), 0x8005);
    // x^(n + 8) mod P is one more byte of zeros after x^n mod P.
    for n in [16u32, 79, 127, 191, 511, 575] {
      let mut r = simd::x_pow_mod(n) as u32;
      for _ in 0..8 {
        r <<= 1;
        if r & 0x1_0000 != 0 {
          r ^= POLY;
        }
      }
      assert_eq!(simd::x_pow_mod(n + 8), r as u64);
    }
    // quotient(32) × P = x^32 − (x^32 mod P), without carries.
    let q = simd::quotient(32);
    let mut product = 0u64;
    for bit in 0..17 {
      if POLY >> bit & 1 != 0 {
        product ^= q << bit;
      }
    }
    assert_eq!(product ^ simd::x_pow_mod(32), 1 << 32);
  }

  proptest! {
    #![proptest_config(ProptestConfig {
      cases: if cfg!(miri) { 4 } else { 512 },
      failure_persistence: None,
      ..ProptestConfig::default()
    })]

    /// **C6 — of any bytes, from any start, cut anywhere, every road
    /// gives the definition's answer.** Any run of bytes to two thousand,
    /// from any checksum already begun: the scalar road, the byte-wise,
    /// the dispatched and the folding in portable arithmetic answer as
    /// the definition does; and the run cut into any pieces and summed
    /// piece by piece — as a writer sums a stream's frames — is the run
    /// summed whole.
    #[test]
    fn c6_any_bytes_cut_anywhere_sum_to_the_definitions_answer(
      bytes in proptest::collection::vec(any::<u8>(), 0..if cfg!(miri) { 200 } else { 2000 }),
      start in any::<u16>(),
      cuts in proptest::collection::vec(any::<prop::sample::Index>(), 0..8),
    ) {
      let expected = bitwise(start, &bytes);
      prop_assert_eq!(scalar(start, &bytes), expected);
      prop_assert_eq!(bytewise(start, &bytes), expected);
      prop_assert_eq!(crc16(start, &bytes), expected);
      if bytes.len() >= BLOCK {
        prop_assert_eq!(simd::soft::crc16(start, &bytes), expected);
      }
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
