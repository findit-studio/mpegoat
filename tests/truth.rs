//! Is what a reader says of a file when it opens it, and what it then
//! hands over, the truth about the source?
//!
//! An application opens a file by its path, asks how long it is and what
//! kind of bit rate it has, and plays it. Law S1 does so with FFmpeg and
//! libmpg123, of streams real encoders' frames make — whole, cut and
//! joined, each cut and join stated as its maker knows it — and holds every
//! answer and every sample to the source. What differs, the report names,
//! by a table written by hand here, which says what each line of the
//! report is true of. Law S2 cuts recordings to play from a sample, by the
//! README's rule, and holds what the readers play to the recordings as
//! their encoders' own files play.

// The CLIs cannot be run under Miri.
#![cfg(not(miri))]

mod support;

use std::{
  collections::{BTreeMap, HashMap},
  ops::Range,
  path::PathBuf,
};

use mpegoat::{
  BitRateKind, Encoder, FrameHeader, Gapless, Id3v1, Layer, Options, Reader, Seam, Sink, Uncarried,
};
use support::{Corpus, Lame, Parsed, wave, write_spliced};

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
  /// The first samples of the sound after a cut.
  Cut,
  /// Samples of the sound at a join: the joined piece's first past its
  /// delay, and of layer III the piece before's last.
  Join,
  /// Samples played between two pieces' sounds: the padding and delay at a
  /// join.
  Between,
  /// The kind of bit rate.
  Kind,
  /// The average bit rate an average kind was set to.
  Rate,
}

use Difference::{Between, Cut, Duration, End, Join, Kind, Rate, Start, Undecoded};

