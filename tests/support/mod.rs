//! What the laws share: frames made by hand, the corpus FFmpeg's CLI
//! makes at run time, a driver that writes a stream into memory as a
//! file would hold it, and readers of a written stream that share none of
//! the writer's code.

#![allow(dead_code)]

use std::{
  path::{Path, PathBuf},
  process::{Command, Stdio},
};

use mpegoat::{
  ChannelMode, Chapter, Encoder, Finished, FrameHeader, FrameId, Gapless, Id3v1, Id3v2,
  Id3v2Version, Layer, Options, Picture, PictureType, Reader, ReplayGain, Report, Seam, Sink, Step,
  TextFrame, Uncarried, Version, Writer,
};

/// The header of a frame of `version` and `layer`, at the bit rate and
/// sample rate of those indices.
pub fn header(
  version: Version,
  layer: Layer,
  bit_rate: u32,
  sample_rate: u32,
  padding: bool,
  mode: ChannelMode,
) -> FrameHeader {
  let version = match version {
    Version::Mpeg1 => 3,
    Version::Mpeg2 => 2,
    Version::Mpeg25 => 0,
  };
  let layer = match layer {
    Layer::I => 3,
    Layer::II => 2,
    Layer::III => 1,
  };
  let mode = match mode {
    ChannelMode::Stereo => 0,
    ChannelMode::JointStereo => 1,
    ChannelMode::DualChannel => 2,
    ChannelMode::Mono => 3,
  };
  FrameHeader::from_bits(
    0xFFE0_0000
      | (version << 19)
      | (layer << 17)
      // Unprotected: no CRC follows the header.
      | (1 << 16)
      | (bit_rate << 12)
      | (sample_rate << 10)
      | ((padding as u32) << 9)
      | (mode << 6),
  )
  .expect("a header")
}

/// A frame of silence: `header`, and zeros to the length it states. Every
/// layer decodes it — no subband is allocated a bit, and a layer III
/// granule of no bits is a granule of zeros.
pub fn silent(header: FrameHeader) -> Vec<u8> {
  let mut frame = vec![0u8; header.frame_len().expect("not free format") as usize];
  frame[..4].copy_from_slice(&header.to_bytes());
  frame
}

/// The Xing frame as the writer reserves it, of the frame `patch` fills
/// it in with, before the stream's first frame `first`: the patch's
/// header but for its original bit, set against `first`'s; an `Info` tag
/// of no flag; and zeros.
pub fn reserved(patch: &[u8], first: &[u8]) -> Vec<u8> {
  let header = FrameHeader::parse(patch[..4].try_into().expect("a header")).expect("a header");
  let at = 4 + header.side_info_len();
  let mut frame = vec![0u8; patch.len()];
  frame[..4].copy_from_slice(&patch[..4]);
  frame[3] = (patch[3] & !0x04) | (!first[3] & 0x04);
  frame[at..at + 4].copy_from_slice(b"Info");
  frame
}

/// A frame of `header` whose bytes after the header are told apart by
/// `seed`: no decoder's, but a writer's and a demuxer's all the same. Of
/// layer III its audio starts in the frame itself, as an encoder's first
/// frame's does.
pub fn filled(header: FrameHeader, seed: u64) -> Vec<u8> {
  let mut frame = silent(header);
  let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
  for byte in &mut frame[4..] {
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    *byte = state as u8;
  }
  if header.layer() == Layer::III {
    // `main_data_begin`: nine bits of MPEG-1, eight of the others.
    frame[4] = 0;
    if header.version() == Version::Mpeg1 {
      frame[5] &= 0x7F;
    }
  }
  frame
}

/// The lines of `finished`'s report but the decoder's delay a reader drops
/// unasked, which it names of every stream whose Xing frame gives the
/// reader no delay and padding (W7, B25): held here to what the patch's
/// bytes say, and set aside.
pub fn beside_delay(finished: &Finished) -> Vec<Uncarried> {
  let lines = finished.report().uncarried();
  let aside = |line: &&Uncarried| matches!(line, Uncarried::DecoderDelayTrimmed { .. });
  let expected = finished
    .patch()
    .map_or_else(Vec::new, |patch| dropped_delay(patch.bytes(), lines));
  assert_eq!(
    lines.iter().filter(aside).copied().collect::<Vec<_>>(),
    expected,
    "{lines:?}"
  );
  lines.iter().filter(|line| !aside(line)).copied().collect()
}

/// The lines of the decoder's delay a reader drops unasked of a stream
/// whose Xing frame, finished, is `xing`, written out here of its bytes:
/// FFmpeg beside one of the three strings it knows, of no delay and
/// padding, of a stream it decodes by the rest of the report, `lines`;
/// mpg123 of none, or beside no string. A delay and padding of zero stated
/// on purpose are the same bytes, and no case for this.
pub fn dropped_delay(xing: &[u8], lines: &[Uncarried]) -> Vec<Uncarried> {
  let xing = Xing::read(xing).expect("a Xing frame");
  let none = (xing.delay, xing.padding) == (0, 0);
  let known = [&b"LAME"[..], b"Lavf", b"Lavc"]
    .iter()
    .any(|name| xing.encoder.starts_with(name));
  let undecoded = lines
    .iter()
    .any(|line| matches!(line, Uncarried::ShortStream { .. } | Uncarried::FreeFormat));
  let mut dropped = Vec::new();
  if none && known && !undecoded {
    dropped.push(Uncarried::DecoderDelayTrimmed {
      reader: Reader::Ffmpeg,
    });
  }
  if none || xing.encoder[0] == 0 {
    dropped.push(Uncarried::DecoderDelayTrimmed {
      reader: Reader::Mpg123,
    });
  }
  dropped
}

/// The stream a writer makes of `frames`, as a file would hold it: the
/// head, each frame's yield, the tail, and the patch written at its
/// offset. `settle` runs once the frames are in, before `finish`.
// The lint would have the lifetime elided, which `impl Trait` does not
// yet allow.
#[allow(single_use_lifetimes)]
pub fn write<'a>(
  options: &Options<'_>,
  frames: impl IntoIterator<Item = &'a [u8]>,
  settle: impl FnOnce(&mut Writer),
) -> (Vec<u8>, Finished) {
  written(
    options,
    frames.into_iter().map(|frame| (None, frame)),
    settle,
  )
}

/// What a law states of a stream but its frames, to the writer or to the
/// adapter over a sink alike.
pub trait Settle {
  fn set_gapless(&mut self, gapless: Gapless);
  fn set_replay_gain(&mut self, replay_gain: ReplayGain);
}

impl Settle for Writer {
  fn set_gapless(&mut self, gapless: Gapless) {
    Writer::set_gapless(self, gapless);
  }

  fn set_replay_gain(&mut self, replay_gain: ReplayGain) {
    Writer::set_replay_gain(self, replay_gain);
  }
}

#[cfg(feature = "std")]
impl<W: std::io::Write> Settle for mpegoat::io::SinkWriter<W> {
  fn set_gapless(&mut self, gapless: Gapless) {
    mpegoat::io::SinkWriter::set_gapless(self, gapless);
  }

  fn set_replay_gain(&mut self, replay_gain: ReplayGain) {
    mpegoat::io::SinkWriter::set_replay_gain(self, replay_gain);
  }
}

/// The same, of frames each with the seam stated before it, if one is
/// ([`Writer::splice`]). Where one is, the adapter over a sink, as an
/// application calls it, writes the same stream and reports the same of
/// the same frames and seams ([`mpegoat::io::SinkWriter::splice`]),
/// `settle` run before its first frame: of the crate built with `std`.
#[allow(single_use_lifetimes)]
pub fn write_spliced<'a>(
  options: &Options<'_>,
  frames: impl IntoIterator<Item = (Option<Seam>, &'a [u8])>,
  settle: impl Fn(&mut dyn Settle),
) -> (Vec<u8>, Finished) {
  let frames: Vec<_> = frames.into_iter().collect();
  let (stream, finished) = written(options, frames.iter().copied(), |writer| settle(writer));
  #[cfg(feature = "std")]
  if frames.iter().any(|(seam, _)| seam.is_some()) {
    let sink = std::io::Cursor::new(Vec::new());
    let mut adapter = mpegoat::io::SinkWriter::open(sink, options).expect("the stream opens");
    settle(&mut adapter);
    for (seam, frame) in &frames {
      if let Some(seam) = seam {
        adapter.splice(*seam);
      }
      adapter.write_frame(frame).expect("the frame is taken");
    }
    let (sink, sunk) = adapter.finish().expect("the stream is finished");
    assert!(sink.get_ref() == &stream, "the adapter's stream");
    assert_eq!(sunk.report().uncarried(), finished.report().uncarried());
    assert_eq!(sunk.len(), finished.len());
  }
  (stream, finished)
}

/// The stream the writer makes of `frames`, each with the seam stated
/// before it, if one is. Every step adds no more lines to the report than
/// the most it may ([`Report::most_added`]).
#[allow(single_use_lifetimes)]
fn written<'a>(
  options: &Options<'_>,
  frames: impl IntoIterator<Item = (Option<Seam>, &'a [u8])>,
  settle: impl FnOnce(&mut Writer),
) -> (Vec<u8>, Finished) {
  let (mut writer, mut head) = Writer::open(options).expect("the stream opens");
  let added = |step, before: usize, report: &Report| {
    let added = report.uncarried().len() - before;
    assert!(
      added <= Report::most_added(step),
      "{step:?} added {added}: {report:?}"
    );
  };
  added(Step::Open, 0, writer.report());
  let mut stream = Vec::new();
  while let Some(run) = head.next() {
    stream.extend_from_slice(run);
  }
  assert_eq!(stream.len() as u64, head.len());
  for (seam, frame) in frames {
    let before = writer.len();
    assert_eq!(before, stream.len() as u64);
    if let Some(seam) = seam {
      writer.splice(seam);
    }
    let lines = writer.report().uncarried().len();
    let yielded = writer.frame(frame).expect("the frame is taken");
    for slice in yielded.slices() {
      stream.extend_from_slice(slice);
    }
    added(Step::Frame, lines, writer.report());
  }
  settle(&mut writer);
  let lines = writer.report().uncarried().len();
  let finished = writer.finish();
  added(Step::Finish, lines, finished.report());
  stream.extend_from_slice(finished.tail());
  if let Some(patch) = finished.patch() {
    let at = patch.offset() as usize;
    stream[at..at + patch.bytes().len()].copy_from_slice(patch.bytes());
  }
  assert_eq!(stream.len() as u64, finished.len());
  (stream, finished)
}

