//! Is what a reader says of a file when it opens it, and what it then
//! hands over, the truth about the source?
//!
//! An application opens a file by its path, asks how long it is and what
//! kind of bit rate it has, and plays it. Law S1 does so with FFmpeg and
//! libmpg123, of streams real encoders' frames make — whole, cut and
//! joined — and holds every answer and every sample to the source. What
//! differs, the report names, or, where the writer cannot see it, the
//! README says: by a table written by hand here, which says what each line
//! of the report is true of.

// The CLIs cannot be run under Miri.
#![cfg(not(miri))]

mod support;

use std::{
  collections::{BTreeSet, HashMap},
  ops::Range,
  path::PathBuf,
};

use mpegoat::{
  BitRateKind, Encoder, FrameHeader, Gapless, Id3v1, Layer, Options, Reader, Sink, Uncarried,
  Version,
};
use support::{Corpus, Lame, Parsed, wave, write};

/// The samples a layer III decoder delays its output by.
const DECODER_DELAY: usize = 529;

/// The samples a decoder carries from a frame into the next: half a window
/// of layer III's transform, 576, and the polyphase filterbank's 481.
const CARRIED: usize = 576 + 481;

/// What a reader says or hands over that is not the source's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Difference {
  /// It decodes no sample.
  Undecoded,
  /// The duration it states of the file once it is open.
  Duration,
  /// The sample it starts at.
  Start,
  /// The sample it ends at.
  End,
  /// The first samples, past those a decoder carries from a frame into the
  /// next.
  Sound,
  /// The kind of bit rate.
  Kind,
  /// The samples a decoder carries, at the start of a cut or of a piece
  /// joined on.
  Carried,
  /// The first samples of a piece joined on, past those.
  Seam,
  /// The padding and delay between two recordings joined.
  Between,
}

use Difference::{Between, Carried, Duration, End, Kind, Seam, Sound, Start, Undecoded};

/// A line of the report, a reader, and what the line says of it: where the
/// report has the line, the reader answers one of these otherwise than the
/// source, but for a guess that comes out right ([`guessed`]); and where it
/// answers one so, the report has such a line.
const NAMES: &[(&str, Reader, &[Difference])] = &[
  ("FrameCount", Reader::Ffmpeg, &[Duration]),
  ("FrameCount", Reader::Mpg123, &[Duration]),
  ("BitRateKind", Reader::Mpg123, &[Kind]),
  ("FreeFormat", Reader::Ffmpeg, &[Undecoded]),
  ("ShortStream", Reader::Ffmpeg, &[Undecoded]),
  ("ReservoirCut", Reader::Ffmpeg, &[Sound]),
  ("ReservoirCut", Reader::Mpg123, &[Sound]),
  ("Gapless", Reader::Ffmpeg, &[Duration, Start, End]),
  ("Gapless", Reader::Mpg123, &[Duration, Start, End]),
  ("GaplessUnheeded", Reader::Ffmpeg, &[Duration, Start, End]),
  ("PaddingBelowDecoderDelay", Reader::Ffmpeg, &[End]),
  ("PaddingBelowDecoderDelay", Reader::Mpg123, &[Duration, End]),
  ("DecoderDelayTrimmed, FFmpeg", Reader::Ffmpeg, &[Start]),
  (
    "DecoderDelayTrimmed, mpg123",
    Reader::Mpg123,
    &[Duration, Start, End],
  ),
];

/// What no line says, as the writer cannot see it, and where the README
/// says it.
const SAID: &[(Difference, &str)] = &[
  (
    Carried,
    "the first 1,057 samples of a cut, and of every piece joined on, are not the source's",
  ),
  (Seam, "does not see the seam, and reports nothing there"),
  (
    Between,
    "keeps the first's padding and the second's delay between them",
  ),
];

/// The lines of these streams that are of none of it, and the laws that
/// hold them.
const ASIDE: &[(&str, &str)] = &[
  ("SeekTable", "W5"),
  ("AudioChecksum", "W5"),
  ("Encoder", "W5"),
  ("Id3v1", "W5"),
  ("LowProbeScore", "B22"),
];

/// Whether `line` is of a guess of `reader`'s, which may be right: the
/// duration FFmpeg estimates of a stream that counts no frames; and the
/// kind of frames of more than one bit rate, where the caller did not say
/// it is `variable`, which libmpg123 takes them for.
fn guessed(line: &str, reader: Reader, variable: bool, told: bool) -> bool {
  match line {
    "FrameCount" => reader == Reader::Ffmpeg,
    "BitRateKind" => variable && !told,
    _ => false,
  }
}