/// A line of the report, a reader, and what the line says of it: where the
/// report has the line, the reader answers one of these otherwise than the
/// source, but for a guess that comes out right ([`guessed`]); and where it
/// answers one so, the report has such a line. Of the rate, no line: these
/// streams state one the tag holds.
const NAMES: &[(&str, Reader, &[Difference])] = &[
  ("FrameCount", Reader::Ffmpeg, &[Duration]),
  ("FrameCount", Reader::Mpg123, &[Duration]),
  ("BitRateKind", Reader::Mpg123, &[Kind]),
  ("FreeFormat", Reader::Ffmpeg, &[Undecoded]),
  ("ShortStream", Reader::Ffmpeg, &[Undecoded]),
  ("CutHistory", Reader::Ffmpeg, &[Cut]),
  ("CutHistory", Reader::Mpg123, &[Cut]),
  ("JoinTrim", Reader::Ffmpeg, &[Between]),
  ("JoinTrim", Reader::Mpg123, &[Between]),
  ("JoinHistory", Reader::Ffmpeg, &[Join]),
  ("JoinHistory", Reader::Mpg123, &[Join]),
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

/// A recording, as its encoder made it: its frames, the samples it put
/// before the sound and after it, and its file, as the encoder wrote it.
struct Recording {
  frames: Vec<Vec<u8>>,
  around: (u32, u32),
  file: Vec<u8>,
}

/// An encoder, as it was set, and what it made: of one half of the sound,
/// of the other, and of the other at a lower bit rate.
struct Source {
  name: &'static str,
  layer: Layer,
  channels: usize,
  kind: BitRateKind,
  /// The average bit rate it was set to, in kbit/s: of an average kind.
  average: Option<u32>,
  recordings: Vec<Recording>,
}

impl Source {
  /// The samples of each channel a frame decodes to.
  fn samples(&self) -> usize {
    let frame = &self.recordings[0].frames[0];
    let header = FrameHeader::parse(frame[..4].try_into().expect("four bytes"));
    header.expect("a header").samples() as usize
  }
}

/// Two sounds of a second, one after the other in one of two.
fn sounds() -> [Vec<u8>; 2] {
  let (whole, head) = (wave(44_100, 2, 2), wave(44_100, 2, 1));
  let half = head.len() - 44;
  [0, 1].map(|index| [&head[..44], &whole[44 + index * half..][..half]].concat())
}

/// A recording of an encoder's MP3 file: its frames, and the delay and
/// padding its Xing frame states.
fn recording(file: Vec<u8>) -> Recording {
  let parsed = Parsed::read(&file);
  let xing = parsed.xing().expect("the encoder's Xing frame");
  let frames = parsed.audio().iter().map(|frame| frame.to_vec()).collect();
  let around = (xing.delay, xing.padding);
  Recording {
    frames,
    around,
    file,
  }
}

/// The first `samples` of a sound of two channels, a file of its own.
fn opening(sound: &[u8], samples: usize) -> Vec<u8> {
  let data = samples * 4;
  let mut file = sound[..44 + data].to_vec();
  let len = |len: usize| u32::try_from(len).expect("a short sound").to_le_bytes();
  file[4..8].copy_from_slice(&len(36 + data));
  file[40..44].copy_from_slice(&len(data));
  file
}

/// What LAME makes of `sound` as it is set by `args`: resampled to 44.1
/// kHz, but where `args` say otherwise.
fn encoded(lame: &Lame, sound: &[u8], args: &[&str]) -> Recording {
  let resampled = args.contains(&"--resample");
  let args = [
    if resampled {
      &[][..]
    } else {
      &["--resample", "44.1"]
    },
    args,
  ]
  .concat();
  recording(lame.encode("source", sound, &args))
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
  let made = |sound: &[u8], args: &[&str]| encoded(lame, sound, args);
  let sounds = sounds();
  let mut recordings = vec![made(&sounds[0], args), made(&sounds[1], args)];
  recordings.extend(lower.map(|args| made(&sounds[1], args)));
  let average = args
    .iter()
    .position(|arg| *arg == "--abr")
    .map(|at| args[at + 1].parse().expect("a rate"));
  let first = &recordings[0].frames[0];
  let header = FrameHeader::parse(first[..4].try_into().expect("four bytes")).expect("a header");
  Source {
    name,
    layer: Layer::III,
    channels: usize::from(header.channels()),
    kind,
    average,
    recordings,
  }
}

/// LAME at a constant, an average and a variable bit rate: the average of
/// no frame header's rate. Of the constant, two more: of the first 320
/// samples of the first sound, two frames — a delay of 576 and a padding of
/// 1408 — and a sound of three seconds, of a padding of 756 (see
/// [`made_of`]).
fn rates(lame: &Lame) -> Vec<Source> {
  let lower = Some(&["-b", "64"][..]);
  let mut sources: Vec<Source> = [
    ("LAME, constant", BitRateKind::Constant, ["-b", "128"]),
    ("LAME, average", BitRateKind::Average, ["--abr", "145"]),
    ("LAME, variable", BitRateKind::Variable, ["-V", "2"]),
  ]
  .map(|(name, kind, args)| lames(lame, name, kind, &args, lower))
  .into();
  let args = ["-b", "128"];
  let short = encoded(lame, &opening(&sounds()[0], 320), &args);
  let long = encoded(lame, &wave(44_100, 2, 3), &args);
  assert_eq!(
    (short.frames.len(), short.around, long.around),
    (2, (576, 1408), (576, 756))
  );
  sources[0].recordings.extend([short, long]);
  sources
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
    let frames = Parsed::read(&file)
      .frames
      .iter()
      .map(|frame| frame.to_vec())
      .collect();
    Recording {
      frames,
      around: (481, 0),
      file,
    }
  };
  sources.push(Source {
    name: "FFmpeg, layer II",
    layer: Layer::II,
    channels: 2,
    kind: constant,
    average: None,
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
    average: None,
    recordings: [(6, 192_000, 1), (6, 192_000, 2), (4, 128_000, 3)]
      .map(|(index, rate, seed)| {
        let frames = layer_one(index, rate, seed);
        Recording {
          file: frames.concat(),
          frames,
          around: (481, 0),
        }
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
/// recordings, and the kind of bit rate it has; the delay and padding it
/// states, where they are not its first recording's and its last's; and
/// the samples readers are then to play between the pieces' sounds, as
/// Codex measured them.
struct Made {
  name: &'static str,
  pieces: Vec<(usize, Range<usize>)>,
  kind: BitRateKind,
  trim: Option<(u32, u32)>,
  between: Option<usize>,
}

impl Made {
  /// The seam stated before each piece's first frame, as the one who cut
  /// the pieces and joined them knows it: of the stream's first, a cut
  /// where it starts past its recording's first frame; of each later one,
  /// a join, of the padding of the piece before where it ends at its
  /// recording's last frame, and of its own delay where it starts at its
  /// first — of each recording's sound ([`Played::sounds`]): of LAME's, as
  /// the readers play its own file, the delay and padding its tag states.
  fn seams(&self, played: &Played<'_>) -> Vec<Option<Seam>> {
    let frame = played.source.samples();
    let sound = |recording: usize| &played.sounds[recording];
    let mut seams = vec![(self.pieces[0].1.start > 0).then_some(Seam::NONE)];
    for pair in self.pieces.windows(2) {
      let [(before, through), (recording, range)] = pair else {
        unreachable!()
      };
      let frames = played.source.recordings[*before].frames.len();
      let padding = if through.end == frames {
        frames * frame - sound(*before).end
      } else {
        0
      };
      let delay = if range.start == 0 {
        sound(*recording).start
      } else {
        0
      };
      let samples = |samples: usize| u32::try_from(samples).expect("a recording's");
      seams.push(Some(Seam::new(samples(padding), samples(delay))));
    }
    seams
  }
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
    trim: None,
    between: None,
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
  // Codex's: the 320 samples' two frames, a padding of 1408, before the
  // three seconds, of a delay of 576 — readers play 1984 samples between
  // them, of a delay of the first's 576; of a delay to 115 before the
  // join's end, 115; and of one to its end, 2880, none — and after them,
  // of the three seconds' padding of 756: 1332, and of a padding to 115
  // past the join's start, 2945, 115, and of one to it, 3060, none.
  if let Some(&long) = lens.get(4) {
    let frame = source.samples();
    let (short, long_around) = (lens[3], source.recordings[4].around);
    let crossed = |name, pieces, trim, between| Made {
      trim,
      between: Some(between),
      ..made(name, pieces)
    };
    let lead = [(3, 0..short), (4, 0..long)];
    let delay = u32::try_from(short * frame).expect("two frames") + long_around.0;
    let padding = u32::try_from(short * frame).expect("two frames") + long_around.1;
    let tail = [(4, 0..long), (3, 0..short)];
    all.extend([
      crossed("320 samples, then three seconds", &lead[..], None, 1984),
      crossed(
        "320 samples, then three seconds, the delay into the join",
        &lead[..],
        Some((delay - 115, long_around.1)),
        115,
      ),
      crossed(
        "320 samples, then three seconds, the delay past the join",
        &lead[..],
        Some((delay, long_around.1)),
        0,
      ),
      crossed("three seconds, then 320 samples", &tail[..], None, 1332),
      crossed(
        "three seconds, then 320 samples, the padding into the join",
        &tail[..],
        Some((long_around.0, padding - 115)),
        115,
      ),
      crossed(
        "three seconds, then 320 samples, the padding past the join",
        &tail[..],
        Some((long_around.0, padding)),
        0,
      ),
    ]);
  }
  all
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

  /// Where `handed`, of samples of `all` bytes each, starts in `source`:
  /// the one place among its first 4,608 samples where a thousand of the
  /// samples handed over, five eighths in, are the source's — or all of
  /// them, of fewer than 1,600. At more than one, the place is not known,
  /// and the law fails rather than guess.
  fn place(self, all: usize, handed: &[u8], source: &[u8], what: &str) -> usize {
    let len = handed.len() / all;
    let window = match len {
      ..1600 => 0..len * all,
      _ => len * 5 / 8 * all..(len * 5 / 8 + 1000) * all,
    };
    let handed = handed.get(window.clone()).unwrap_or_else(|| {
      panic!("{what}: {len} samples are too few to place");
    });
    let places: Vec<usize> = (0..=4 * 1152)
      .filter(|place| {
        let there = window.start + place * all..window.end + place * all;
        source
          .get(there)
          .is_some_and(|there| self.same(handed, there))
      })
      .collect();
    match places[..] {
      [place] => place,
      _ => panic!("{what}: the samples are the source's at {places:?}"),
    }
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
  /// The average bit rate, in kbit/s, of the reader that hands one over.
  average: Option<i64>,
  samples: Vec<u8>,
}

/// What each reader says of each of `files`, and hands over.
fn open(corpus: &Corpus, files: &[PathBuf]) -> Vec<[Said; 2]> {
  let ffmpeg = corpus.avformat_open(files).into_iter();
  ffmpeg
    .zip(corpus.mpg123_open(files))
    .zip(files)
    .map(|(((read, samples), mpg123), file)| {
      assert_eq!(mpg123.end, support::MPG123_DONE, "{file:?}");
      [
        Said {
          reader: Reader::Ffmpeg,
          duration: read.duration,
          kind: None,
          average: None,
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
          average: Some(mpg123.abr),
          samples: mpg123.samples,
        },
      ]
    })
    .collect()
}

/// A source, and each of its recordings as each reader decodes it: of its
/// frames and nothing else, from the first to the last; and as each reader
/// plays its own file, as its encoder wrote it.
struct Played<'a> {
  source: &'a Source,
  suffix: &'static str,
  alone: [(Sample, Vec<Vec<u8>>); 2],
  /// What each reader says of the first recording's own file, and plays.
  own: [Said; 2],
  /// The samples each reader skips of a layer III stream past the delay
  /// its tag states: the decoder's own, by where what it plays of the
  /// first recording's own file is in what it decodes of its frames
  /// alone; none of layers I and II, which have no such tag.
  late: [usize; 2],
  /// Each recording's sound: of LAME's, the samples of its frames the
  /// readers play of its own file, each where its frames' samples are
  /// before the decoder hands them over — by where what each reader plays
  /// of it is in what it decodes of its frames alone, less the samples it
  /// skips past a delay; the same of each reader that decodes it. Of
  /// layers I and II, whose files state no delay, so that the readers play
  /// every sample, those past the delay its encoder has, as its maker
  /// knows it: FFmpeg's, the filterbank's 481.
  sounds: Vec<Range<usize>>,
}

impl<'a> Played<'a> {
  fn new(corpus: &'a Corpus, source: &'a Source) -> Self {
    let suffix = match source.layer {
      Layer::I => "mp1",
      Layer::II => "mp2",
      Layer::III => "mp3",
    };
    let put = |name: &str, bytes: &[u8]| corpus.put(&format!("{name}.{suffix}"), bytes);
    let files: Vec<_> = source
      .recordings
      .iter()
      .enumerate()
      .map(|(index, recording)| put(&format!("alone{index}"), &recording.frames.concat()))
      .collect();
    let ffmpeg = corpus.avformat_open(&files).into_iter();
    let mpg123 = corpus.mpg123_open(&files).into_iter();
    let alone = [
      (FLOAT, ffmpeg.map(|read| read.1).collect::<Vec<_>>()),
      (INTEGER, mpg123.map(|read| read.samples).collect()),
    ];
    let first = &source.recordings[0];
    let owns: Vec<PathBuf> = source
      .recordings
      .iter()
      .enumerate()
      .map(|(index, recording)| put(&format!("own{index}"), &recording.file))
      .collect();
    let owns = open(corpus, &owns);
    let own = &owns[0];
    let late = [0, 1].map(|index| {
      let (sample, alone) = &alone[index];
      let handed = &own[index].samples;
      if handed.is_empty() {
        // Of a stream the reader decodes nothing of: of no use.
        return 0;
      }
      let all = sample.len * source.channels;
      let what = format!("{}: {}: its own file", source.name, own[index].reader);
      let place = sample.place(all, handed, &alone[0], &what);
      match source.layer {
        Layer::III => place.checked_sub(first.around.0 as usize).expect(&what),
        _ => {
          assert_eq!(place, 0, "{what}");
          0
        }
      }
    });
    let frame = source.samples();
    let sounds = owns
      .iter()
      .enumerate()
      .map(|(recording, said)| {
        let found = [0, 1].map(|index| {
          let (sample, alone) = &alone[index];
          let handed = &said[index].samples;
          // Of a stream the reader decodes nothing of: none.
          (!handed.is_empty()).then(|| {
            let all = sample.len * source.channels;
            let what = format!(
              "{}: {}: recording {recording}'s own file",
              source.name, said[index].reader
            );
            let start = sample.place(all, handed, &alone[recording], &what) - late[index];
            start..start + handed.len() / all
          })
        });
        let sound = match found {
          [Some(one), Some(other)] => {
            assert_eq!(one, other, "{}: recording {recording}", source.name);
            one
          }
          [Some(one), None] | [None, Some(one)] => one,
          [None, None] => panic!("{}: recording {recording}: decoded by none", source.name),
        };
        // Of LAME's, as its tag states. Of layers I and II, whose files
        // state none, every sample: the sound is past the encoder's delay,
        // as its maker knows it.
        let recording = &source.recordings[recording];
        let frames = recording.frames.len() * frame;
        let (delay, padding) = (recording.around.0 as usize, recording.around.1 as usize);
        if source.layer == Layer::III {
          assert_eq!(sound, delay..frames - padding, "{}", source.name);
          sound
        } else {
          assert_eq!(sound, 0..frames, "{}", source.name);
          delay..frames - padding
        }
      })
      .collect();
    Self {
      source,
      suffix,
      alone,
      own: owns.into_iter().next().expect("the file"),
      late,
      sounds,
    }
  }

  /// The frames of `made`, each with the seam stated before it.
  fn spliced(&self, made: &Made, seams: &[Option<Seam>]) -> Vec<(Option<Seam>, &'a [u8])> {
    let recordings = &self.source.recordings;
    let mut frames = Vec::new();
    for ((recording, range), seam) in made.pieces.iter().zip(seams) {
      for (at, frame) in recordings[*recording].frames[range.clone()]
        .iter()
        .enumerate()
      {
        frames.push((seam.filter(|_| at == 0), frame.as_slice()));
      }
    }
    frames
  }

  /// What the source has of `made`, as each reader decodes it, the first
  /// piece stated a cut or not.
  fn decoded(&self, made: &Made, cut: bool) -> Decoded {
    let frame = self.source.samples();
    let mut len = 0;
    let mut pieces = Vec::new();
    for (recording, range) in &made.pieces {
      pieces.push(Piece {
        from: len,
        at: range.start * frame,
        sound: self.sounds[*recording].clone(),
      });
      len += range.len() * frame;
    }
    let samples = self.alone.each_ref().map(|(sample, recordings)| {
      let all = frame * self.source.channels * sample.len;
      let mut samples = Vec::with_capacity(len / frame * all);
      for (recording, range) in &made.pieces {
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
      pieces,
      cut,
      late: self.late,
    }
  }
}

/// What a reader says and hands over otherwise than the source: each
/// difference, and of a cut's and the joins' samples of the sound that are
/// not the source's, how far they reach — of the cut, from the sound's
/// first sample; of each join, from its first sample of the sound, and
/// from its piece's, together.
type Found = BTreeMap<Difference, usize>;

/// A piece of a stream: where its frames' samples start, in the stream's
/// and in its recording's, and its recording's sound, in its recording's
/// ([`Played::sounds`]).
struct Piece {
  from: usize,
  at: usize,
  sound: Range<usize>,
}

/// What the source has of a stream's frames: every sample they decode to,
/// in order, as each reader decodes the recordings they are from.
struct Decoded {
  samples: [(Sample, Vec<u8>); 2],
  channels: usize,
  /// The samples of each channel.
  len: usize,
  pieces: Vec<Piece>,
  /// Whether the first piece was stated a cut.
  cut: bool,
  /// The samples each reader skips past a delay stated.
  late: [usize; 2],
}

impl Decoded {
  /// The samples the reader at `index` is to hand over of the stream, of
  /// the delay and padding stated: past the end of the stream's, where
  /// the last are still in the decoder. Of none stated, every one.
  fn sound(&self, index: usize, gapless: Option<Gapless>) -> Range<usize> {
    let Some(gapless) = gapless else {
      return 0..self.len;
    };
    let late = self.late[index];
    usize::from(gapless.delay()) + late..self.len - usize::from(gapless.padding()) + late
  }

  /// The samples of each channel a reader hands over.
  fn len_of(&self, index: usize, said: &Said) -> usize {
    said.samples.len() / self.channels / self.samples[index].0.len
  }

  /// Of the sample `at` that a decoder hands over `late` after its frame's
  /// samples, the piece whose frames decode it, and the piece it is of:
  /// the one before, of the first samples of a layer III piece. And
  /// whether it is between two pieces' sounds: before its recording's
  /// sound, of a piece joined on, or after it, of one another is joined on
  /// after.
  fn place_of(&self, at: usize, late: usize) -> (usize, usize, bool) {
    let piece = |at: usize| {
      let starts = |piece: &Piece| piece.from <= at;
      self.pieces.iter().rposition(starts).expect("a piece")
    };
    let Some(of) = at.checked_sub(late) else {
      // Before the first piece's frames' first sample: none's sound.
      return (0, 0, false);
    };
    let owner = piece(of);
    let Piece { from, at, sound } = &self.pieces[owner];
    let there = of - from + at;
    let between =
      owner > 0 && there < sound.start || owner + 1 < self.pieces.len() && there >= sound.end;
    (piece(of + late), owner, between)
  }

  /// The samples of `sound` the reader at `index` plays between the
  /// pieces' sounds.
  fn between(&self, index: usize, sound: &Range<usize>) -> usize {
    let late = self.late[index];
    (sound.start..sound.end.min(self.len))
      .filter(|&at| self.place_of(at, late).2)
      .count()
  }

  /// What the reader at `index` says and hands over otherwise than the
  /// source, whose samples of `sound` are the sound, but those between
  /// the pieces' sounds.
  fn differences(&self, index: usize, said: &Said, sound: &Range<usize>, what: &str) -> Found {
    let (sample, source) = &self.samples[index];
    let all = sample.len * self.channels;
    let len = self.len_of(index, said);
    if len == 0 {
      return Found::from([(Undecoded, 0)]);
    }
    let mut found = Found::new();
    if said.duration != sound.len() as i64 {
      found.insert(Duration, 0);
    }
    let start = sample.place(all, &said.samples, source, what);
    if start != sound.start {
      found.insert(Start, 0);
    }
    if start + len != sound.end {
      found.insert(End, 0);
    }
    // Each sample of the sound against the source's at its place, but
    // those between the pieces' sounds.
    let late = self.late[index];
    let held = source
      .get(start * all..(start + len) * all)
      .unwrap_or_else(|| panic!("{what}: past the source's {} samples", self.len));
    let pairs = said.samples.chunks_exact(all).zip(held.chunks_exact(all));
    // Where a piece's sound starts, as the reader hands it over, of the
    // sound as stated.
    let sound_of = |piece: usize| {
      let Piece {
        from,
        at,
        sound: own,
      } = &self.pieces[piece];
      (from + late + own.start.saturating_sub(*at)).max(sound.start)
    };
    let (mut cut, mut tails, mut afters) =
      (0, vec![0; self.pieces.len()], vec![0; self.pieces.len()]);
    for (at, (one, other)) in pairs.enumerate() {
      let at = start + at;
      if !sound.contains(&at) {
        continue;
      }
      let (frames, owner, between) = self.place_of(at, late);
      if between || sample.same(one, other) {
        continue;
      }
      match (frames, owner) {
        // A cut: from the sound's first.
        (0, 0) if self.cut => cut = cut.max(at - sound.start + 1),
        // A recording's own start.
        (0, 0) => panic!("{what}: sample {at}, of its recording's own first, is not the source's"),
        // A join: this piece's sound, from its first.
        (piece, owner) if owner == piece => {
          afters[piece] = afters[piece].max(at - sound_of(piece) + 1);
        }
        // The piece before's, out of the decoder with this one's first
        // frame: from that frame's first, or its sound's.
        (piece, owner) => {
          assert_eq!(owner + 1, piece, "{what}: sample {at}");
          let first = self.pieces[piece].from.max(sound_of(owner));
          tails[piece] = tails[piece].max(at - first + 1);
        }
      }
    }
    if cut > 0 {
      found.insert(Cut, cut);
    }
    let join = tails.iter().chain(&afters).sum();
    if join > 0 {
      found.insert(Join, join);
    }
    found
  }
}

/// **S1 — what a reader says of a file it opens, and what it then hands
/// over, is the source's, or is named.** Of frames LAME made at a constant,
/// an average and a variable bit rate, without a reservoir, with a CRC and
/// in free format, of FFmpeg's layer II and of layer I: whole; cut at the
/// start, at the end, and at both; two recordings joined, two cuts joined,
/// and two of different bit rates — each cut and join stated as it was
/// made, with the encoders' delay and padding at a join; and of LAME's at a
/// constant rate, Codex's: two frames of 320 samples before three seconds,
/// and after them, of the stream's delay and padding their own, into the
/// join, and past it — each with an encoder's name and without, its delay
/// and padding stated and not, its kind of bit rate stated and not — and
/// of an average kind its rate —, with an ID3v1 tag and without, into a
/// sink that seeks and one that does not. FFmpeg's libavformat and
/// libmpg123 open each file by its path, state its duration — libmpg123
/// the kind of bit rate with it, and the average rate — and decode it.
///
/// The source is the same frames as the reader decodes them of the
/// recordings they are from, each whole and alone; of them the caller
/// states which are the sound, by the delay and padding, or that all are.
/// Of each sample of that sound, a piece's frames decode it, and it is a
/// piece's — of layer III the one before's, of a frame's first 529 — and
/// it is between two pieces' sounds where it is not its recording's sound
/// as each reader plays the recording's own file: before it, of a piece
/// joined on, or after it, of one another is joined on after. Those
/// samples are not held to the source, and the line says as many
/// ([`Uncarried::JoinTrim`]), or there is none where there are none — of
/// Codex's, 1984, 115 and none, and 1332, 115 and none, as it measured
/// them. The duration stated is the sound's; the first sample handed over
/// is its first, the last its last, each the source's at its place — where
/// the samples handed over are, is found of the samples alone, and must be
/// one place —; the kind is the encoder's, a variable one of two bit rates
/// joined, and the average rate what the reader states of the encoder's
/// own file. Every difference has a line in the report that says so of
/// that reader, and every line a difference it says ([`NAMES`]); and the
/// samples of the sound that are not the source's are no more than the
/// line says, of a cut ([`Uncarried::CutHistory`]) and of the joins
/// ([`Uncarried::JoinHistory`]) — each counted from the first sample of
/// the sound it could be, and of some file as many, but for up to 96, the
/// filterbank's last three blocks, which differ by less than a sample's
/// last bit. The start of a recording is exempt from nothing. No cell of
/// the table stands for nothing.
#[test]
#[ignore = "requires the ffmpeg and lame CLIs, avformat-tags and mpg123-tags"]
fn s1_what_a_reader_says_and_hands_over_is_the_sources_or_named() {
  let (corpus, lame) = (Corpus::new(), Lame::new());
  let mut seen: HashMap<(&str, Reader, Difference), usize> = HashMap::new();
  let mut lucky: HashMap<(&str, Reader), usize> = HashMap::new();
  // Of each line that counts samples, of each reader, how many fewer
  // than it says the samples not the source's reach: the least and most.
  let mut slack: HashMap<(String, Reader), (u64, u64)> = HashMap::new();
  let mut files = 0;
  for source in sources(&corpus, &lame) {
    let played = Played::new(&corpus, &source);
    eprintln!(
      "S1: {}: late {:?}, of its own file {:?} kbit/s",
      source.name, played.late, played.own[1].average
    );
    for made in made_of(&source) {
      let seams = made.seams(&played);
      let decoded = played.decoded(&made, seams[0].is_some());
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
      let (delay, padding) = made.trim.unwrap_or((delay, padding));
      let gapless = Gapless::new(delay, padding).expect("twelve bits each");
      let frames = played.spliced(&made, &seams);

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
            if let (BitRateKind::Average, Some(average)) = (made.kind, source.average) {
              stated = stated.with_bit_rate(average * 1000);
            }
          }
          if tagged {
            stated = stated.with_id3v1(Id3v1::new().with_title("S1"));
          }
          if !seeks {
            stated = stated.with_sink(Sink::Unseekable);
          }
          let (bytes, finished) = write_spliced(&stated, frames.iter().copied(), |writer| {
            if trimmed {
              writer.set_gapless(gapless);
            }
          });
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
          (file, (trimmed, lines, kind, told, what))
        })
        .collect();
      let (paths, cases): (Vec<_>, Vec<_>) = cases.into_iter().unzip();
      for (said, (trimmed, lines, kind_told, told, what)) in
        open(&corpus, &paths).into_iter().zip(cases)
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
          let sound = decoded.sound(index, trimmed.then_some(gapless));
          let mut found = decoded.differences(index, said, &sound, &what);
          // The samples of the sound as stated between the pieces' sounds.
          let decodes = !found.contains_key(&Undecoded);
          let between = decoded.between(index, &sound);
          if let (Some(control), true) = (made.between, trimmed) {
            assert_eq!(between, control, "{what}");
          }
          if said.kind.is_some_and(|kind| kind != made.kind) {
            found.insert(Kind, 0);
          }
          // An average kind, of the rate the encoder's own file has.
          if said.kind == Some(BitRateKind::Average) && said.average != played.own[1].average {
            found.insert(Rate, 0);
          }
          if between > 0 && decodes {
            found.insert(Between, between);
          }
          for line in &lines {
            if let (Uncarried::BitRateKind { read }, Some(kind)) = (line, said.kind) {
              assert_eq!(*read, kind, "{what}");
            }
          }
          if told {
            assert!(found.is_empty() && names.is_empty(), "{what}: {found:?}");
          }

          // Each line that counts samples, and the samples it is of: those
          // played between the pieces' sounds, as many; those not the
          // source's, as many or fewer.
          for line in &lines {
            let (difference, samples) = match *line {
              Uncarried::JoinTrim { samples } => {
                if decodes {
                  assert_eq!(samples, between as u64, "{what}");
                }
                (Between, samples)
              }
              Uncarried::CutHistory { samples } => (Cut, samples),
              Uncarried::JoinHistory { samples } => (Join, samples),
              _ => continue,
            };
            let Some(&reach) = found.get(&difference) else {
              continue;
            };
            let reach = reach as u64;
            assert!(
              reach <= samples,
              "{what}: {difference:?} reaches {reach} samples, past the {samples} said: \
               {found:?}"
            );
            let slack = slack.entry((name(line), reader)).or_insert((u64::MAX, 0));
            *slack = (slack.0.min(samples - reach), slack.1.max(samples - reach));
          }

          // Each difference, and a line that says it.
          for &difference in found.keys() {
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
            assert!(says, "{what}: {difference:?} has no line: {found:?}");
          }
          // Each line, and a difference it says. Of a file a reader
          // decodes nothing of, no other shows.
          for &(line, of, differences) in NAMES {
            if of == reader
              && names.iter().any(|name| name == line)
              && (differences.contains(&Undecoded) || !found.contains_key(&Undecoded))
            {
              let right = differences.iter().all(|one| !found.contains_key(one));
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
  for ((line, reader), (least, most)) in &slack {
    eprintln!("S1: {reader}: {line}: said {least} to {most} samples more than they reach");
    // And somewhere as many, but for the filterbank's last blocks, which
    // differ by less than a sample's last bit: three of 32.
    assert!(
      *least <= 96,
      "{reader}: {line}: {least} more than they reach"
    );
  }
  eprintln!("S1: {files} files, and guessed right: {lucky:?}");
  // Each cell of the table was met.
  for &(line, reader, differences) in NAMES {
    for &difference in differences {
      let cell = (line, reader, difference);
      assert!(seen.contains_key(&cell), "never met: {cell:?}");
    }
  }
}

/// **S2 — a cut begun early, by the rule, is played from the sample it was
/// made to start at.** Of LAME's frames at a constant, an average and a
/// variable bit rate, without a reservoir and with a CRC, at 44.1 kHz, and
/// at 16 kHz, of one channel, with a CRC and without: wanted to start at a
/// sample of each frame of the middle, each at another place in its frame,
/// and begun so many frames before it as the delay can state, the frame of
/// it the first, and none before. Each stream is stated a cut
/// ([`Writer::splice`]), and its delay is as the rule says
/// ([`Uncarried::CutHistory`]): to start at the `K`-th sample of those the
/// stream's frames decode to, `Gapless::from_skip_samples(K, discard)`, of
/// a `K` of `s + d + 529 − f × n` to start at the recording's sample `s`
/// as it plays, `d` its encoder's delay, and the stream begun at its frame
/// `f`, of `n` samples; and `discard` the encoder's padding less 529, as
/// the stream ends where the recording does.
///
/// Where the samples are to land is the recording's own file, as its
/// encoder wrote it, as each reader plays it: from its sample `s`, to its
/// last — of the sample its frames decode to wanted, less `d` and what the
/// reader skips past it as it plays that file, found there, not the 529 of
/// the rule. Each reader states the stream's duration as many, and plays them
/// so: but for the first, of as many as the line says
/// ([`Uncarried::CutHistory`]), each the sample of the recording's own file
/// at its place — every one where there is no line, as there is none of
/// a cut four frames early of LAME's 128 kbit/s with a CRC. Each source has
/// cuts of each, and of the lines, some of samples not the source's, and
/// one of as many as it says but for up to 96.
#[test]
#[ignore = "requires the ffmpeg and lame CLIs, avformat-tags and mpg123-tags"]
fn s2_a_cut_begun_early_plays_from_where_it_was_wanted() {
  let (corpus, lame) = (Corpus::new(), Lame::new());
  let mut sources = rates(&lame);
  let constant = BitRateKind::Constant;
  for (name, args) in [
    ("LAME, no reservoir", &["-b", "128", "--nores"][..]),
    ("LAME, CRC", &["-b", "128", "-p"]),
    ("LAME, 16 kHz", &["--resample", "16", "-m", "m", "-b", "64"]),
    (
      "LAME, 16 kHz, CRC",
      &["--resample", "16", "-m", "m", "-b", "64", "-p"],
    ),
  ] {
    sources.push(lames(&lame, name, constant, args, None));
  }
  for source in &sources {
    let played = Played::new(&corpus, source);
    let recording = &source.recordings[0];
    let (frames, n) = (recording.frames.len(), source.samples());
    let (delay, padding) = (recording.around.0 as usize, recording.around.1);
    let discard = padding
      .checked_sub(Gapless::DECODER_DELAY)
      .expect("LAME pads past the decoder's delay");
    let mut options = Options::new(Layer::III)
      .with_encoder(Encoder::new(b"LAME4.0").expect("a name"))
      .with_bit_rate_kind(source.kind);
    if let Some(average) = source.average {
      options = options.with_bit_rate(average * 1000);
    }
    let (mut cases, mut beyond) = (Vec::new(), 0);
    for at in 4..frames - 4 {
      // The sample wanted first: of frame `at`, by what its frames decode
      // to, at another place of each, and at its first, of the cut of
      // LAME's own example.
      let coded = at * n + (at * 389) % n * usize::from(at != 15);
      for early in 0..=at {
        let first = at - early;
        let skip = coded - first * n;
        let gapless = match Gapless::from_skip_samples(skip as u32, discard) {
          Ok(gapless) => gapless,
          // Of a skip shorter than the decoder's delay: none.
          Err(_) if skip < Gapless::DECODER_DELAY as usize => continue,
          Err(_) => {
            beyond += 1;
            break;
          }
        };
        let stream = played.spliced(
          &Made {
            name: "a cut",
            pieces: vec![(0, first..frames)],
            kind: source.kind,
            trim: None,
            between: None,
          },
          &[Some(Seam::NONE)],
        );
        let (bytes, finished) = write_spliced(&options, stream, |writer| {
          writer.set_gapless(gapless);
        });
        let lines = finished.report().uncarried();
        let wrong = lines.iter().find_map(|line| match line {
          Uncarried::CutHistory { samples } => Some(*samples as usize),
          _ => None,
        });
        assert!(
          !lines
            .iter()
            .any(|line| matches!(line, Uncarried::ReservoirCut { .. })),
          "{lines:?}"
        );
        let what = format!(
          "{}: sample {coded} its frames decode to wanted, of frame {at}, begun {early} early: \
           {lines:?}",
          source.name
        );
        let file = corpus.put(&format!("cut{at}-{early}.mp3"), &bytes);
        cases.push((file, (at, early, coded, wrong.unwrap_or(0), what)));
      }
    }
    let (paths, cases): (Vec<_>, Vec<_>) = cases.into_iter().unzip();
    let (mut exact, mut said, mut wrong_most, mut slack) = (0, 0, 0, (usize::MAX, 0));
    let mut example = false;
    for (said_of, (at, early, coded, wrong, what)) in open(&corpus, &paths).into_iter().zip(cases) {
      let mut reach = 0;
      for (index, read) in said_of.iter().enumerate() {
        let (sample, own) = (played.alone[index].0, &played.own[index]);
        let what = format!("{what}: {}", read.reader);
        let all = sample.len * source.channels;
        let len = own.samples.len() / all;
        // Where the reader plays that sample of the source's own file: past
        // its delay and what the reader skips past it, as it does — of
        // neither the recipe nor the library's 529.
        let wanted = coded - delay - played.late[index];
        assert!(wanted < len, "{what}");
        let handed = read.samples.len() / all;
        assert_eq!(handed, len - wanted, "{what}");
        assert_eq!(read.duration, (len - wanted) as i64, "{what}");
        let at_place = &own.samples[wanted * all..];
        let pairs = read
          .samples
          .chunks_exact(all)
          .zip(at_place.chunks_exact(all));
        let wrong_here = pairs
          .enumerate()
          .filter(|(_, (one, other))| !sample.same(one, other))
          .map(|(at, _)| at + 1)
          .max()
          .unwrap_or(0);
        assert!(
          wrong_here <= wrong,
          "{what}: the samples are not the recording's to {wrong_here}"
        );
        reach = reach.max(wrong_here);
      }
      if wrong == 0 {
        exact += 1;
        example |= source.name == "LAME, CRC" && at == 15 && early == 4;
      } else {
        said += 1;
        wrong_most = wrong_most.max(reach);
        slack = (slack.0.min(wrong - reach), slack.1.max(wrong - reach));
      }
    }
    eprintln!(
      "S2: {}: {exact} cuts exact, {said} said not to be, of which to {wrong_most} samples are \
       not the source's, {slack:?} fewer than said; {beyond} wanted more than the delay holds",
      source.name
    );
    assert!(exact > 0 && wrong_most > 0, "{}", source.name);
    // Somewhere as many as said, but for the filterbank's last blocks.
    assert!(slack.0 <= 96, "{}: {slack:?}", source.name);
    assert!(source.name != "LAME, CRC" || example, "{}", source.name);
  }
}