/// A stream whose last 128 bytes may open with `TAG`, an ID3v1 tag's
/// place and opening.
pub struct TaggedEnd {
  pub name: &'static str,
  pub layer: Layer,
  pub sink: Sink,
  /// Whether an ID3v2 tag is stated: an album, and no padding.
  pub id3v2: bool,
  /// Whether an ID3v1 tag is: a title.
  pub id3v1: bool,
  pub encoder: &'static [u8],
  pub frames: Vec<Vec<u8>>,
}

impl TaggedEnd {
  /// The streams the laws W16 and B23 are held of: `TAG` in the last
  /// frame at the 128 bytes' first, a byte before and after it, in an
  /// earlier frame, in an earlier frame the 128 bytes open in; beside
  /// either tag; of layers I and II; into a sink that cannot seek; in the
  /// Xing frame, as the encoder string, before 79 bytes of frames; and in
  /// none of two and of five frames of 24 bytes after an ID3v2 tag, which
  /// the 128 bytes open before and in.
  /// Seven long frames each, which FFmpeg is sure of; two under Miri,
  /// where no reader is run and every byte of them is slow.
  pub fn all() -> Vec<Self> {
    const LONG: usize = if cfg!(miri) { 2 } else { 7 };
    let long = || {
      silent(header(
        Version::Mpeg1,
        Layer::III,
        9,
        0,
        false,
        ChannelMode::Stereo,
      ))
    };
    let small = |padding| {
      silent(header(
        Version::Mpeg2,
        Layer::III,
        1,
        0,
        padding,
        ChannelMode::Mono,
      ))
    };
    let write = |mut frame: Vec<u8>, at: usize| {
      frame[at..at + 8].copy_from_slice(b"TAGhello");
      frame
    };
    // Frames of 417 bytes, `TAG` in the last but `after`, at `at`.
    let tagged = |after: usize, at: usize| {
      let mut frames = vec![long(); LONG];
      frames[LONG - 1 - after] = write(long(), at);
      frames
    };
    // Nine of 26 bytes, 234: the 128 open two bytes into the fifth.
    let nine = |index: usize, at: usize| {
      let mut frames = vec![small(false); 9];
      frames[index][at..at + 3].copy_from_slice(b"TAG");
      frames
    };
    let of = |name, frames| Self {
      name,
      layer: Layer::III,
      sink: Sink::Seekable,
      id3v2: false,
      id3v1: false,
      encoder: b"",
      frames,
    };
    let second = |layer, bit_rate| {
      let frame = silent(header(
        Version::Mpeg1,
        layer,
        bit_rate,
        0,
        false,
        ChannelMode::Stereo,
      ));
      let at = frame.len() - 128;
      let mut frames = vec![frame.clone(); LONG];
      frames[LONG - 1] = write(frame, at);
      frames
    };
    let after_tag = |name, count| {
      let mut frame = vec![0u8; 24];
      frame[..4].copy_from_slice(&[0xFF, 0xF3, 0x14, 0xC0]);
      Self {
        id3v2: true,
        sink: Sink::Unseekable,
        ..of(name, vec![frame; count])
      }
    };
    // The last two of 27 bytes, so the 128 open four bytes into the
    // fifth, after its header.
    let mut padded = nine(4, 4);
    padded[8] = small(true);
    padded[7] = small(true);
    vec![
      of("no tag", vec![long(); LONG]),
      of("TAG in the last frame", tagged(0, 289)),
      of("TAG a byte early", tagged(0, 288)),
      of("TAG a byte late", tagged(0, 290)),
      of("TAG in the frame before", tagged(1, 289)),
      of("TAG in a frame of five before the last", padded),
      of("TAG in a small frame, not there", nine(4, 8)),
      Self {
        id3v2: true,
        ..of("TAG beside an ID3v2 tag", tagged(0, 289))
      },
      Self {
        id3v1: true,
        ..of("TAG before an ID3v1 tag", tagged(0, 289))
      },
      Self {
        sink: Sink::Unseekable,
        ..of("TAG and no Xing frame", tagged(0, 289))
      },
      Self {
        layer: Layer::II,
        ..of("TAG in a layer II frame", second(Layer::II, 8))
      },
      Self {
        layer: Layer::I,
        ..of("TAG in a layer I frame", second(Layer::I, 8))
      },
      Self {
        encoder: b"TAG enc",
        ..of(
          "TAG in the Xing frame",
          vec![small(false), small(false), small(true)],
        )
      },
      Self {
        encoder: b"TAG enc",
        ..of("TAG in the Xing frame, not there", vec![small(false); 3])
      },
      after_tag("no TAG, two short frames after an ID3v2 tag", 2),
      after_tag("no TAG, five short frames after an ID3v2 tag", 5),
    ]
  }

  /// Runs `law` on the options and the frames' stream.
  pub fn with<R>(&self, law: impl FnOnce(&[u8], &Finished) -> R) -> R {
    let text = [TextFrame::new(FrameId::TALB, "album")];
    let mut options = Options::new(self.layer)
      .with_sink(self.sink)
      .with_encoder(Encoder::new(self.encoder).expect("an encoder"));
    if self.id3v2 {
      options = options.with_id3v2(Id3v2::new().with_text(&text).with_padding(0));
    }
    if self.id3v1 {
      options = options.with_id3v1(Id3v1::new().with_title("stated"));
    }
    let (stream, finished) = write(&options, self.frames.iter().map(Vec::as_slice), |_| {});
    law(&stream, &finished)
  }
}

/// CRC-16/ARC by its definition, a bit at a time: none of the crate's
/// code.
pub fn crc16(bytes: &[u8]) -> u16 {
  let mut crc = 0u16;
  for &byte in bytes {
    crc ^= byte as u16;
    for _ in 0..8 {
      crc = if crc & 1 == 1 {
        (crc >> 1) ^ 0xA001
      } else {
        crc >> 1
      };
    }
  }
  crc
}

/// A written stream, taken apart: the ID3v2 tag, the frames end to end —
/// the Xing frame first, where there is one — and the ID3v1 tag.
pub struct Parsed<'a> {
  /// The ID3v2 tag: its header, its frames and its padding.
  pub id3v2: &'a [u8],
  /// Every frame, in order.
  pub frames: Vec<&'a [u8]>,
  /// The ID3v1 tag.
  pub id3v1: Option<&'a [u8]>,
}

impl<'a> Parsed<'a> {
  /// Takes `stream` apart. It panics where the bytes between the tags are
  /// not frames end to end.
  ///
  /// A free format frame's length it finds as mpg123 does: once, from the
  /// first free format frame's header to the next of the same version,
  /// layer, bit rate index, sample rate and channel mode (`HDR_SAMEMASK`,
  /// `src/libmpg123/mpeghead.h` 81 in mpg123 1.34.1); every frame after
  /// it is of that length but for its padding.
  pub fn read(stream: &'a [u8]) -> Self {
    let mut at = 0;
    if stream.starts_with(b"ID3") {
      at = 10 + unsafe_size(&stream[6..10]);
    }
    let id3v2 = &stream[..at];
    let mut end = stream.len();
    let mut id3v1 = None;
    if end >= at + 128 && stream[end - 128..].starts_with(b"TAG") {
      end -= 128;
      id3v1 = Some(&stream[end..]);
    }
    let mut frames = Vec::new();
    let mut free_len: Option<usize> = None;
    while at < end {
      let opening: [u8; 4] = stream[at..]
        .first_chunk()
        .copied()
        .unwrap_or_else(|| panic!("{} bytes at {at} are no frame", end - at));
      let header = FrameHeader::parse(opening)
        .unwrap_or_else(|refusal| panic!("no frame at byte {at}: {refusal} ({opening:02X?})"));
      let len = match header.frame_len() {
        Some(len) => len as usize,
        None => {
          let unpadded = *free_len.get_or_insert_with(|| {
            const SAME: u32 = 0xFFFE_FCC0;
            let next = (at + 4..end.saturating_sub(3))
              .find(|&next| {
                let bits = u32::from_be_bytes(stream[next..next + 4].try_into().unwrap());
                bits & SAME == header.bits() & SAME
              })
              .unwrap_or(end);
            next - at - header.padding_len() as usize
          });
          unpadded + header.padding_len() as usize
        }
      };
      assert!(at + len <= end, "the frame at byte {at} is cut short");
      frames.push(&stream[at..at + len]);
      at += len;
    }
    Self {
      id3v2,
      frames,
      id3v1,
    }
  }

  /// The Xing frame's fields, where the first frame is one.
  pub fn xing(&self) -> Option<Xing> {
    self.frames.first().and_then(|frame| Xing::read(frame))
  }

  /// The audio frames: every frame but the Xing frame.
  pub fn audio(&self) -> &[&'a [u8]] {
    match self.xing() {
      Some(_) => &self.frames[1..],
      None => &self.frames,
    }
  }

  /// Where each audio frame starts in the file.
  pub fn audio_starts(&self) -> Vec<usize> {
    let mut at = self.id3v2.len() + (self.frames.len() - self.audio().len()) * self.frames[0].len();
    self
      .audio()
      .iter()
      .map(|frame| {
        let start = at;
        at += frame.len();
        start
      })
      .collect()
  }

  /// The audio frame FFmpeg's demuxer seeks back to by the table of
  /// contents' entry `entry`: the entry's 256ths of the Xing frame's byte
  /// count, rounded (`av_rescale`), after the first audio frame's first
  /// byte — FFmpeg's index "is relative to the end of the xing vbr
  /// headers" (`read_xing_toc` and `mp3_read_header`,
  /// `libavformat/mp3dec.c` 147–154, 442–443 in FFmpeg 9.0.1) — and from
  /// there, seeking back as FFprobe's `-read_intervals` does, the last
  /// frame that starts at or before it (`mp3_sync`, 502–546). Read from
  /// the table's bytes and the frames' places alone.
  pub fn toc_frame(&self, entry: usize) -> usize {
    let xing = self.xing().expect("a Xing frame");
    let starts = self.audio_starts();
    let byte = (xing.toc[entry] as u64 * xing.bytes as u64 + 128) / 256;
    let at = starts[0] + byte as usize;
    starts
      .partition_point(|&start| start <= at)
      .saturating_sub(1)
  }
}