/// The name of a line, as the tables have it: its reader with it, where it
/// is one reader's.
fn name(line: &Uncarried) -> String {
  let written = format!("{line:?}");
  let name = written.split([' ', '{']).next().expect("a name");
  match line {
    Uncarried::DecoderDelayTrimmed { reader } => format!("{name}, {reader}"),
    _ => name.to_owned(),
  }
}

/// A recording, as its encoder made it: its frames, and the samples it put
/// before the sound and after it.
struct Recording {
  frames: Vec<Vec<u8>>,
  around: (u32, u32),
}

/// An encoder, as it was set, and what it made: of one half of the sound,
/// of the other, and of the other at a lower bit rate.
struct Source {
  name: &'static str,
  layer: Layer,
  channels: usize,
  kind: BitRateKind,
  recordings: Vec<Recording>,
}

impl Source {
  /// The samples of each channel a frame decodes to.
  const fn samples(&self) -> usize {
    match self.layer {
      Layer::I => 384,
      _ => 1152,
    }
  }
}

/// Two sounds of a second, one after the other in one of two.
fn sounds() -> [Vec<u8>; 2] {
  let (whole, head) = (wave(44_100, 2, 2), wave(44_100, 2, 1));
  let half = head.len() - 44;
  [0, 1].map(|index| [&head[..44], &whole[44 + index * half..][..half]].concat())
}

/// What LAME makes of the two sounds as it is set by `args`, and of the
/// second as it is set by `lower`.
fn lames(
  lame: &Lame,
  name: &'static str,
  kind: BitRateKind,
  args: &[&str],
  lower: Option<&[&str]>,
) -> Source {
  let made = |sound: &[u8], args: &[&str]| {
    let args = [&["--resample", "44.1"], args].concat();
    let file = lame.encode("source", sound, &args);
    let parsed = Parsed::read(&file);
    let xing = parsed.xing().expect("LAME's Xing frame");
    Recording {
      frames: parsed.audio().iter().map(|frame| frame.to_vec()).collect(),
      around: (xing.delay, xing.padding),
    }
  };
  let sounds = sounds();
  let mut recordings = vec![made(&sounds[0], args), made(&sounds[1], args)];
  recordings.extend(lower.map(|args| made(&sounds[1], args)));
  Source {
    name,
    layer: Layer::III,
    channels: 2,
    kind,
    recordings,
  }
}

/// LAME at a constant, an average and a variable bit rate.
fn rates(lame: &Lame) -> Vec<Source> {
  let lower = Some(&["-b", "64"][..]);
  [
    ("LAME, constant", BitRateKind::Constant, ["-b", "128"]),
    ("LAME, average", BitRateKind::Average, ["--abr", "128"]),
    ("LAME, variable", BitRateKind::Variable, ["-V", "2"]),
  ]
  .map(|(name, kind, args)| lames(lame, name, kind, &args, lower))
  .into()
}

/// The name of the one source FFmpeg decodes nothing of.
const FREE: &str = "LAME, free format";

/// Every source: LAME at a constant, an average and a variable bit rate,
/// without a reservoir, with a CRC and in free format; FFmpeg's layer II
/// encoder; and layer I, of which no encoder is at hand.
fn sources(corpus: &Corpus, lame: &Lame) -> Vec<Source> {
  let constant = BitRateKind::Constant;
  let mut sources = rates(lame);
  for (name, args, lower) in [
    (
      "LAME, no reservoir",
      &["-b", "128", "--nores"][..],
      Some(&["-b", "64", "--nores"][..]),
    ),
    ("LAME, CRC", &["-b", "128", "-p"], Some(&["-b", "64", "-p"])),
    // Of one length, every frame: no other rate joins it.
    (FREE, &["-b", "400", "--freeformat"], None),
  ] {
    sources.push(lames(lame, name, constant, args, lower));
  }
  let sounds = sounds();
  // FFmpeg's encoder states no padding; its delay is the filterbank's.
  let made = |sound: &[u8], rate: &str| {
    corpus.put("source.wav", sound);
    corpus.ffmpeg(&[
      "-i",
      "source.wav",
      "-c:a",
      "mp2",
      "-b:a",
      rate,
      "source.mp2",
    ]);
    let file = std::fs::read(corpus.path("source.mp2")).expect("FFmpeg's file");
    Recording {
      frames: Parsed::read(&file)
        .frames
        .iter()
        .map(|frame| frame.to_vec())
        .collect(),
      around: (481, 0),
    }
  };
  sources.push(Source {
    name: "FFmpeg, layer II",
    layer: Layer::II,
    channels: 2,
    kind: constant,
    recordings: vec![
      made(&sounds[0], "192k"),
      made(&sounds[1], "192k"),
      made(&sounds[1], "64k"),
    ],
  });
  sources.push(Source {
    name: "layer I",
    layer: Layer::I,
    channels: 1,
    kind: constant,
    recordings: [(6, 192_000, 1), (6, 192_000, 2), (4, 128_000, 3)]
      .map(|(index, rate, seed)| Recording {
        frames: layer_one(index, rate, seed),
        around: (481, 0),
      })
      .into(),
  });
  sources
}