/// Where symphonia's sample-accurate seek lands in `stream`, read from
/// the stream's first byte as a reader would.
pub struct SymphoniaSeek {
  /// The timestamp of the stream's first packet, unseeked: where its
  /// samples start (below zero where it takes a delay).
  pub start: i64,
  /// The timestamp it states it went to.
  pub actual: i64,
  /// The packet it then hands out.
  pub packet: Box<[u8]>,
}

/// Seeks `stream` with symphonia to `frames` frames of `samples` each
/// after its first sample: [`SymphoniaSeek`].
pub fn symphonia_seek(stream: &[u8], frames: u64, samples: u64) -> SymphoniaSeek {
  use symphonia::core::{
    formats::{FormatOptions, FormatReader, SeekMode, SeekTo, probe::Hint},
    io::{MediaSourceStream, MediaSourceStreamOptions},
    meta::MetadataOptions,
    units::Timestamp,
  };
  let open = || -> Box<dyn FormatReader> {
    let source = MediaSourceStream::new(
      Box::new(std::io::Cursor::new(stream.to_vec())),
      MediaSourceStreamOptions::default(),
    );
    symphonia::default::get_probe()
      .probe(
        Hint::new().with_extension("mp3"),
        source,
        FormatOptions::default(),
        MetadataOptions::default(),
      )
      .expect("symphonia takes the stream for MPEG audio")
  };
  let start = open()
    .next_packet()
    .expect("a packet")
    .expect("a first packet")
    .pts
    .get();
  let ts = start + (frames * samples) as i64;
  let mut reader = open();
  let seeked = reader
    .seek(
      SeekMode::Accurate,
      SeekTo::Timestamp {
        ts: Timestamp::from(ts),
        track_id: 0,
      },
    )
    .expect("a seek within the stream");
  assert_eq!(seeked.required_ts.get(), ts);
  let packet = reader
    .next_packet()
    .expect("a packet")
    .expect("a packet after the seek");
  assert_eq!(packet.pts, seeked.actual_ts);
  SymphoniaSeek {
    start,
    actual: seeked.actual_ts.get(),
    packet: packet.data,
  }
}

/// The length FFmpeg gives the frame of `header`, by its own tables, or
/// `None` where it reads no frame there — of free format among them
/// (`ff_mpa_check_header` and `avpriv_mpegaudio_decode_header`,
/// `libavcodec/mpegaudiodecheader.{h,c}` in FFmpeg 9.0.1).
pub fn ffmpeg_frame_len(header: u32) -> Option<usize> {
  const KBPS: [[[usize; 15]; 3]; 2] = [
    [
      [
        0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448,
      ],
      [
        0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384,
      ],
      [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
      ],
    ],
    [
      [
        0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256,
      ],
      [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
      [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
    ],
  ];
  let layer = 4 - ((header >> 17) & 3) as usize;
  let index = ((header >> 12) & 15) as usize;
  let rate = ((header >> 10) & 3) as usize;
  if header & 0xFFE0_0000 != 0xFFE0_0000 || layer == 4 || index == 15 || rate == 3 || index == 0 {
    return None;
  }
  let (lsf, mpeg25) = match header & (1 << 20) {
    0 => (1, 1),
    _ => (((header >> 19) & 1 == 0) as usize, 0),
  };
  let sample_rate = [44_100, 48_000, 32_000][rate] >> (lsf + mpeg25);
  let kbps = KBPS[lsf][layer - 1][index];
  let padding = ((header >> 9) & 1) as usize;
  Some(match layer {
    1 => (kbps * 12_000 / sample_rate + padding) * 4,
    2 => kbps * 144_000 / sample_rate + padding,
    _ => kbps * 144_000 / (sample_rate << lsf) + padding,
  })
}

/// What the report says of FFmpeg's probe of the file `stream`, written
/// out here of its bytes as FFmpeg reads them (`av_probe_input_format3`,
/// `libavformat/format.c` 156–236, and `mp3_read_probe`,
/// `libavformat/mp3dec.c` 68–131, in FFmpeg 9.0.1): of its first 1 MiB,
/// past each ID3v2 tag it reads more than 16 bytes beyond, from the first
/// byte not zero, the frames it chains — each at the last's length on, to
/// the first it reads no header of, read to four bytes short of its end.
/// Fewer than seven are reported, but beside a tag of 1 MiB or more, which
/// it scores 48 by. It counts no four bytes alike a frame's header within
/// the frame, of which more than two end FFmpeg's chain: no frame here
/// holds them.
pub fn probe_report(stream: &[u8]) -> Option<Uncarried> {
  if stream.is_empty() {
    return None;
  }
  let mut read = &stream[..stream.len().min(1 << 20)];
  while read.len() > 10 && read.starts_with(b"ID3") {
    let footer = if read[5] & 0x10 != 0 { 10 } else { 0 };
    let len = 10 + unsafe_size(&read[6..10]) + footer;
    if read.len() <= len + 16 {
      return (len < 1 << 20).then_some(Uncarried::LowProbeScore { chained: 0 });
    }
    read = &read[len..];
  }
  let run = |at: usize| u32::from_be_bytes([read[at], read[at + 1], read[at + 2], read[at + 3]]);
  let end = read.len().saturating_sub(4);
  let mut at = read.iter().take(end).take_while(|&&byte| byte == 0).count();
  let mut chained = 0;
  while at < end && chained < 7 {
    let Some(len) = ffmpeg_frame_len(run(at)) else {
      break;
    };
    chained += 1;
    at += len;
  }
  (chained < 7).then_some(Uncarried::LowProbeScore { chained })
}

/// Twenty-eight bits of four bytes of seven.
pub fn unsafe_size(bytes: &[u8]) -> usize {
  bytes.iter().fold(0, |size, &byte| {
    assert!(byte < 0x80, "a synchsafe size has no high bit");
    (size << 7) | byte as usize
  })
}

/// The Xing frame's fields, read where the format puts them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Xing {
  /// Where the tag lies in its frame.
  pub at: usize,
  /// `Xing` or `Info`.
  pub id: [u8; 4],
  pub flags: u32,
  pub frames: u32,
  pub bytes: u32,
  pub toc: [u8; 100],
  pub quality: u32,
  pub encoder: [u8; 9],
  /// The revision and the method.
  pub revision: u8,
  pub lowpass: u8,
  pub peak: u32,
  pub track_gain: u16,
  pub album_gain: u16,
  pub encoding_flags: u8,
  pub bit_rate: u8,
  pub delay: u32,
  pub padding: u32,
  pub misc: u8,
  pub mp3_gain: u8,
  pub preset: u16,
  pub music_len: u32,
  pub music_crc: u16,
  pub tag_crc: u16,
}

impl Xing {
  /// The tag of `frame`: at the place its version and channel count
  /// give it, found here by looking at each of the three.
  pub fn read(frame: &[u8]) -> Option<Self> {
    let at = [4 + 9, 4 + 17, 4 + 32]
      .into_iter()
      .find(|&at| matches!(frame.get(at..at + 4), Some(b"Xing" | b"Info")))?;
    let tag = frame.get(at..at + 156)?;
    let be32 = |at: usize| u32::from_be_bytes(tag[at..at + 4].try_into().unwrap());
    let be16 = |at: usize| u16::from_be_bytes(tag[at..at + 2].try_into().unwrap());
    let delays = be32(140) & 0x00FF_FFFF;
    Some(Self {
      at,
      id: tag[..4].try_into().unwrap(),
      flags: be32(4),
      frames: be32(8),
      bytes: be32(12),
      toc: tag[16..116].try_into().unwrap(),
      quality: be32(116),
      encoder: tag[120..129].try_into().unwrap(),
      revision: tag[129],
      lowpass: tag[130],
      peak: be32(131),
      track_gain: be16(135),
      album_gain: be16(137),
      encoding_flags: tag[139],
      bit_rate: tag[140],
      delay: delays >> 12,
      padding: delays & 0xFFF,
      misc: tag[144],
      mp3_gain: tag[145],
      preset: be16(146),
      music_len: be32(148),
      music_crc: be16(152),
      tag_crc: be16(154),
    })
  }
}

/// A frame of an ID3v2 tag, read back and owned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnedFrame {
  /// A text frame: its identifier, `TXXX`'s description, its text.
  Text {
    id: [u8; 4],
    description: Option<String>,
    text: String,
  },
  /// The table of contents: the element identifiers it lists.
  Contents { elements: Vec<String> },
  /// A chapter: its element identifier, its span and its text frames.
  Chapter {
    element: String,
    start_ms: u32,
    end_ms: u32,
    text: Vec<OwnedFrame>,
  },
  /// A picture.
  Picture {
    mime_type: String,
    kind: u8,
    description: String,
    data: Vec<u8>,
  },
}

/// An ID3v2 tag, read back and owned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedTag {
  /// 3 or 4.
  pub version: u8,
  pub frames: Vec<OwnedFrame>,
  /// The zero bytes after the last frame.
  pub padding: u32,
  /// The bytes of the terminators found after text frames' last strings:
  /// FFmpeg writes one after each (`id3v2enc.c` 62–72), this crate none.
  pub terminators: usize,
}

/// How a chapter frame's size is read in a version 2.4 tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChapterSizes {
  /// As the format says: synchsafe.
  Synchsafe,
  /// As FFmpeg writes them: 32 plain bits (`id3v2enc.c` 283, 321).
  Plain,
}

impl OwnedTag {
  /// Reads a tag that is not unsynchronised: FFmpeg's, or this crate's.
  pub fn read(tag: &[u8], chapters: ChapterSizes) -> Self {
    assert_eq!(&tag[..3], b"ID3");
    let version = tag[3];
    assert!(matches!(version, 3 | 4), "version 2.{version}");
    assert_eq!(tag[5], 0, "no header flags");
    assert_eq!(10 + unsafe_size(&tag[6..10]), tag.len());
    let (frames, padding, terminators) = read_frames(&tag[10..], version, chapters, true);
    Self {
      version,
      frames,
      padding,
      terminators,
    }
  }

  /// Whether `other` is the same tag: its version, its frames in their
  /// order, and its padding — whatever terminators either holds.
  pub fn same(&self, other: &Self) -> bool {
    (self.version, &self.frames, self.padding) == (other.version, &other.frames, other.padding)
  }

  /// Runs `law` on the tag as this crate describes it: the same frames,
  /// in their order.
  pub fn with<R>(&self, law: impl FnOnce(Id3v2<'_>) -> R) -> R {
    // The order a tag is written in: text, the table, chapters, pictures.
    let order = |frame: &OwnedFrame| match frame {
      OwnedFrame::Text { .. } => 0,
      OwnedFrame::Contents { .. } => 1,
      OwnedFrame::Chapter { .. } => 2,
      OwnedFrame::Picture { .. } => 3,
    };
    assert!(
      self
        .frames
        .windows(2)
        .all(|pair| order(&pair[0]) <= order(&pair[1])),
      "the frames are in another order than a tag is written in"
    );

    let text: Vec<TextFrame<'_>> = self
      .frames
      .iter()
      .filter(|frame| order(frame) == 0)
      .map(text_frame)
      .collect();
    let inner: Vec<Vec<TextFrame<'_>>> = self
      .frames
      .iter()
      .filter_map(|frame| match frame {
        OwnedFrame::Chapter { text, .. } => Some(text.iter().map(text_frame).collect()),
        _ => None,
      })
      .collect();
    let chapters: Vec<Chapter<'_>> = self
      .frames
      .iter()
      .filter_map(|frame| match frame {
        OwnedFrame::Chapter {
          start_ms, end_ms, ..
        } => Some((*start_ms, *end_ms)),
        _ => None,
      })
      .zip(&inner)
      .map(|((start_ms, end_ms), text)| Chapter::new(start_ms, end_ms, text))
      .collect();
    let pictures: Vec<Picture<'_>> = self
      .frames
      .iter()
      .filter_map(|frame| match frame {
        OwnedFrame::Picture {
          mime_type,
          kind,
          description,
          data,
        } => {
          let picture = Picture::new(data);
          assert_eq!(
            picture.mime_type(),
            Some(mime_type.as_str()),
            "the MIME type the frame names is its bytes'"
          );
          Some(
            picture
              .with_kind(PictureType::from_byte(*kind).expect("a picture type"))
              .with_description(description),
          )
        }
        _ => None,
      })
      .collect();
    law(
      Id3v2::new()
        .with_version(match self.version {
          3 => Id3v2Version::V3,
          _ => Id3v2Version::V4,
        })
        .with_padding(self.padding)
        .with_text(&text)
        .with_chapters(&chapters)
        .with_pictures(&pictures),
    )
  }
}

/// The text frame this crate makes of one read back.
fn text_frame(frame: &OwnedFrame) -> TextFrame<'_> {
  match frame {
    OwnedFrame::Text {
      id,
      description: Some(description),
      text,
    } => {
      assert_eq!(id, b"TXXX");
      TextFrame::user(description, text)
    }
    OwnedFrame::Text {
      id,
      description: None,
      text,
    } => TextFrame::new(FrameId::new(*id), text),
    other => panic!("not a text frame: {other:?}"),
  }
}

/// The frames of `body`, where `top` the zero bytes after them, and the
/// bytes of the terminators after text frames' last strings.
fn read_frames(
  body: &[u8],
  version: u8,
  chapters: ChapterSizes,
  top: bool,
) -> (Vec<OwnedFrame>, u32, usize) {
  let mut frames = Vec::new();
  let mut terminators = 0;
  let mut at = 0;
  while at < body.len() && body[at] != 0 {
    let id: [u8; 4] = body[at..at + 4].try_into().unwrap();
    let size = &body[at + 4..at + 8];
    let plain =
      version == 3 || (chapters == ChapterSizes::Plain && top && matches!(&id, b"CHAP" | b"CTOC"));
    let size = if plain {
      u32::from_be_bytes(size.try_into().unwrap()) as usize
    } else {
      unsafe_size(size)
    };
    assert_eq!(&body[at + 8..at + 10], &[0, 0], "no frame flags");
    let content = &body[at + 10..at + 10 + size];
    at += 10 + size;
    frames.push(match &id {
      b"CTOC" => {
        let (element, rest) = latin1(content);
        assert_eq!(element, "toc");
        assert_eq!(rest[0], 0x03, "top-level and ordered");
        let mut rest = &rest[1..];
        let count = rest[0] as usize;
        rest = &rest[1..];
        let mut elements = Vec::new();
        while !rest.is_empty() {
          let (element, after) = latin1(rest);
          elements.push(element);
          rest = after;
        }
        // The count is the list's, but for FFmpeg's past 255 chapters.
        assert_eq!(count, elements.len() & 0xFF);
        OwnedFrame::Contents { elements }
      }
      b"CHAP" => {
        let (element, rest) = latin1(content);
        let be32 = |at: usize| u32::from_be_bytes(rest[at..at + 4].try_into().unwrap());
        assert_eq!((be32(8), be32(12)), (u32::MAX, u32::MAX), "no byte offsets");
        let (text, _, inner) = read_frames(&rest[16..], version, chapters, false);
        terminators += inner;
        OwnedFrame::Chapter {
          element,
          start_ms: be32(0),
          end_ms: be32(4),
          text,
        }
      }
      b"APIC" => {
        let encoding = content[0];
        let (mime_type, rest) = latin1(&content[1..]);
        let kind = rest[0];
        let (description, data, terminated) = string(&rest[1..], encoding);
        assert!(terminated > 0, "a picture's description is terminated");
        OwnedFrame::Picture {
          mime_type,
          kind,
          description,
          data: data.to_vec(),
        }
      }
      [b'T', ..] => {
        let encoding = content[0];
        let (first, rest, terminated) = string(&content[1..], encoding);
        if &id == b"TXXX" {
          assert!(terminated > 0, "a description is terminated");
          let (text, rest, terminated) = string(rest, encoding);
          assert!(rest.is_empty());
          terminators += terminated;
          OwnedFrame::Text {
            id,
            description: Some(first),
            text,
          }
        } else {
          assert!(
            rest.is_empty(),
            "{:?} holds more than its string",
            id.escape_ascii()
          );
          terminators += terminated;
          OwnedFrame::Text {
            id,
            description: None,
            text: first,
          }
        }
      }
      other => panic!("a frame the laws do not read: {}", other.escape_ascii()),
    });
  }
  let padding = &body[at..];
  assert!(
    padding.iter().all(|&byte| byte == 0),
    "the padding is zeros"
  );
  assert!(top || padding.is_empty());
  (frames, padding.len() as u32, terminators)
}

/// A terminated ISO-8859-1 string, and what follows it.
fn latin1(bytes: &[u8]) -> (String, &[u8]) {
  let end = bytes
    .iter()
    .position(|&byte| byte == 0)
    .expect("a terminator");
  (
    bytes[..end].iter().map(|&byte| byte as char).collect(),
    &bytes[end + 1..],
  )
}

/// A string in `encoding`, what follows it, and the bytes of its
/// terminator — none where the string ends with the bytes.
fn string(bytes: &[u8], encoding: u8) -> (String, &[u8], usize) {
  match encoding {
    0 | 3 => {
      let end = bytes
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(bytes.len());
      let terminated = (end < bytes.len()) as usize;
      let text = match encoding {
        0 => {
          assert!(
            bytes[..end].is_ascii(),
            "ISO-8859-1 is taken only for ASCII"
          );
          bytes[..end].iter().map(|&byte| byte as char).collect()
        }
        _ => String::from_utf8(bytes[..end].to_vec()).expect("UTF-8"),
      };
      (text, &bytes[end + terminated..], terminated)
    }
    1 => {
      assert_eq!(
        &bytes[..2],
        &[0xFF, 0xFE],
        "a little-endian byte order mark"
      );
      let units: Vec<u16> = bytes[2..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| u16::from_le_bytes(pair))
        .take_while(|&unit| unit != 0)
        .collect();
      let end = 2 + 2 * units.len();
      let terminated = if end < bytes.len() { 2 } else { 0 };
      (
        String::from_utf16(&units).expect("UTF-16"),
        &bytes[end + terminated..],
        terminated,
      )
    }
    other => panic!("encoding {other}"),
  }
}

/// A directory of files the `ffmpeg` CLI makes for the laws, removed when
/// dropped. It lies under Cargo's target directory.
pub struct Corpus {
  dir: tempfile::TempDir,
}

impl Corpus {
  /// The corpus.
  ///
  /// A law that asks for it is `#[ignore]`d, for the tools may not be
  /// installed: it is counted as ignored where it is not asked for, and
  /// where it is asked for (`cargo test -- --include-ignored`) it runs or
  /// fails. It never passes without running.
  ///
  /// # Panics
  ///
  /// Where the `ffmpeg` and `ffprobe` CLIs are not installed, or have no
  /// libmp3lame.
  pub fn new() -> Self {
    let runs = |tool: &str, args: &[&str]| {
      Command::new(tool)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let encoders = runs("ffmpeg", &["-hide_banner", "-encoders"]);
    let probe = runs("ffprobe", &["-version"]);
    match (encoders, probe) {
      (Some(encoders), Some(_)) if encoders.contains("libmp3lame") => {}
      (None, _) => panic!("this law requires the ffmpeg CLI, and it does not run"),
      (_, None) => panic!("this law requires the ffprobe CLI, and it does not run"),
      _ => panic!("this law requires an ffmpeg CLI built with libmp3lame"),
    }
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("a directory");
    Self { dir }
  }

  /// The path of the file `name` in the corpus.
  pub fn path(&self, name: &str) -> PathBuf {
    self.dir.path().join(name)
  }

  /// Writes `bytes` as the file `name`, and answers its path.
  pub fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
    let path = self.path(name);
    std::fs::write(&path, bytes).expect("written");
    path
  }

  /// Runs `ffmpeg` with `args` in the corpus's directory, and answers what
  /// it wrote to its standard output. It panics, with FFmpeg's own
  /// account, where FFmpeg fails.
  pub fn ffmpeg(&self, args: &[&str]) -> Vec<u8> {
    self.run(
      "ffmpeg",
      &["-hide_banner", "-loglevel", "error", "-nostdin", "-y"],
      args,
    )
  }

  /// Runs `ffprobe` with `args` and JSON output on `file`, and answers
  /// what it printed.
  pub fn probe(&self, args: &[&str], file: &Path) -> serde_json::Value {
    let mut all = args.to_vec();
    let file = file.to_str().expect("a path");
    all.extend_from_slice(&["-of", "json", file]);
    let printed = self.run("ffprobe", &["-v", "error"], &all);
    serde_json::from_slice(&printed).expect("JSON")
  }