/// A second of layer I frames of one channel at 44.1 kHz, of the bit
/// rate `rate`, whose index is `index`: padded where an encoder pads, to
/// keep the rate; eight subbands of eight bits, told apart by `seed`.
fn layer_one(index: u8, rate: usize, seed: u64) -> Vec<Vec<u8>> {
  let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
  let due = |frames: usize| 12 * rate * frames / 44_100;
  (0..115)
    .map(|at| {
      let slots = due(at + 1) - due(at);
      let padded = slots > due(1);
      let mut frame = vec![0u8; 4 * slots];
      frame[..4].copy_from_slice(&[0xFF, 0xFF, index << 4 | u8::from(padded) << 1, 0xC0]);
      let mut bit = 32;
      let mut put = |value: u64, width: u32| {
        for place in (0..width).rev() {
          frame[bit / 8] |= ((value >> place & 1) as u8) << (7 - bit % 8);
          bit += 1;
        }
      };
      // Of 32 allocations, eight of eight bits, whose code is seven; a
      // scalefactor each; and twelve samples each, none all ones.
      (0..32).for_each(|subband| put(if subband < 8 { 7 } else { 0 }, 4));
      (0..8).for_each(|subband| put(6 + subband, 6));
      for _ in 0..12 * 8 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        put(state % 255, 8);
      }
      frame
    })
    .collect()
}

/// A stream made of the source: its pieces, each some frames of one of the
/// recordings, and the kind of bit rate it has.
struct Made {
  name: &'static str,
  pieces: Vec<(usize, Range<usize>)>,
  kind: BitRateKind,
}

/// Every stream made of `source`.
fn made_of(source: &Source) -> Vec<Made> {
  let lens: Vec<usize> = source
    .recordings
    .iter()
    .map(|recording| recording.frames.len())
    .collect();
  let (from, to) = (lens[0] / 3, lens[0] - lens[0] / 4);
  let made = |name, pieces: &[(usize, Range<usize>)]| Made {
    name,
    pieces: pieces.to_vec(),
    kind: source.kind,
  };
  let mut all = vec![
    made("whole", &[(0, 0..lens[0])]),
    made("cut at the start", &[(0, from..lens[0])]),
    made("cut at the end", &[(0, 0..to)]),
    made("cut at both", &[(0, from..to)]),
    made("two joined", &[(0, 0..lens[0]), (1, 0..lens[1])]),
    made("two cuts joined", &[(0, from..to), (1, from..lens[1])]),
  ];
  if let Some(&len) = lens.get(2) {
    all.push(Made {
      kind: BitRateKind::Variable,
      ..made(
        "two of two bit rates joined",
        &[(0, 0..lens[0]), (2, 0..len)],
      )
    });
  }
  all
}

/// Of a layer III frame, the bytes before it its audio starts at, and the
/// bytes it has for audio, its own and later frames'.
fn reservoir(frame: &[u8]) -> (usize, usize) {
  let header = FrameHeader::parse(frame[..4].try_into().expect("four bytes")).expect("a header");
  let at = if protected(frame) { 6 } else { 4 };
  let bits = usize::from(frame[at]) << 8 | usize::from(frame[at + 1]);
  let before = match header.version() {
    Version::Mpeg1 => bits >> 7,
    _ => bits >> 8,
  };
  (before, frame.len() - at - header.side_info_len())
}