  /// The tags FFprobe prints of `file` with `args` — `-show_format` or
  /// `-show_chapters` — each `TAG:` line's key and value, in its order:
  /// a key FFmpeg holds twice printed twice, which JSON keeps one of.
  pub fn tag_lines(&self, args: &[&str], file: &Path) -> Vec<(String, String)> {
    let mut all = args.to_vec();
    let file = file.to_str().expect("a path");
    all.extend_from_slice(&["-of", "default=noprint_wrappers=1", file]);
    let printed = self.run("ffprobe", &["-v", "error"], &all);
    String::from_utf8(printed)
      .expect("UTF-8")
      .lines()
      .filter_map(|line| line.strip_prefix("TAG:"))
      .map(|line| {
        let (key, value) = line.split_once('=').expect("key=value");
        (key.to_owned(), value.to_owned())
      })
      .collect()
  }

  /// What FFprobe warns of as it opens `file`.
  pub fn warnings(&self, file: &Path) -> String {
    let output = Command::new("ffprobe")
      .current_dir(self.dir.path())
      .args(["-v", "warning", "-hide_banner"])
      .arg(file)
      .stdin(Stdio::null())
      .output()
      .unwrap_or_else(|error| panic!("ffprobe does not run: {error}"));
    let warnings = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "ffprobe failed: {warnings}");
    warnings
  }

  fn run(&self, tool: &str, first: &[&str], args: &[&str]) -> Vec<u8> {
    let output = Command::new(tool)
      .current_dir(self.dir.path())
      .args(first)
      .args(args)
      .stdin(Stdio::null())
      .output()
      .unwrap_or_else(|error| panic!("{tool} does not run: {error}"));
    assert!(
      output.status.success(),
      "{tool} {args:?} failed: {}",
      String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
  }

  /// Whether FFprobe opens `file`: its account of why not, where it does
  /// not.
  pub fn opens(&self, file: &Path) -> Result<(), String> {
    let output = Command::new("ffprobe")
      .current_dir(self.dir.path())
      .args(["-v", "error", "-hide_banner"])
      .arg(file)
      .stdin(Stdio::null())
      .output()
      .unwrap_or_else(|error| panic!("ffprobe does not run: {error}"));
    match output.status.success() {
      true => Ok(()),
      false => Err(String::from_utf8_lossy(&output.stderr).into_owned()),
    }
  }

  /// The tags libmpg123's API hands an application of `file` — the
  /// reader the report calls mpg123 — as `mpg123-tags` reads them
  /// (`ci/mpg123-tags.c`, built by `ci/tools.sh` against mpg123 1.34.1's
  /// static library), having decoded the file to the end of its track.
  /// Not the `mpg123` program's display of them, which depends on the
  /// locale and the terminal.
  ///
  /// # Panics
  ///
  /// Where `mpg123-tags` is not installed: a law that asks for it never
  /// passes without running. And where decoding ends otherwise than at
  /// the track's end (`MPG123_DONE`): the tags are those of the whole
  /// file only there.
  pub fn mpg123_tags(&self, file: &Path) -> Mpg123Tags {
    let (tags, decoded, _) = self.mpg123_read(file);
    assert_eq!(
      decoded.end, MPG123_DONE,
      "libmpg123 ends {file:?} short of the track's end, after {} bytes",
      decoded.pcm
    );
    tags
  }

  /// What libmpg123's API decodes of `file` (`mpg123-tags`): how decoding
  /// ended, and the bytes of audio, 16-bit, the channels interleaved —
  /// whether or not it reached the end of the track — and the length it
  /// states of the track.
  pub fn mpg123_decoded(&self, file: &Path) -> Mpg123Decoded {
    self.mpg123_read(file).1
  }

  /// The frames libmpg123's API decodes of `file` (`mpg123-tags`), a
  /// frame at a time, gapless decoding off: each by the offset it read
  /// the frame at, whether it decoded it of a fresh decoder, the bytes it
  /// took the frame to be, and the audio it decoded of it.
  pub fn mpg123_frames(&self, file: &Path) -> Vec<Mpg123Frame> {
    self.mpg123_read(file).2
  }

  /// `mpg123-tags`' reading of `file`.
  fn mpg123_read(&self, file: &Path) -> (Mpg123Tags, Mpg123Decoded, Vec<Mpg123Frame>) {
    let output = Command::new("mpg123-tags")
      .current_dir(self.dir.path())
      .arg(file)
      .stdin(Stdio::null())
      .output()
      .unwrap_or_else(|error| {
        panic!("this law requires mpg123-tags (ci/tools.sh), and it does not run: {error}")
      });
    assert!(
      output.status.success(),
      "mpg123-tags fails on {file:?}: {}",
      String::from_utf8_lossy(&output.stderr)
    );
    let read: serde_json::Value = serde_json::from_slice(&output.stdout).expect("JSON");
    let bytes = |value: &serde_json::Value| -> Option<Vec<u8>> {
      value.as_array().map(|array| {
        array
          .iter()
          .map(|byte| u8::try_from(byte.as_u64().expect("a byte")).expect("a byte"))
          .collect()
      })
    };
    let v1 = read["v1"].as_object().map(|v1| Mpg123V1 {
      fields: ["title", "artist", "album", "year", "comment"]
        .map(|field| bytes(&v1[field]).expect("a field")),
      genre: u8::try_from(v1["genre"].as_u64().expect("a genre")).expect("a byte"),
    });
    let v2 = read["v2"].as_object().map(|v2| Mpg123V2 {
      version: u8::try_from(v2["version"].as_u64().expect("a version")).expect("a byte"),
      fields: ["title", "artist", "album", "year", "genre", "comment"]
        .map(|field| bytes(&v2[field])),
      text: v2["text"]
        .as_array()
        .expect("texts")
        .iter()
        .map(|text| {
          let id = bytes(&text["id"]).expect("an identifier");
          (
            <[u8; 4]>::try_from(id).expect("four bytes"),
            bytes(&text["text"]).expect("a text"),
          )
        })
        .collect(),
      extra: v2["extra"]
        .as_array()
        .expect("extras")
        .iter()
        .map(|extra| {
          (
            bytes(&extra["description"]).expect("a description"),
            bytes(&extra["text"]).expect("a text"),
          )
        })
        .collect(),
      pictures: v2["picture"]
        .as_array()
        .expect("pictures")
        .iter()
        .map(|picture| Mpg123Picture {
          kind: u8::try_from(picture["type"].as_u64().expect("a type")).expect("a byte"),
          description: bytes(&picture["description"]).expect("a description"),
          mime_type: bytes(&picture["mime"]).expect("a MIME type"),
          data: bytes(&picture["data"]).expect("the data"),
        })
        .collect(),
    });
    let length = &read["length"];
    let decoded = Mpg123Decoded {
      end: read["end"].as_i64().expect("an end"),
      pcm: read["pcm"].as_u64().expect("a count") as usize,
      length: Mpg123Length {
        opened: length[0].as_i64().expect("a length"),
        scanned: length[1].as_i64(),
        decoded: length[2].as_i64().expect("a length"),
      },
    };
    let frames = mpg123_frames_of(&read["frames"]);
    (Mpg123Tags { v1, v2 }, decoded, frames)
  }

  /// What libmpg123's API decodes of `file` read as an application reads
  /// a stream (`mpg123-tags --stream`): by its path, and fed, 4096 bytes
  /// at a time — each of the library's default flags, but gapless decoding
  /// off, a frame at a time; and what it printed of warnings, reading it
  /// so.
  pub fn mpg123_streams(&self, file: &Path) -> Mpg123Streams {
    let output = Command::new("mpg123-tags")
      .current_dir(self.dir.path())
      .arg("--stream")
      .arg(file)
      .stdin(Stdio::null())
      .output()
      .unwrap_or_else(|error| {
        panic!("this law requires mpg123-tags (ci/tools.sh), and it does not run: {error}")
      });
    assert!(
      output.status.success(),
      "mpg123-tags --stream fails on {file:?}: {}",
      String::from_utf8_lossy(&output.stderr)
    );
    let read: serde_json::Value = serde_json::from_slice(&output.stdout).expect("JSON");
    let one = |read: &serde_json::Value| Mpg123Stream {
      opened: read["open"].as_i64().expect("a code"),
      end: read["end"].as_i64().expect("a code"),
      pcm: read["pcm"].as_u64().expect("a count") as usize,
      length: (
        read["length"][0].as_i64().expect("a length"),
        read["length"][1].as_i64().expect("a length"),
      ),
      vbr: read["vbr"].as_i64().expect("a kind of bit rate"),
      abr: read["abr"].as_i64().expect("a bit rate"),
      frames: mpg123_frames_of(&read["frames"]),
    };
    Mpg123Streams {
      path: one(&read["path"]),
      feed: one(&read["feed"]),
      warnings: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
  }

  /// Where FFmpeg lands, seeking `file` to the sample `target` as an
  /// application seeks — `av_seek_frame`, backward, after
  /// `avformat_find_stream_info`, with `AVFMT_FLAG_FAST_SEEK` where
  /// `fast` — and what it says of it (`avformat-tags --seek`): of each of
  /// the 64 frames it decodes after, the time it hands over with it,
  /// its samples, and where in the audio FFmpeg decodes of `reference`
  /// those samples stand.
  pub fn avformat_seek(&self, file: &Path, reference: &Path, fast: bool, target: i64) -> AvSeek {
    let output = Command::new("avformat-tags")
      .current_dir(self.dir.path())
      .args(["--seek", if fast { "fast" } else { "default" }])
      .arg(target.to_string())
      .arg(file)
      .arg(reference)
      .stdin(Stdio::null())
      .output()
      .unwrap_or_else(|error| {
        panic!("this law requires avformat-tags (ci/tools.sh), and it does not run: {error}")
      });
    assert!(
      output.status.success(),
      "avformat-tags --seek fails on {file:?}: {}",
      String::from_utf8_lossy(&output.stderr)
    );
    let read: serde_json::Value = serde_json::from_slice(&output.stdout).expect("JSON");
    AvSeek {
      seek: read["seek"].as_i64().expect("a code"),
      frames: read["frames"]
        .as_array()
        .expect("the frames")
        .iter()
        .map(|frame| AvSeekFrame {
          pts: frame[0].as_i64().expect("a time"),
          samples: frame[1].as_i64().expect("a count"),
          found: Some(frame[2].as_i64().expect("a place")).filter(|&at| at >= 0),
          matches: frame[3].as_u64().expect("a count"),
        })
        .collect(),
    }
  }

  /// Each of `files` read as an application reads a stream through
  /// libavformat's API (`avformat-tags --read`), by its path, the name it
  /// is opened by: probed as `avformat_open_input` probes, then opened
  /// afresh and its first stream decoded whole.
  ///
  /// # Panics
  ///
  /// Where `avformat-tags` is not installed: a law that asks for it never
  /// passes without running.
  pub fn avformat_read(&self, files: &[PathBuf]) -> Vec<AvRead> {
    self.avformat("--read", files)
  }

  /// The same, and the samples FFmpeg hands over of each file, the bytes of
  /// the decoder's floats, the channels interleaved (`avformat-tags
  /// --open`).
  pub fn avformat_open(&self, files: &[PathBuf]) -> Vec<(AvRead, Vec<u8>)> {
    self
      .avformat("--open", files)
      .into_iter()
      .zip(files)
      .map(|(read, file)| (read, handed_over(file, "ffmpeg")))
      .collect()
  }

  /// `avformat-tags` run as `mode` on `files`, and what it prints of each.
  fn avformat(&self, mode: &str, files: &[PathBuf]) -> Vec<AvRead> {
    let output = Command::new("avformat-tags")
      .current_dir(self.dir.path())
      .arg(mode)
      .args(files)
      .stdin(Stdio::null())
      .output()
      .unwrap_or_else(|error| {
        panic!("this law requires avformat-tags (ci/tools.sh), and it does not run: {error}")
      });
    assert!(
      output.status.success(),
      "avformat-tags {mode} fails: {}",
      String::from_utf8_lossy(&output.stderr)
    );
    let name = |value: &serde_json::Value| {
      let bytes: Vec<u8> = value
        .as_array()
        .expect("a name")
        .iter()
        .map(|byte| byte.as_u64().expect("a byte") as u8)
        .collect();
      String::from_utf8(bytes).expect("a name")
    };
    let read: Vec<AvRead> = output
      .stdout
      .split(|&byte| byte == b'\n')
      .filter(|line| !line.is_empty())
      .map(|line| {
        let read: serde_json::Value = serde_json::from_slice(line).expect("JSON");
        AvRead {
          score: read["score"].as_i64().expect("a score"),
          probed: name(&read["probed"]),
          opened: read["open"].as_i64().expect("a code"),
          format: name(&read["format"]),
          duration: read["duration"].as_i64().expect("a duration"),
          frames: read["frames"]
            .as_array()
            .expect("the frames")
            .iter()
            .map(|frame| {
              (
                frame[0].as_u64().expect("a count"),
                frame[1].as_u64().expect("a digest"),
              )
            })
            .collect(),
        }
      })
      .collect();
    assert_eq!(read.len(), files.len(), "a line of each file");
    read
  }

  /// Each of `files` played as an application plays it through libmpg123's
  /// API (`mpg123-tags --open`): opened by its path with the library's
  /// default flags, gapless decoding among them, its length and its kind
  /// of bit rate asked for before a sample is, and decoded to the end.
  ///
  /// # Panics
  ///
  /// Where `mpg123-tags` is not installed: a law that asks for it never
  /// passes without running.
  pub fn mpg123_open(&self, files: &[PathBuf]) -> Vec<Mpg123Open> {
    let output = Command::new("mpg123-tags")
      .current_dir(self.dir.path())
      .arg("--open")
      .args(files)
      .stdin(Stdio::null())
      .output()
      .unwrap_or_else(|error| {
        panic!("this law requires mpg123-tags (ci/tools.sh), and it does not run: {error}")
      });
    assert!(
      output.status.success(),
      "mpg123-tags --open fails: {}",
      String::from_utf8_lossy(&output.stderr)
    );
    let read: Vec<Mpg123Open> = output
      .stdout
      .split(|&byte| byte == b'\n')
      .filter(|line| !line.is_empty())
      .zip(files)
      .map(|(line, file)| {
        let read: serde_json::Value = serde_json::from_slice(line).expect("JSON");
        let number = |field: &str| read[field].as_i64().expect("a number");
        let samples = handed_over(file, "mpg123");
        assert_eq!(samples.len() as i64, number("pcm"), "{file:?}");
        Mpg123Open {
          opened: number("open"),
          length: number("length"),
          vbr: number("vbr"),
          abr: number("abr"),
          end: number("end"),
          samples,
        }
      })
      .collect();
    assert_eq!(read.len(), files.len(), "a line of each file");
    read
  }

  /// What libavformat's API hands an application of `file` once
  /// `avformat_open_input` has opened it — the reader the report calls
  /// FFmpeg — as `avformat-tags` reads it (`ci/avformat-tags.c`, built by
  /// `ci/tools.sh` against FFmpeg 9.0.1's static libraries): the
  /// metadata, the chapters, each stream's metadata, an attached
  /// picture's bytes and the replay gain the stream's coded side data
  /// holds, which FFprobe does not print.
  ///
  /// # Panics
  ///
  /// Where `avformat-tags` is not installed: a law that asks for it never
  /// passes without running.
  pub fn avformat_tags(&self, file: &Path) -> AvTags {
    let output = Command::new("avformat-tags")
      .current_dir(self.dir.path())
      .arg(file)
      .stdin(Stdio::null())
      .output()
      .unwrap_or_else(|error| {
        panic!("this law requires avformat-tags (ci/tools.sh), and it does not run: {error}")
      });
    assert!(
      output.status.success(),
      "avformat-tags fails on {file:?}: {}",
      String::from_utf8_lossy(&output.stderr)
    );
    let read: serde_json::Value = serde_json::from_slice(&output.stdout).expect("JSON");
    let bytes = |value: &serde_json::Value| -> Vec<u8> {
      value
        .as_array()
        .expect("bytes")
        .iter()
        .map(|byte| u8::try_from(byte.as_u64().expect("a byte")).expect("a byte"))
        .collect()
    };
    let dictionary = |value: &serde_json::Value| -> Vec<(Vec<u8>, Vec<u8>)> {
      value
        .as_array()
        .expect("a dictionary")
        .iter()
        .map(|entry| (bytes(&entry[0]), bytes(&entry[1])))
        .collect()
    };
    let number = |value: &serde_json::Value| value.as_i64().expect("a number");
    AvTags {
      open: number(&read["open"]),
      metadata: dictionary(&read["metadata"]),
      chapters: read["chapters"]
        .as_array()
        .expect("chapters")
        .iter()
        .map(|chapter| AvChapter {
          start: number(&chapter["start"]),
          end: number(&chapter["end"]),
          time_base: (number(&chapter["num"]), number(&chapter["den"])),
          metadata: dictionary(&chapter["metadata"]),
        })
        .collect(),
      streams: read["streams"]
        .as_array()
        .expect("streams")
        .iter()
        .map(|stream| AvStream {
          attached: stream["attached"] == 1,
          codec: bytes(&stream["codec"]),
          metadata: dictionary(&stream["metadata"]),
          picture: bytes(&stream["picture"]),
          replay_gain: stream["replaygain"].as_object().map(|gain| AvReplayGain {
            track_gain: number(&gain["track_gain"]),
            track_peak: number(&gain["track_peak"]),
            album_gain: number(&gain["album_gain"]),
            album_peak: number(&gain["album_peak"]),
          }),
        })
        .collect(),
    }
  }

  /// The audio of `file` as mpg123 decodes it, with `args`: 16-bit
  /// samples, the channels interleaved, in the machine's byte order. Its
  /// length is the samples a player hears, mpg123's gapless trim taken
  /// off.
  ///
  /// Of a file it decodes nothing of, it answers no byte, whether or not
  /// it calls that a failure: the laws count what it decodes.
  ///
  /// # Panics
  ///
  /// Where the `mpg123` CLI is not installed: a law that asks for it
  /// never passes without running.
  pub fn mpg123(&self, args: &[&str], file: &Path) -> Vec<u8> {
    Command::new("mpg123")
      .current_dir(self.dir.path())
      .args(["-q", "-s"])
      .args(args)
      .arg(file)
      .stdin(Stdio::null())
      .stderr(Stdio::null())
      .output()
      .unwrap_or_else(|error| {
        panic!("this law requires the mpg123 CLI, and it does not run: {error}")
      })
      .stdout
  }

  /// The audio of `file` as FFmpeg decodes it: 16-bit samples, the
  /// channels interleaved. Its length is the samples a player hears, the
  /// encoder's delay and padding taken off where the file states them.
  pub fn decode(&self, file: &Path) -> Vec<u8> {
    let file = file.to_str().expect("a path");
    self.ffmpeg(&[
      "-i",
      file,
      "-map",
      "0:a:0",
      "-f",
      "s16le",
      "-c:a",
      "pcm_s16le",
      "-",
    ])
  }
}

/// The tags libmpg123's API hands an application ([`Corpus::mpg123_tags`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mpg123Tags {
  /// The ID3v1 tag, where the file ends with one.
  pub v1: Option<Mpg123V1>,
  /// The ID3v2 tag's text, where the library read an ID3v2 tag.
  pub v2: Option<Mpg123V2>,
}

/// An ID3v1 tag as `mpg123_id3` hands it over: its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mpg123V1 {
  /// The title, the artist, the album, the year and the comment, each of
  /// its whole width.
  pub fields: [Vec<u8>; 5],
  /// The genre's byte.
  pub genre: u8,
}

/// An ID3v2 tag as `mpg123_id3` hands it over: UTF-8, a list's values
/// parted by zeros.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mpg123V2 {
  /// The tag's major version: 3 or 4.
  pub version: u8,
  /// The title, the artist, the album, the year, the genre and the
  /// comment: each where a frame gave it.
  pub fields: [Option<Vec<u8>>; 6],
  /// Each text frame, its identifier and its text, in the order the
  /// library holds them: one of each identifier, the last.
  pub text: Vec<([u8; 4], Vec<u8>)>,
  /// Each `TXXX`, its description — as the library holds it, with the
  /// terminator the frame gave it — and its text.
  pub extra: Vec<(Vec<u8>, Vec<u8>)>,
  /// Each picture, as the library holds it where asked to
  /// (`MPG123_PICTURE`).
  pub pictures: Vec<Mpg123Picture>,
}

/// A picture as `mpg123_id3` hands it over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mpg123Picture {
  /// Its type's byte.
  pub kind: u8,
  /// Its description, as UTF-8, with the terminator the frame gave it.
  pub description: Vec<u8>,
  /// Its MIME type, with its terminator.
  pub mime_type: Vec<u8>,
  /// Its data.
  pub data: Vec<u8>,
}

/// `mpg123_read`'s code of the track's end (`MPG123_DONE`, `mpg123.h` in
/// mpg123 1.34.1).
pub const MPG123_DONE: i64 = -12;