/// Whether a frame has a CRC.
fn protected(frame: &[u8]) -> bool {
  frame[1] & 1 == 0
}

/// How many of `frames`, layer III's, are up to the last one decoded
/// without all its audio, by a reader that has no more than they hold:
/// those whose audio starts before them all. `blanks` is of libmpg123,
/// which blanks such a frame's side information and, of a frame with a CRC,
/// two bytes past it, the first it has for audio (`layer3.c` 189 in mpg123
/// 1.34.1): a later frame whose audio holds those lacks them too.
fn lacking(frames: &[Vec<u8>], blanks: bool) -> usize {
  // Each frame's audio among what all of them hold, from its start to the
  // next one's.
  let mut held = 0;
  let mut starts = Vec::new();
  let mut rooms = Vec::new();
  for frame in frames {
    let (before, room) = reservoir(frame);
    starts.push(held as i64 - before as i64);
    rooms.push(held as i64);
    held += room;
  }
  let lacks = starts.iter().take_while(|start| **start < 0).count();
  if lacks == 0 || !blanks || !protected(&frames[0]) {
    return lacks;
  }
  let blanked = |at: usize| {
    let end = starts.get(at + 1).copied().unwrap_or(held as i64);
    let mut rooms = rooms[..lacks].iter();
    rooms.any(|room| starts[at] < room + 2 && *room < end)
  };
  let after = (lacks..frames.len()).rfind(|at| blanked(*at));
  after.map_or(lacks, |last| last + 1)
}

/// One reader's samples: so many bytes to each, and so near to the
/// source's where they are the same — a step of 16 bits, as what a decoder
/// rounds to one hangs on where it started: libmpg123's sums on where its
/// buffers stand, and FFmpeg's, of layers I and II, on what it rounded off
/// the samples before.
#[derive(Clone, Copy)]
struct Sample {
  len: usize,
  near: fn(&[u8], &[u8]) -> bool,
}

const FLOAT: Sample = Sample {
  len: 4,
  near: |one, other| {
    let of = |bytes: &[u8]| f32::from_ne_bytes(bytes.try_into().expect("four bytes"));
    (of(one) - of(other)).abs() <= 1.0 / 32_768.0
  },
};

const INTEGER: Sample = Sample {
  len: 2,
  near: |one, other| {
    let of = |bytes: &[u8]| i16::from_ne_bytes(bytes.try_into().expect("two bytes"));
    of(one).abs_diff(of(other)) <= 1
  },
};

impl Sample {
  /// Whether every sample of `one` is `other`'s.
  fn same(self, one: &[u8], other: &[u8]) -> bool {
    one == other
      || one.len() == other.len()
        && one
          .chunks_exact(self.len)
          .zip(other.chunks_exact(self.len))
          .all(|(one, other)| (self.near)(one, other))
  }
}

/// What a reader says of a file it opened by its path, and what it hands
/// over of it.
struct Said {
  reader: Reader,
  /// The duration it states, in samples of each channel.
  duration: i64,
  /// The kind of bit rate, of the reader that hands one over.
  kind: Option<BitRateKind>,
  samples: Vec<u8>,
}

/// A source, and each of its recordings as each reader decodes it: of its
/// frames and nothing else, from the first to the last.
struct Played<'a> {
  corpus: &'a Corpus,
  source: &'a Source,
  suffix: &'static str,
  alone: [(Sample, Vec<Vec<u8>>); 2],
}

impl<'a> Played<'a> {
  fn new(corpus: &'a Corpus, source: &'a Source) -> Self {
    let suffix = match source.layer {
      Layer::I => "mp1",
      Layer::II => "mp2",
      Layer::III => "mp3",
    };
    let files: Vec<_> = source
      .recordings
      .iter()
      .enumerate()
      .map(|(index, recording)| {
        let name = format!("alone{index}.{suffix}");
        corpus.put(&name, &recording.frames.concat())
      })
      .collect();
    let ffmpeg = corpus.avformat_open(&files).into_iter();
    let mpg123 = corpus.mpg123_open(&files).into_iter();
    Self {
      corpus,
      source,
      suffix,
      alone: [
        (FLOAT, ffmpeg.map(|read| read.1).collect()),
        (INTEGER, mpg123.map(|read| read.samples).collect()),
      ],
    }
  }