/// The code of a feed spent (`MPG123_NEED_MORE`, `mpg123.h`).
pub const MPG123_NEED_MORE: i64 = -10;

/// The frames of `mpg123-tags`' output.
fn mpg123_frames_of(frames: &serde_json::Value) -> Vec<Mpg123Frame> {
  frames
    .as_array()
    .expect("the frames")
    .iter()
    .map(|frame| Mpg123Frame {
      at: frame[0].as_u64().expect("an offset"),
      fresh: frame[1].as_u64().expect("a flag") != 0,
      len: frame[2].as_u64().expect("a length"),
      audio: Mpg123Audio {
        bytes: frame[3].as_u64().expect("a count"),
        digest: frame[4].as_u64().expect("a digest"),
      },
    })
    .collect()
}

/// A file as libmpg123's API reads it as a stream, one way
/// ([`Corpus::mpg123_streams`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mpg123Stream {
  /// What opening answered: `MPG123_OK`, 0.
  pub opened: i64,
  /// The code decoding ended with: [`MPG123_DONE`] at the track's end,
  /// [`MPG123_NEED_MORE`] where the feed is spent.
  pub end: i64,
  /// The bytes of audio decoded: 16-bit samples, the channels
  /// interleaved.
  pub pcm: usize,
  /// The length `mpg123_length64` states once the format is known (-1
  /// where it never is), and once decoding ended.
  pub length: (i64, i64),
  /// The kind of bit rate `mpg123_info2` states once decoding ended
  /// (`vbr`): `MPG123_CBR` 0, `MPG123_VBR` 1, `MPG123_ABR` 2; -1 where it
  /// states none.
  pub vbr: i64,
  /// The average bit rate it states the encoder was set to (`abr_rate`),
  /// in kbit/s; zero where it states none.
  pub abr: i64,
  /// The frames decoded, as [`Corpus::mpg123_frames`] states them.
  pub frames: Vec<Mpg123Frame>,
}

/// The bytes a reader's tool left beside `file`, the samples it handed
/// over, which are taken away.
fn handed_over(file: &Path, reader: &str) -> Vec<u8> {
  let mut name = file.as_os_str().to_owned();
  name.push(format!(".{reader}"));
  let bytes = std::fs::read(&name).expect("the samples");
  std::fs::remove_file(&name).expect("removed");
  bytes
}

/// A file as libmpg123's API plays it ([`Corpus::mpg123_open`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mpg123Open {
  /// What opening answered: `MPG123_OK`, 0.
  pub opened: i64,
  /// The length `mpg123_length64` states once the file is open, before a
  /// sample is asked for; -1 where the format is never known.
  pub length: i64,
  /// The kind of bit rate `mpg123_info2` states then (`vbr`): 0 constant,
  /// 1 variable, 2 average; -1 where it states none.
  pub vbr: i64,
  /// The average bit rate it states then (`abr_rate`), in kbit/s; zero
  /// where it states none.
  pub abr: i64,
  /// The code decoding ended with: [`MPG123_DONE`] at the track's end.
  pub end: i64,
  /// The samples it hands over, the bytes of its 16-bit integers, the
  /// channels interleaved.
  pub samples: Vec<u8>,
}

/// A file as libmpg123's API reads it as a stream: by its path, and fed
/// ([`Corpus::mpg123_streams`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mpg123Streams {
  /// By its path (`mpg123_open`).
  pub path: Mpg123Stream,
  /// Fed (`mpg123_open_feed`, `mpg123_feed`).
  pub feed: Mpg123Stream,
  /// What the library printed reading it both ways.
  pub warnings: String,
}

/// A file read through libavformat's API as a stream
/// ([`Corpus::avformat_read`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvRead {
  /// What the probe answered: the score of the format it picked, or an
  /// error below zero where it picked none.
  pub score: i64,
  /// The format the probe picked, or none.
  pub probed: String,
  /// What `avformat_open_input` answered: 0, or an error below it.
  pub opened: i64,
  /// The format it opened.
  pub format: String,
  /// The stream's duration as FFmpeg hands it over, in samples; -1 where
  /// it states none.
  pub duration: i64,
  /// Of each frame decoded, its samples of each channel and the 64-bit
  /// FNV-1a of their bytes, the decoder's floats, the channels
  /// interleaved.
  pub frames: Vec<(u64, u64)>,
}

impl AvRead {
  /// The samples of each channel decoded.
  pub fn samples(&self) -> u64 {
    self.frames.iter().map(|&(samples, _)| samples).sum()
  }

  /// Whether FFmpeg was sure the file is MPEG audio: its probe picked
  /// MPEG audio's format by a score above 25, which it asks a format to
  /// pass before a file's end (`AVPROBE_SCORE_RETRY`,
  /// `libavformat/avformat.h` 459 in FFmpeg 9.0.1).
  pub fn sure(&self) -> bool {
    self.score > 25 && self.probed == "mp3"
  }
}

/// Where FFmpeg lands seeking a file ([`Corpus::avformat_seek`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvSeek {
  /// What `av_seek_frame` answered: 0, or an error below it.
  pub seek: i64,
  /// The frames decoded after the seek, in order.
  pub frames: Vec<AvSeekFrame>,
}

/// A frame FFmpeg decodes after a seek ([`AvSeek`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AvSeekFrame {
  /// The time FFmpeg hands over with it, in samples.
  pub pts: i64,
  /// Its samples.
  pub samples: i64,
  /// The first sample of the reference's decoded audio at which its
  /// audio stands whole: the frame's true place, where it is anywhere —
  /// not of the first frames after a seek, which a decoder decodes before
  /// its state is whole again.
  pub found: Option<i64>,
  /// At how many samples of the reference its audio stands whole.
  pub matches: u64,
}

impl AvSeek {
  /// Of each frame decoded after the seek whose audio stands at one
  /// place only of the reference: where that places the first sample
  /// decoded after the seek — the frame's place, less the samples decoded
  /// before it — and the time FFmpeg hands over with the frame, less its
  /// place. A frame of silence, or of a signal that repeats, stands at
  /// many places, and places nothing.
  pub fn placed(&self) -> Vec<(i64, i64)> {
    self
      .frames
      .iter()
      .scan(0, |before, frame| {
        let at = *before;
        *before += frame.samples;
        Some((at, frame))
      })
      .filter(|(_, frame)| frame.matches == 1)
      .filter_map(|(before, frame)| frame.found.map(|found| (found - before, frame.pts - found)))
      .collect()
  }
}

/// What libmpg123's API decodes of a file ([`Corpus::mpg123_decoded`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mpg123Decoded {
  /// The code decoding ended with: [`MPG123_DONE`] at the track's end.
  pub end: i64,
  /// The bytes of audio decoded: 16-bit samples, the channels
  /// interleaved.
  pub pcm: usize,
  /// The track's length libmpg123 states.
  pub length: Mpg123Length,
}

/// The track's length in samples `mpg123_length64` states of a file, of
/// a handle as an application opens it (`mpg123-tags`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mpg123Length {
  /// Once the file is opened and its format known: the Info frame's
  /// count where libmpg123 reads one — a layer III stream's alone
  /// (`parse.c` 618 in mpg123 1.34.1) — and otherwise its guess by the
  /// file's size and the first frame's (`mpg123.h`: "It will guess based
  /// on file size if neither Info frame nor scan data are present").
  pub opened: i64,
  /// After `mpg123_scan`, which stores "an accurate length value"; none
  /// where it refuses.
  pub scanned: Option<i64>,
  /// After decoding the file as far as it decodes
  /// ([`Mpg123Decoded::end`]): the frames it read, where it reached the
  /// track's end.
  pub decoded: i64,
}

/// A frame libmpg123's API decodes ([`Corpus::mpg123_frames`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mpg123Frame {
  /// The offset in the file libmpg123 read the frame at
  /// (`mpg123_framepos64`).
  pub at: u64,
  /// Whether it decoded the frame of a fresh decoder
  /// (`MPG123_FRESH_DECODER`): the first frame, and a later one where it
  /// lost the stream and found it anew.
  pub fresh: bool,
  /// The bytes it took the frame to be, its header's four among them
  /// (`mpg123_info2`'s `framesize`): the frame's own where it took the
  /// frame whole. A frame it takes short it decodes of the bytes it took,
  /// and of no more.
  pub len: u64,
  /// The audio it decoded of the frame, gapless decoding off: every
  /// sample of it.
  pub audio: Mpg123Audio,
}

/// The audio libmpg123 decodes of a frame ([`Mpg123Frame::audio`]):
/// 16-bit samples, the channels interleaved, held to by their count and
/// a digest. Two frames of the same count and digest are of the same
/// samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mpg123Audio {
  /// The bytes of the samples.
  pub bytes: u64,
  /// Their 64-bit FNV-1a digest.
  pub digest: u64,
}

/// The audio libmpg123 decodes of each frame it reads
/// ([`Mpg123Frame::audio`]), in order: of two files the same where it
/// decodes the same samples.
pub fn mpg123_audio(frames: &[Mpg123Frame]) -> Vec<Mpg123Audio> {
  frames.iter().map(|frame| frame.audio).collect()
}

/// Whether libmpg123 read a stream's frames where they were written, of
/// the frames it decoded ([`Corpus::mpg123_frames`]) and of the offsets
/// the frames were written at: each frame at its offset, and no other,
/// of the decoder of the first. Not the bytes it took each to be
/// ([`Mpg123Frame::len`]): a last frame it takes short it reads at its
/// offset, of the first's decoder, and finds no frame after.
pub fn mpg123_read_right(frames: &[Mpg123Frame], offsets: &[u64]) -> bool {
  frames
    .iter()
    .map(|frame| frame.at)
    .eq(offsets.iter().copied())
    && frames
      .iter()
      .enumerate()
      .all(|(index, frame)| frame.fresh == (index == 0))
}

/// What libavformat's API hands an application of a file
/// ([`Corpus::avformat_tags`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvTags {
  /// What `avformat_open_input` answered: zero, or an error below it of a
  /// file it opened nothing of.
  pub open: i64,
  /// The file's metadata, key and value, in the dictionary's order.
  pub metadata: Vec<(Vec<u8>, Vec<u8>)>,
  /// The chapters.
  pub chapters: Vec<AvChapter>,
  /// The streams: the audio, then each attached picture.
  pub streams: Vec<AvStream>,
}

impl AvTags {
  /// The value of the file's metadata under `key`, the first.
  pub fn get(&self, key: &str) -> Option<&[u8]> {
    lookup(&self.metadata, key)
  }

  /// The attached pictures' streams, in order.
  pub fn pictures(&self) -> impl Iterator<Item = &AvStream> {
    self.streams.iter().filter(|stream| stream.attached)
  }
}

/// The value of `dictionary` under `key`, the first, case as written.
fn lookup<'d>(dictionary: &'d [(Vec<u8>, Vec<u8>)], key: &str) -> Option<&'d [u8]> {
  dictionary
    .iter()
    .find(|(held, _)| held == key.as_bytes())
    .map(|(_, value)| value.as_slice())
}

/// A chapter as libavformat hands it over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvChapter {
  /// Its start, in its time base.
  pub start: i64,
  /// Its end.
  pub end: i64,
  /// Its time base: a numerator and a denominator.
  pub time_base: (i64, i64),
  /// Its metadata.
  pub metadata: Vec<(Vec<u8>, Vec<u8>)>,
}

impl AvChapter {
  /// The value of its metadata under `key`, the first.
  pub fn get(&self, key: &str) -> Option<&[u8]> {
    lookup(&self.metadata, key)
  }
}

/// A stream as libavformat hands it over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvStream {
  /// Whether it is an attached picture.
  pub attached: bool,
  /// Its codec's name.
  pub codec: Vec<u8>,
  /// Its metadata.
  pub metadata: Vec<(Vec<u8>, Vec<u8>)>,
  /// An attached picture's bytes: its packet; empty of any other stream.
  pub picture: Vec<u8>,
  /// The replay gain of its coded side data, where it has one.
  pub replay_gain: Option<AvReplayGain>,
}

impl AvStream {
  /// The value of its metadata under `key`, the first.
  pub fn get(&self, key: &str) -> Option<&[u8]> {
    lookup(&self.metadata, key)
  }
}

/// `AVReplayGain`, as a stream's coded side data holds it: gains in
/// hundred-thousandths of a decibel, `i32::MIN` where unknown; peaks in
/// hundred-thousandths of full scale, zero where unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AvReplayGain {
  /// The track's gain.
  pub track_gain: i64,
  /// The track's peak.
  pub track_peak: i64,
  /// The album's gain.
  pub album_gain: i64,
  /// The album's peak.
  pub album_peak: i64,
}

/// One of the corpus's sources: a signal, and how libmp3lame codes it.
#[derive(Debug, Clone, Copy)]
pub struct Source {
  /// Its name in the corpus.
  pub name: &'static str,
  /// The lavfi graph that makes the signal.
  pub signal: &'static str,
  /// The samples the signal holds, per channel.
  pub samples: u64,
  /// The sample rate.
  pub sample_rate: u32,
  /// The channels.
  pub channels: u8,
  /// The encoder's arguments.
  pub coding: &'static [&'static str],
  /// Whether the frames differ in bit rate.
  pub vbr: bool,
  /// The bit rate the encoder was set to, which is what FFmpeg's muxer
  /// reads from the codec parameters: zero for a variable bit rate.
  pub bit_rate: u32,
}

/// A signal that alternates a second of sweep with a second of silence
/// on one channel, so a variable bit rate encoder's frames differ widely.
macro_rules! sweep {
  ($rate:literal, $seconds:literal) => {
    concat!(
      "aevalsrc=0.4*sin(2*PI*(300+200*t)*t)*gt(mod(t\\,2)\\,1)|0.3*sin(2*PI*660*t):s=",
      $rate,
      ":d=",
      $seconds
    )
  };
}

/// The sources: every version of the format, one channel and two, at a
/// constant bit rate and a variable one — so each of the four places a
/// Xing tag lies at is met.
pub const SOURCES: &[Source] = &[
  Source {
    name: "mpeg1-stereo-cbr",
    signal: "sine=frequency=440:sample_rate=44100:duration=3",
    samples: 132_300,
    sample_rate: 44_100,
    channels: 2,
    coding: &["-ac", "2", "-b:a", "128k"],
    vbr: false,
    bit_rate: 128_000,
  },
  Source {
    name: "mpeg1-stereo-vbr",
    signal: sweep!("48000", "12"),
    samples: 576_000,
    sample_rate: 48_000,
    channels: 2,
    coding: &["-q:a", "5"],
    vbr: true,
    bit_rate: 0,
  },
  Source {
    name: "mpeg1-mono-cbr",
    signal: "sine=frequency=330:sample_rate=32000:duration=2",
    samples: 64_000,
    sample_rate: 32_000,
    channels: 1,
    coding: &["-ac", "1", "-b:a", "64k"],
    vbr: false,
    bit_rate: 64_000,
  },
  Source {
    name: "mpeg2-stereo-vbr",
    signal: sweep!("24000", "8"),
    samples: 192_000,
    sample_rate: 24_000,
    channels: 2,
    coding: &["-q:a", "6"],
    vbr: true,
    bit_rate: 0,
  },
  Source {
    name: "mpeg2-mono-cbr",
    signal: "sine=frequency=440:sample_rate=22050:duration=3",
    samples: 66_150,
    sample_rate: 22_050,
    channels: 1,
    coding: &["-ac", "1", "-b:a", "32k"],
    vbr: false,
    bit_rate: 32_000,
  },
  Source {
    name: "mpeg25-mono-vbr",
    signal: "aevalsrc=0.4*sin(2*PI*(300+200*t)*t)*gt(mod(t\\,2)\\,1):s=11025:d=8",
    samples: 88_200,
    sample_rate: 11_025,
    channels: 1,
    coding: &["-q:a", "7"],
    vbr: true,
    bit_rate: 0,
  },
  Source {
    name: "mpeg25-stereo-cbr",
    signal: "sine=frequency=220:sample_rate=8000:duration=3",
    samples: 24_000,
    sample_rate: 8_000,
    channels: 2,
    coding: &["-ac", "2", "-b:a", "24k"],
    vbr: false,
    bit_rate: 24_000,
  },
];

impl Corpus {
  /// The MP3 FFmpeg's own muxer writes of `source`, coded by libmp3lame,
  /// with `more` arguments before the output's name: the file the laws
  /// take their frames from, and compare with.
  pub fn reference(&self, source: &Source, name: &str, more: &[&str]) -> Vec<u8> {
    let mut args = vec!["-f", "lavfi", "-i", source.signal];
    args.extend_from_slice(more);
    args.extend_from_slice(&["-c:a", "libmp3lame"]);
    args.extend_from_slice(source.coding);
    args.extend_from_slice(&["-f", "mp3", name]);
    self.ffmpeg(&args);
    std::fs::read(self.path(name)).expect("the reference")
  }
}

/// The `lame` CLI, and a directory for what it makes.
pub struct Lame {
  dir: tempfile::TempDir,
}

impl Lame {
  /// The CLI.
  ///
  /// # Panics
  ///
  /// Where it is not installed: a law that asks for it never passes
  /// without running.
  pub fn new() -> Self {
    let runs = Command::new("lame")
      .arg("--version")
      .stdin(Stdio::null())
      .stdout(Stdio::null())
      .stderr(Stdio::null())
      .status()
      .is_ok_and(|status| status.success());
    assert!(runs, "this law requires the lame CLI, and it does not run");
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("a directory");
    Self { dir }
  }

  /// Writes `bytes` as the file `name`, and answers its path.
  pub fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
    let path = self.dir.path().join(name);
    std::fs::write(&path, bytes).expect("written");
    path
  }

  /// The MP3 file LAME makes of `wave` under `args`.
  pub fn encode(&self, name: &str, wave: &[u8], args: &[&str]) -> Vec<u8> {
    let source = self.put(&format!("{name}.wav"), wave);
    let made = self.dir.path().join(format!("{name}.mp3"));
    let output = Command::new("lame")
      .arg("--quiet")
      .args(args)
      .arg(&source)
      .arg(&made)
      .stdin(Stdio::null())
      .output()
      .expect("lame runs");
    assert!(
      output.status.success(),
      "lame {args:?} failed: {}",
      String::from_utf8_lossy(&output.stderr)
    );
    std::fs::read(made).expect("LAME's file")
  }
}

/// A WAV file of `seconds` of 16-bit digital silence.
pub fn silence(sample_rate: u32, channels: u16, seconds: u32) -> Vec<u8> {
  let mut wave = wave(sample_rate, channels, seconds);
  wave[44..].fill(0);
  wave
}

/// A WAV file of `seconds` of 16-bit sound: a sweep that is loud and
/// quiet by turns, and noise in bursts — so that a variable bit rate
/// varies.
pub fn wave(sample_rate: u32, channels: u16, seconds: u32) -> Vec<u8> {
  let frames = sample_rate * seconds;
  let data_len = frames * channels as u32 * 2;
  let mut wave = Vec::with_capacity(44 + data_len as usize);
  wave.extend_from_slice(b"RIFF");
  wave.extend_from_slice(&(36 + data_len).to_le_bytes());
  wave.extend_from_slice(b"WAVEfmt ");
  wave.extend_from_slice(&16u32.to_le_bytes());
  wave.extend_from_slice(&1u16.to_le_bytes());
  wave.extend_from_slice(&channels.to_le_bytes());
  wave.extend_from_slice(&sample_rate.to_le_bytes());
  wave.extend_from_slice(&(sample_rate * channels as u32 * 2).to_le_bytes());
  wave.extend_from_slice(&(channels * 2).to_le_bytes());
  wave.extend_from_slice(&16u16.to_le_bytes());
  wave.extend_from_slice(b"data");
  wave.extend_from_slice(&data_len.to_le_bytes());

  let mut state = 0x9E37_79B9_7F4A_7C15u64;
  for n in 0..frames {
    let t = n as f64 / sample_rate as f64;
    let turn = core::f64::consts::TAU * t;
    let sweep = (turn * (200.0 + 90.0 * t)).sin();
    let level = 0.1 + 0.4 * (0.5 + 0.5 * (turn * 0.7).sin());
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    let noise = (state >> 40) as f64 / (1u64 << 23) as f64 - 1.0;
    let burst = if ((t * 2.0) as u64).is_multiple_of(3) {
      0.25
    } else {
      0.0
    };
    for channel in 0..channels {
      let side = if channel == 0 { 1.0 } else { 0.6 };
      let sample = (level * sweep * side + burst * noise).clamp(-1.0, 1.0);
      wave.extend_from_slice(&((sample * 32767.0) as i16).to_le_bytes());
    }
  }
  wave
}