  /// The frames of `pieces`, in order.
  fn frames(&self, pieces: &[(usize, Range<usize>)]) -> impl Iterator<Item = &'a [u8]> + use<'a> {
    let recordings = &self.source.recordings;
    let frames: Vec<&[u8]> = pieces
      .iter()
      .flat_map(|(recording, range)| &recordings[*recording].frames[range.clone()])
      .map(Vec::as_slice)
      .collect();
    frames.into_iter()
  }

  /// What the source has of `pieces`, as each reader decodes it.
  fn decoded(&self, pieces: &[(usize, Range<usize>)]) -> Decoded {
    let frame = self.source.samples();
    let mut len = 0;
    let mut starts = Vec::new();
    for (recording, range) in pieces {
      let frames = &self.source.recordings[*recording].frames[range.clone()];
      // Past a seam a reader finds bytes enough, the piece before's, and
      // blanks none.
      starts.push((
        len,
        [false, starts.is_empty()].map(|blanks| match self.source.layer {
          Layer::III => match lacking(frames, blanks) {
            0 => 0,
            lacking => lacking * frame + CARRIED,
          },
          _ => 0,
        }),
      ));
      len += range.len() * frame;
    }
    let samples = self.alone.each_ref().map(|(sample, recordings)| {
      let all = frame * self.source.channels * sample.len;
      let mut samples = Vec::with_capacity(len / frame * all);
      for (recording, range) in pieces {
        // None, where the reader decodes none of it.
        let held = recordings[*recording].get(range.start * all..range.end * all);
        samples.extend_from_slice(held.unwrap_or_default());
      }
      (*sample, samples)
    });
    Decoded {
      samples,
      channels: self.source.channels,
      len,
      pieces: starts,
    }
  }

  /// What each reader says of each of `files`, and hands over.
  fn open(&self, files: &[PathBuf]) -> Vec<[Said; 2]> {
    let ffmpeg = self.corpus.avformat_open(files).into_iter();
    ffmpeg
      .zip(self.corpus.mpg123_open(files))
      .zip(files)
      .map(|(((read, samples), mpg123), file)| {
        assert_eq!(mpg123.end, support::MPG123_DONE, "{file:?}");
        [
          Said {
            reader: Reader::Ffmpeg,
            duration: read.duration,
            kind: None,
            samples,
          },
          Said {
            reader: Reader::Mpg123,
            duration: mpg123.length,
            // `enum mpg123_vbr`.
            kind: Some(match mpg123.vbr {
              0 => BitRateKind::Constant,
              1 => BitRateKind::Variable,
              2 => BitRateKind::Average,
              vbr => panic!("{file:?}: a kind of {vbr}"),
            }),
            samples: mpg123.samples,
          },
        ]
      })
      .collect()
  }
}

/// What the source has of a stream's frames: every sample they decode to,
/// in order, as each reader decodes the recordings they are from.
struct Decoded {
  samples: [(Sample, Vec<u8>); 2],
  channels: usize,
  /// The samples of each channel.
  len: usize,
  /// Where each piece starts, and up to where past it each reader's samples
  /// lack the audio before the cut.
  pieces: Vec<(usize, [usize; 2])>,
}

impl Decoded {
  /// The samples that are the sound where the caller states `gapless`: past
  /// the end of the stream's, where the last are still in the decoder.
  fn sound(&self, source: &Source, gapless: Gapless) -> Range<usize> {
    // Layer III's decoder is late by a delay of its own besides.
    let late = if source.layer == Layer::III {
      DECODER_DELAY
    } else {
      0
    };
    usize::from(gapless.delay()) + late..self.len - usize::from(gapless.padding()) + late
  }

  /// The samples of each channel a reader hands over.
  fn len_of(&self, index: usize, said: &Said) -> usize {
    said.samples.len() / self.channels / self.samples[index].0.len
  }

  /// What the reader at `index` says and hands over otherwise than the
  /// source, whose samples of `sound` are the sound.
  fn differences(
    &self,
    index: usize,
    said: &Said,
    sound: &Range<usize>,
    what: &str,
  ) -> BTreeSet<Difference> {
    let (sample, source) = &self.samples[index];
    let all = sample.len * self.channels;
    let len = self.len_of(index, said);
    if len == 0 {
      return BTreeSet::from([Undecoded]);
    }
    let mut found = BTreeSet::new();
    if said.duration != sound.len() as i64 {
      found.insert(Duration);
    }
    // Where it starts, by what it hands over past its middle: the place of
    // the source where the same samples are.
    let window = len * 5 / 8 * all..(len * 5 / 8 + 1000) * all;
    let start = (0..=4 * 1152)
      .find(|start| {
        source
          .get(window.start + start * all..window.end + start * all)
          .is_some_and(|there| sample.same(&said.samples[window.clone()], there))
      })
      .unwrap_or_else(|| panic!("{what}: the samples are none of the source's"));
    if start != sound.start {
      found.insert(Start);
    }
    if start + len != sound.end {
      found.insert(End);
    }
    // And each sample against the source's at its place.
    let held = &source[start * all..(start + len) * all];
    let pairs = said.samples.chunks_exact(all).zip(held.chunks_exact(all));
    for (at, (one, other)) in pairs.enumerate() {
      if sample.same(one, other) {
        continue;
      }
      let at = start + at;
      let of = |&(_, &(from, _)): &(usize, &(usize, [usize; 2]))| from <= at;
      let mut pieces = self.pieces.iter().enumerate();
      let (piece, &(from, lacking)) = pieces.rfind(of).expect("a piece");
      found.insert(match at - from {
        0..CARRIED => Carried,
        past if past < lacking[index] && piece == 0 => Sound,
        past if past < lacking[index] => Seam,
        past => panic!("{what}: sample {past} of piece {piece} is not the source's"),
      });
    }
    found
  }
}

/// **S1 — what a reader says of a file it opens, and what it then hands
/// over, is the source's, or is named.** Of frames LAME made at a constant,
/// an average and a variable bit rate, without a reservoir, with a CRC and
/// in free format, of FFmpeg's layer II and of layer I: whole; cut at the
/// start, at the end, and at both; two recordings joined, two cuts joined,
/// and two of different bit rates — each with an encoder's name and
/// without, its delay and padding stated and not, its kind of bit rate
/// stated and not, with an ID3v1 tag and without, into a sink that seeks
/// and one that does not. FFmpeg's libavformat and libmpg123 open each
/// file by its path, state its duration — libmpg123 the kind of bit rate
/// with it — and decode it.
///
/// The source is the same frames as the reader decodes them of the
/// recordings they are from, each whole and alone; of them the caller
/// states which are the sound, by the delay and padding, or that all are.
/// The duration stated is theirs; the first sample handed over is the
/// first of them, the last the last, and each the source's at its place;
/// and the kind is the encoder's, a variable one of two bit rates joined.
/// Every difference has a line in the report that says so of that reader,
/// and every line a difference it says ([`NAMES`]), but of what the writer
/// cannot see, which the README says ([`SAID`]). No cell of the table
/// stands for nothing.
#[test]
#[ignore = "requires the ffmpeg and lame CLIs, avformat-tags and mpg123-tags"]
fn s1_what_a_reader_says_and_hands_over_is_the_sources_or_named() {
  let (corpus, lame) = (Corpus::new(), Lame::new());
  let readme = include_str!("../README.md");
  for (_, words) in SAID {
    assert!(readme.contains(words), "the README does not say: {words}");
  }

  let mut seen: HashMap<(&str, Reader, Difference), usize> = HashMap::new();
  let mut lucky: HashMap<(&str, Reader), usize> = HashMap::new();
  let mut files = 0;
  for source in sources(&corpus, &lame) {
    let played = Played::new(&corpus, &source);
    for made in made_of(&source) {
      let decoded = played.decoded(&made.pieces);
      // The delay the first frame of a recording has, and the padding the
      // last has; a cut has neither.
      let (first, last) = (&made.pieces[0], &made.pieces[made.pieces.len() - 1]);
      let (first, last) = (
        (&source.recordings[first.0], first.1.start),
        (&source.recordings[last.0], last.1.end),
      );
      let delay = if first.1 == 0 { first.0.around.0 } else { 0 };
      let padding = if last.1 == last.0.frames.len() {
        last.0.around.1
      } else {
        0
      };
      let gapless = Gapless::new(delay, padding).expect("twelve bits each");
      // Two recordings whole, each with its samples around it: those
      // between the two are no sound, and nobody can say so.
      let between = match &made.pieces[..] {
        [(one, _), (other, range)] if first.1 == 0 && range.start == 0 => {
          source.recordings[*one].around.1 + source.recordings[*other].around.0
        }
        _ => 0,
      };

      let cases: Vec<_> = (0..1u32 << 5)
        .map(|options| {
          let [named, trimmed, kind, tagged, seeks] =
            [0, 1, 2, 3, 4].map(|bit| options >> bit & 1 == 1);
          let mut stated = Options::new(source.layer);
          if named {
            stated = stated.with_encoder(Encoder::new(b"LAME4.0").expect("a name"));
          }
          if kind {
            stated = stated.with_bit_rate_kind(made.kind);
          }
          if tagged {
            stated = stated.with_id3v1(Id3v1::new().with_title("S1"));
          }
          if !seeks {
            stated = stated.with_sink(Sink::Unseekable);
          }
          let (bytes, finished) = write(&stated, played.frames(&made.pieces), |writer| {
            if trimmed {
              writer.set_gapless(gapless);
            }
          });
          let sound = if trimmed {
            decoded.sound(&source, gapless)
          } else {
            0..decoded.len
          };
          // All that can be told of a recording, told: nothing is to differ,
          // and nothing to be named.
          let told = source.name != FREE
            && source.layer == Layer::III
            && made.name == "whole"
            && named
            && trimmed
            && seeks
            && (kind || made.kind == BitRateKind::Constant);
          let what = format!(
            "{}, {}: named {named}, trimmed {trimmed}, kind {kind}, tagged {tagged}, seeks \
             {seeks}: {:?}",
            source.name,
            made.name,
            finished.report()
          );
          let file = corpus.put(&format!("{options}.{}", played.suffix), &bytes);
          let lines = finished.report().uncarried().to_vec();
          let between = if trimmed { between as usize } else { 0 };
          (file, (sound, lines, between, kind, told, what))
        })
        .collect();
      let (paths, cases): (Vec<_>, Vec<_>) = cases.into_iter().unzip();
      for (said, (sound, lines, between, kind_told, told, what)) in
        played.open(&paths).into_iter().zip(cases)
      {
        files += 1;
        let names: Vec<String> = lines.iter().map(name).collect();
        for name in &names {
          assert!(
            NAMES.iter().any(|row| row.0 == name) || ASIDE.iter().any(|row| row.0 == name),
            "{what}: a line of no table: {name}"
          );
        }
        for (index, said) in said.iter().enumerate() {
          let reader = said.reader;
          let what = format!("{what}: {reader}");
          let mut found = decoded.differences(index, said, &sound, &what);
          if said.kind.is_some_and(|kind| kind != made.kind) {
            found.insert(Kind);
          }
          for line in &lines {
            if let (Uncarried::BitRateKind { read }, Some(kind)) = (line, said.kind) {
              assert_eq!(*read, kind, "{what}");
            }
          }
          if between > 0
            && !found
              .iter()
              .any(|one| matches!(one, Undecoded | Start | End))
          {
            // Beside the two recordings, each within its own.
            let recorded: usize = made
              .pieces
              .iter()
              .map(|(recording, range)| {
                let (delay, padding) = source.recordings[*recording].around;
                range.len() * source.samples() - (delay + padding) as usize
              })
              .sum();
            assert_eq!(decoded.len_of(index, said), recorded + between, "{what}");
            found.insert(Between);
          }
          if told {
            assert!(found.is_empty() && names.is_empty(), "{what}: {found:?}");
          }

          // Each difference, and a line that says it.
          for &difference in &found {
            if SAID.iter().any(|&(said, _)| said == difference) {
              *seen.entry(("the README", reader, difference)).or_default() += 1;
              continue;
            }
            let mut says = false;
            for &(line, of, differences) in NAMES {
              if of == reader
                && differences.contains(&difference)
                && names.iter().any(|name| name == line)
              {
                says = true;
                *seen.entry((line, reader, difference)).or_default() += 1;
              }
            }
            assert!(says, "{what}: {difference:?} has no line");
          }
          // Each line, and a difference it says. Of a file a reader
          // decodes nothing of, no other shows.
          for &(line, of, differences) in NAMES {
            if of == reader
              && names.iter().any(|name| name == line)
              && (differences.contains(&Undecoded) || !found.contains(&Undecoded))
            {
              let right = differences.iter().all(|one| !found.contains(one));
              if right && guessed(line, reader, made.kind == BitRateKind::Variable, kind_told) {
                *lucky.entry((line, reader)).or_default() += 1;
                continue;
              }
              assert!(!right, "{what}: {line} says what is not so: {found:?}");
            }
          }
        }
      }
    }
  }

  for ((line, reader, difference), count) in &seen {
    eprintln!("S1: {reader}: {difference:?}: {line}: {count}");
  }
  eprintln!("S1: {files} files, and guessed right: {lucky:?}");
  // Each cell of the table was met, and each thing the README says.
  for &(line, reader, differences) in NAMES {
    for &difference in differences {
      let cell = (line, reader, difference);
      assert!(seen.contains_key(&cell), "never met: {cell:?}");
    }
  }
  for &(difference, _) in SAID {
    for reader in [Reader::Ffmpeg, Reader::Mpg123] {
      let cell = ("the README", reader, difference);
      assert!(seen.contains_key(&cell), "never met: {cell:?}");
    }
  }
}

/// **S2 — a cut begun early is played from the sound it was made for.** Of
/// LAME's frames at a constant, an average and a variable bit rate, and
/// with a CRC, cut at every frame of the middle: the line names the bytes
/// the cut lacks ([`Uncarried::ReservoirCut`]). Begun earlier by the frame
/// before the cut and as many before that as hold 511 bytes of audio — one
/// more of frames with a CRC — and these stated as the delay, as the line's
/// documentation and the README say, it is the source's in both readers:
/// its duration as it is opened, its first sample and its last, and every
/// one between. Where those are more than three frames the tag's delay, of
/// 4,095 samples at most, cannot state them, as is written there too.
#[test]
#[ignore = "requires the ffmpeg and lame CLIs, avformat-tags and mpg123-tags"]
fn s2_a_cut_begun_early_plays_from_where_it_was_wanted() {
  let (corpus, lame) = (Corpus::new(), Lame::new());
  let mut sources = rates(&lame);
  // Of frames that hold 511 bytes each: of shorter ones, four are too many.
  let protected_at = ["-b", "192", "-p"];
  let constant = BitRateKind::Constant;
  sources.push(lames(&lame, "LAME, CRC", constant, &protected_at, None));
  for source in sources {
    let played = Played::new(&corpus, &source);
    let recording = &source.recordings[0];
    let options = Options::new(Layer::III)
      .with_encoder(Encoder::new(b"LAME4.0").expect("a name"))
      .with_bit_rate_kind(source.kind);
    let len = recording.frames.len();
    let stream = |from: usize, gapless| {
      write(&options, played.frames(&[(0, from..len)]), |writer| {
        writer.set_gapless(gapless);
      })
    };
    let (mut held_back, mut too_early, mut cases) = (0, 0, Vec::new());
    for at in 6..len - 10 {
      let (_, cut) = stream(at, Gapless::NONE);
      let lines = cut.report().uncarried();
      let lacks = lines.iter().find_map(|line| match line {
        Uncarried::ReservoirCut { bytes } => Some(usize::from(*bytes)),
        _ => None,
      });
      let before = reservoir(&recording.frames[at]).0;
      assert_eq!(lacks, (before > 0).then_some(before), "{}", source.name);
      held_back += usize::from(lacks.is_some());
      // The frame before the cut, and as many as hold what it may take.
      let (mut early, mut held) = (1, 0);
      while held < 511 {
        early += 1;
        held += reservoir(&recording.frames[at - early]).1;
      }
      early += usize::from(protected(&recording.frames[at]));
      let Ok(gapless) = Gapless::new((early * 1152) as u32, recording.around.1) else {
        assert!(early > 3, "{early}");
        too_early += 1;
        continue;
      };
      let (bytes, _) = stream(at - early, gapless);
      let file = corpus.put(&format!("early{at}.mp3"), &bytes);
      let what = format!("{}, cut at {at}, {early} early", source.name);
      cases.push((file, (at - early, gapless, what)));
    }
    eprintln!(
      "S2: {}: {} cuts, {held_back} that lack audio, and {too_early} more past the delay",
      source.name,
      cases.len()
    );
    assert!(cases.len() >= 4, "{}: {}", source.name, cases.len());
    let (paths, cases): (Vec<_>, Vec<_>) = cases.into_iter().unzip();
    for (said, (from, gapless, what)) in played.open(&paths).into_iter().zip(cases) {
      let decoded = played.decoded(&[(0, from..len)]);
      let sound = decoded.sound(&source, gapless);
      for (index, said) in said.iter().enumerate() {
        let found = decoded.differences(index, said, &sound, &what);
        assert!(found.is_empty(), "{what}: {}: {found:?}", said.reader);
      }
    }
  }
}
