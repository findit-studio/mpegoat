//! The report: what the stream could not carry, by name.
//!
//! A writer refuses what it cannot write at all — a frame that is not one
//! ([`FrameRefusal`](crate::FrameRefusal)), a tag past its size field
//! ([`OpenError`](crate::OpenError)) — and writes nothing of it. What it
//! can write only by leaving something out it writes, and **reports**
//! ([`Report`], [`Uncarried`]): each thing left out, by name, known at
//! open where the options settle it and at `finish` where the stream
//! does. What it writes where it knows readers will not take it is as
//! good as left out, and is reported the same way.
//!
//! | what | when | why |
//! |---|---|---|
//! | [`Uncarried::FrameCount`], [`SeekTable`](Uncarried::SeekTable), [`AudioChecksum`](Uncarried::AudioChecksum) | at open; at the first frame | MP3 into a sink that cannot seek, or of free format frames too short or too long for one: no Xing frame is written |
//! | [`Uncarried::FrameCount`] | at open | every layer I or II stream, which has no place for a count |
//! | [`Uncarried::Encoder`] | at open; at `finish` | at open the same, where an encoder was named, or a layer I or II stream, which has no place for it; at `finish` a stream of no frame, whose Xing frame was never reserved |
//! | [`Uncarried::BitRateKind`] | at open; at `finish` | a kind of bit rate libmpg123 hands over otherwise: an average or a variable one stated of a stream with no Xing frame; and at `finish` an average one, or a constant one behind a Xing frame of another rate, beside no encoder string, and frames of more than one rate whose kind nobody stated |
//! | [`Uncarried::Id3v2`], [`Uncarried::Id3v1`] | at open | a layer I or II stream is frames alone, with no header and no trailer |
//! | [`Uncarried::Id3v2Unsynchronised`] | at open | a version 2.3 tag that unsynchronisation put a zero into a frame of: written as the format has it, and misread by FFmpeg ([`Id3v2::with_unsynchronisation`](crate::Id3v2::with_unsynchronisation)) |
//! | [`Uncarried::Id3v2Skipped`] | at open | a version 2.3 tag written with unsynchronisation, which mpg123 skips whole |
//! | [`Uncarried::Id3v2EmptyText`], [`Id3v2ValuesUnread`](Uncarried::Id3v2ValuesUnread), [`Id3v2GenreRenamed`](Uncarried::Id3v2GenreRenamed), [`Id3v2KeyShared`](Uncarried::Id3v2KeyShared), [`Id3v2KeyRenamed`](Uncarried::Id3v2KeyRenamed), [`Id3v2ChapterMisread`](Uncarried::Id3v2ChapterMisread), [`Id3v2ChapterUntitled`](Uncarried::Id3v2ChapterUntitled) | at open | a text frame written as the format has it, and read otherwise by FFmpeg: an empty first value, a list, a genre that is or opens with a number — which it may read, of a number past C's `int` — a key another frame's is read under, a key that is another frame's name, a version 2.4 chapter's frame of 128 bytes or more, or a list before another of its frames, a chapter of no title; each names the first place of its kind FFmpeg hands back, so nothing of a chapter it drops but that |
//! | [`Uncarried::Id3v2ByteOrderMark`] | at open | a version 2.3 string opening with U+FEFF or U+FFFE, written as the format has it, which libmpg123 takes for a byte order mark |
//! | [`Uncarried::Id3v2EmptyValuesDropped`], [`Uncarried::Id3v2ChaptersUnread`] | at open | a version 2.4 list opening with an empty value, of which libmpg123 drops it, and a `TXXX` of one empty value but in UTF-16, which it drops whole; chapters, which libmpg123's API has no place for |
//! | [`Uncarried::Id3v2DescriptionTrimmed`] | at open | a picture's description ending in a space, which FFmpeg drops |
//! | [`Uncarried::Id3v1Cut`], [`Uncarried::Id3v1Respelled`] | at open | an ID3v1 field holds 30 bytes of ISO-8859-1, its year four |
//! | [`Uncarried::Id3v1Misread`] | at open | an ID3v1 field past ASCII, or ending in a space, or a genre past FFmpeg's list, which FFmpeg reads otherwise where the ID3v2 tag gives it no text |
//! | [`Uncarried::Id3v1Unread`] | at open | an ID3v1 tag of anything FFmpeg reads, beside an ID3v2 tag that gives FFmpeg text, of which it reads none |
//! | [`Uncarried::Gapless`], [`Uncarried::ReplayGain`] | at `finish` | stated, and no Xing frame to hold it: a sink that cannot seek, a layer I or II stream, or a stream of no frame |
//! | [`Uncarried::GaplessUnheeded`] | at `finish` | stated, and written into a Xing frame whose encoder string FFmpeg and symphonia do not take it under ([`Encoder::is_heeded`](crate::Encoder::is_heeded)) — the options' default, which names none |
//! | [`Uncarried::FrameCountUnheeded`] | at `finish` | a Xing frame filled in, of a stream of fewer than 1984 bytes before an ID3v1 tag, which FFmpeg takes for a concatenated file |
//! | [`Uncarried::DecoderDelayTrimmed`] | at `finish` | a Xing frame that gives the reader no delay and padding — none stated, or none it takes beside the encoder named — of which mpg123 drops the decoder's 529 samples all the same, and FFmpeg beside an encoder string it knows |
//! | [`Uncarried::GaplessPastStream`] | at `finish` | a delay and padding together past the samples the frames decode to |
//! | [`Uncarried::PaddingBelowDecoderDelay`] | at `finish` | a padding below the 529 samples a layer III decoder holds back, zero among them, which no reader trims to |
//! | [`Uncarried::ReplayGainUnheeded`] | at `finish` | a gain written where mpg123 does not apply it: beside no encoder string, or of no originator |
//! | [`Uncarried::ReplayGainRaised`] | at `finish` | an automatic gain beside a LAME before 3.95, which mpg123 applies 6 dB louder |
//! | [`Uncarried::ReplayGainOverridden`] | at `finish` | a gain written beside an ID3v2 `TXXX` replay gain, which FFmpeg or mpg123 takes in its place |
//! | [`Uncarried::ReplayGainPeakUnread`] | at `finish` | a peak written, which mpg123 does not read, nor FFmpeg beside no gain, nor below 42 of 2²³, which FFmpeg reads as 0, unknown |
//! | [`Uncarried::ReplayGainCut`] | at `finish` | a gain stated in hundred-thousandths of a decibel past its tenth, written cut to the tenth |
//! | [`Uncarried::LowProbeScore`] | at `finish` | a file FFmpeg's probe chains fewer than seven frames of from where the audio starts — a stream of fewer, or of free format — or whose seventh lies past the 1 MiB it reads, which FFmpeg may take for another format, by name or not |
//! | [`Uncarried::ShortStream`] | at `finish` | a file that ends before FFmpeg finds two consecutive frames alike — of fewer than two frames, of frames each unlike the next, or of free format — of which FFmpeg opens no stream |
//! | [`Uncarried::FramesSkipped`] | at `finish` | the frames before the first two consecutive frames alike in channel mode, copyright, original and emphasis, which FFmpeg skips |
//! | [`Uncarried::AudioReadAsId3v1`] | at `finish` | a stream of no ID3v1 tag whose last 128 bytes open with `TAG`, which FFmpeg and mpg123 take for one |
//! | [`Uncarried::FreeFormat`] | at the first frame | a free-format stream, which FFmpeg and symphonia do not decode |
//! | [`Uncarried::ReservoirCut`] | at the first frame | a layer III stream not stated a cut whose first frame takes audio from before it, as one cut from the middle of another does: the first frames are decoded without it |
//! | [`Uncarried::CutHistory`] | at `finish` | a stream stated a cut ([`Writer::splice`](crate::Writer::splice)) whose delay does not skip every sample its first frames decode to without the audio before the cut |
//! | [`Uncarried::JoinTrim`], [`Uncarried::JoinHistory`] | at `finish` | joins stated ([`Writer::splice`](crate::Writer::splice)): the padding and delay at them, which every reader plays, and the samples of the sound after them decoded without the audio before them in their recording |
//! | [`Uncarried::AverageBitRate`] | at `finish` | an average bit rate stated that the LAME extension's byte does not hold: past 255 kbit/s, or of a part of a kbit/s |
//! | [`Uncarried::Unsynced`] | at the first two frames, or a later layer I frame; at `finish` | a stream whose frames libmpg123 finds no spacing of from its first: of one frame and no Xing frame, of a free format frame past 3460 bytes, of a free format first frame whose header it finds alike before the next frame, or of a free format layer I frame padded otherwise than the first, which it reads three bytes long or short — named also where only the last frame is taken short, whose samples are its own where its audio ends before the bytes left |

use core::fmt;

use crate::{id3v2::Place, xing::BitRateKind};

/// A reader the report names a line of: one that reads what was written
/// otherwise, where the line says so of it alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Reader {
  /// FFmpeg 9.0.1: libavformat's MP3 demuxer and ID3 readers, as the
  /// metadata, chapters and stream they hand an application, and the
  /// replay gain its `volume` filter applies. Not FFprobe's printing of
  /// them, which writes a noncharacter such as U+FFFE as U+FFFD where the
  /// metadata holds it as written, and of which nothing is reported.
  Ffmpeg,
  /// mpg123 1.34.1: libmpg123, as its API hands an application the
  /// tags, the decoded samples, the replay gain, the gapless trim and the
  /// track's length (`mpg123_length64`) — as soon as the file is opened,
  /// which of a stream with no Xing frame is a guess by the file's size
  /// ([`Uncarried::FrameCount`]), and after `mpg123_scan` or decoding to
  /// the end, which is counted. Not
  /// the `mpg123` program's display of the tags (`-t`, `--long-tag`),
  /// which rewrites their text by the locale and by whether its output
  /// is a terminal (`check_locale`, `utf8outstr`, `src/local.c`), and of
  /// which nothing is reported.
  Mpg123,
}

impl fmt::Display for Reader {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(match self {
      Self::Ffmpeg => "FFmpeg",
      Self::Mpg123 => "mpg123",
    })
  }
}

/// A field of an ID3v1 tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Id3v1Field {
  /// The title: 30 bytes.
  Title,
  /// The artist: 30 bytes.
  Artist,
  /// The album: 30 bytes.
  Album,
  /// The year: four bytes.
  Year,
  /// The comment: 30 bytes, or 28 beside a track number.
  Comment,
  /// The genre: one byte, its index in ID3v1's list.
  Genre,
}

impl fmt::Display for Id3v1Field {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(match self {
      Self::Title => "title",
      Self::Artist => "artist",
      Self::Album => "album",
      Self::Year => "year",
      Self::Comment => "comment",
      Self::Genre => "genre",
    })
  }
}

/// Something the stream could not carry, which was written without — or
/// carries where readers are known not to take it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Uncarried {
  /// The count of frames and of bytes, from which a reader takes the
  /// stream's duration without reading all of it: the Xing frame's. An MP3
  /// stream into a sink that cannot seek is written without one, and a
  /// layer I or II stream has no place for one, whatever its sink.
  ///
  /// A reader that opens the file then **estimates the duration**, and it
  /// may be off: FFmpeg by the file's size and the bit rate it reads of
  /// the first frames (`estimate_timings_from_bit_rate`,
  /// `libavformat/demux.c` in FFmpeg 9.0.1), libmpg123 by the size and the
  /// first frame's length (`mpg123_length64`: "It will guess based on file
  /// size if neither Info frame nor scan data are present", `mpg123.h` in
  /// mpg123 1.34.1). Of a constant bit rate that is off by a frame's
  /// padding or an ID3v1 tag's bytes — FFmpeg's own MP2 of 192 kbit/s, of
  /// 132,480 samples, is 132,478 to FFmpeg and 132,676 to libmpg123 — and
  /// of two streams joined, of 192 and of 64 kbit/s, by a third. It is
  /// named of every such stream, though an estimate may come out right.
  /// `mpg123_scan`, and decoding to the end in either, count the samples.
  FrameCount,
  /// The table of contents a reader seeks by: the Xing frame's.
  SeekTable,
  /// The music length and the CRC-16 of the audio: the LAME extension's.
  AudioChecksum,
  /// The encoder's short version string the options named: the LAME
  /// extension's.
  Encoder,
  /// The kind of bit rate, to mpg123, which hands over `read`
  /// (`mpg123_info2`'s `vbr`) — of a stream of another kind, or of one
  /// whose kind nobody stated and whose frames, of more than one bit rate,
  /// do not say it
  /// ([`Options::with_bit_rate_kind`](crate::Options::with_bit_rate_kind)).
  ///
  /// libmpg123 states a constant kind of a stream with no Xing frame,
  /// whatever its frames' rates are, and reads a Xing frame's recording
  /// method beside an encoder string alone (`check_lame_tag`,
  /// `src/libmpg123/parse.c` 182, 276, 316–331 in mpg123 1.34.1): 1 as
  /// constant, 2 as average, and any other, zero for unknown among them, as
  /// variable. Beside none it goes by the frame's four letters: `Xing` as
  /// variable, `Info` as constant. So it is named:
  ///
  /// - constant: of a stream with no Xing frame — a sink that cannot seek,
  ///   a layer I or II stream, or no frame — where an average or a variable
  ///   kind was stated, or the frames are of more than one bit rate;
  /// - variable: of frames of more than one bit rate where no kind was
  ///   stated, or a constant one, which they refute; and beside no encoder
  ///   string of an average kind, or of a constant stream whose Xing frame
  ///   is of a higher rate than its frames, to hold the tag, and signed
  ///   `Xing` for it.
  ///
  /// FFmpeg hands over no kind of bit rate.
  BitRateKind {
    /// The kind mpg123 hands over.
    read: BitRateKind,
  },
  /// The encoder delay and padding the caller stated, without which
  /// playback is not gapless: the LAME extension's. Of layers I and II a
  /// delay and a padding of zero are what a stream without any is played
  /// by, and are not named; of layer III they are, as its decoder's own
  /// 529 samples are dropped only where the two are stated.
  Gapless {
    /// The delay stated, in samples.
    delay: u16,
    /// The padding stated, in samples.
    padding: u16,
  },
  /// The encoder delay and padding the caller stated, to FFmpeg and
  /// symphonia: they are written, into a Xing frame whose encoder string
  /// those readers do not take them under. Both take them only beside a
  /// string that opens with `LAME`, `Lavf` or `Lavc`
  /// ([`Encoder::is_heeded`](crate::Encoder::is_heeded)), and read such a
  /// file with nothing trimmed; so playback is not gapless there. Beside
  /// no string at all — the options' default — mpg123 and LAME's decoder
  /// do not take them either, and mpg123 drops the decoder's own delay in
  /// their place ([`Self::DecoderDelayTrimmed`]). Name the encoder
  /// ([`Options::with_encoder`](crate::Options::with_encoder)) and they
  /// are taken.
  GaplessUnheeded {
    /// The delay stated, in samples.
    delay: u16,
    /// The padding stated, in samples.
    padding: u16,
  },
  /// The count of frames, to FFmpeg, and the padding with it: written,
  /// into the Xing frame, and dropped, as of a stream so short FFmpeg
  /// takes the ID3v1 tag after it for more stream, and the file for a
  /// concatenated one.
  ///
  /// FFmpeg's reader measures the bytes from after the Xing frame's
  /// header to the file's end, and where they are more than the frame
  /// counts by over a sixteenth of the count, it drops the count of
  /// frames (`mp3_parse_info_tag`, `libavformat/mp3dec.c` 176–199 in
  /// FFmpeg 9.0.1): it states the duration by the bit rate, and, as it
  /// cuts the padding off only by the count (263–266), decodes the
  /// padding past the decoder's delay of 529 samples; it still takes the
  /// delay. The ID3v1 tag's 128 bytes are over a sixteenth of a stream of
  /// fewer than 1984 bytes — about an eighth of a second at 128 kbit/s,
  /// two seconds at 8 kbit/s; without the tag
  /// ([`Options::with_id3v1`](crate::Options::with_id3v1)), FFmpeg takes
  /// the count.
  FrameCountUnheeded {
    /// The bytes the Xing frame counts: its own and the frames'.
    bytes: u32,
  },
  /// The stream's first 529 samples, to the reader named: the decoder's
  /// own delay ([`Gapless::DECODER_DELAY`](crate::Gapless::DECODER_DELAY)),
  /// which it drops of a stream whose Xing frame gives it no delay and
  /// padding to trim by, and so hands over 529 samples fewer than the
  /// frames code ([`Finished::samples`](crate::Finished::samples)), and
  /// cuts nothing off the end.
  ///
  /// - mpg123 drops them wherever it reads a Xing frame's count of frames,
  ///   which every one the writer fills in holds (`check_lame_tag`,
  ///   `src/libmpg123/parse.c` 212, and `INT123_frame_gapless_init`,
  ///   `frame.c` 840–855, in mpg123 1.34.1), and of no Xing frame drops
  ///   nothing. It is named where no delay and padding were stated
  ///   ([`Writer::set_gapless`](crate::Writer::set_gapless)), where those
  ///   stated were written as none ([`Self::GaplessPastStream`]), and
  ///   where the options name no encoder, beside which it takes none.
  /// - FFmpeg drops them only beside an encoder string it knows
  ///   ([`Encoder::is_heeded`](crate::Encoder::is_heeded);
  ///   `mp3_parse_info_tag`, `libavformat/mp3dec.c` 255–262 in FFmpeg
  ///   9.0.1). It is named beside one where none were stated, or were
  ///   written as none — but not of a stream it decodes nothing of
  ///   ([`Self::ShortStream`], [`Self::FreeFormat`]).
  ///
  /// Where the reader takes the delay and padding stated, the 529 samples
  /// are part of what they state, and nothing is reported.
  DecoderDelayTrimmed {
    /// The reader.
    reader: Reader,
  },
  /// The encoder delay and padding the caller stated, past the stream:
  /// more samples together than its frames decode to, which no reader
  /// can trim, and FFmpeg states as a duration below zero. The Xing frame
  /// holds zeros in their place, as of a stream that states none.
  GaplessPastStream {
    /// The delay stated, in samples.
    delay: u16,
    /// The padding stated, in samples.
    padding: u16,
    /// The samples the stream's frames decode to, of each channel.
    samples: u64,
  },
  /// The end of the audio the caller stated, to every reader: a padding
  /// below the 529 samples a layer III decoder delays its output by
  /// ([`Gapless::DECODER_DELAY`](crate::Gapless::DECODER_DELAY)). It is
  /// written as stated, and the last `529 − padding` samples the delay
  /// and padding state as audio are still in the decoder when its frames
  /// run out: FFmpeg and mpg123 decode that many fewer, as no reader
  /// trims a padding below zero (`mp3dec.c` 264 in FFmpeg 9.0.1). FFmpeg
  /// counts them in the duration it states all the same: of 12 frames, a
  /// delay of 576 and a padding of zero, it states 13,248 samples and
  /// decodes 12,719. mpg123 states what it decodes.
  ///
  /// A padding of zero is what FFmpeg's muxer writes of a last packet that
  /// says nothing of its end, and what the end of a cut has: the encoder's
  /// padding was cut off with it. State the 529 samples that have no frame
  /// to come out of as padding, and the time is what the readers decode.
  PaddingBelowDecoderDelay {
    /// The padding stated, in samples.
    padding: u16,
  },
  /// The replay gain the caller stated: the LAME extension's.
  ReplayGain,
  /// The replay gain the caller stated, to mpg123: written, and not
  /// applied. mpg123 reads the LAME extension only beside an encoder
  /// string — none is the options' default
  /// ([`Options::with_encoder`](crate::Options::with_encoder)) — and
  /// takes a gain of no originator ([`Originator::Unset`](crate::Originator::Unset))
  /// for a gain not set (`check_lame_tag`, `src/libmpg123/parse.c` 276,
  /// 368 in mpg123 1.34.1). FFmpeg reads it either way. The peak mpg123
  /// reads in no case ([`Self::ReplayGainPeakUnread`]).
  ReplayGainUnheeded,
  /// The replay gain the caller stated, to mpg123: of the automatic
  /// originator ([`Originator::Automatic`](crate::Originator::Automatic),
  /// a [`Gain`](crate::Gain)'s default) beside an encoder string mpg123
  /// takes for a LAME before 3.95 ([`Encoder::is_old_lame`](crate::Encoder::is_old_lame)),
  /// whose gains were of an 83 dB reference: mpg123 applies it 6 dB
  /// louder than written (`check_lame_tag`, `src/libmpg123/parse.c`
  /// 288–305, 373 in mpg123 1.34.1). For a gain such a LAME wrote that is
  /// the gain it meant; for any other, 6 dB more. FFmpeg reads it as
  /// written.
  ReplayGainRaised,
  /// The replay gain the caller stated, to `reader`: written beside an
  /// ID3v2 tag's `TXXX` replay gain, which the reader takes in its place.
  /// Reported of a reader that reads both: the tag's frames — mpg123
  /// skips a version 2.3 tag written with unsynchronisation whole
  /// ([`Self::Id3v2Skipped`]), and of one FFmpeg misreads
  /// ([`Self::Id3v2Unsynchronised`]) the frames it reads are followed —
  /// and the Xing frame's gain ([`Self::ReplayGainUnheeded`]).
  ///
  /// FFmpeg files the first `TXXX` of each description, case aside, and
  /// where it files a `REPLAYGAIN_TRACK_GAIN` or `REPLAYGAIN_ALBUM_GAIN`
  /// of a value it reads — any but a number past ±21474.83647 dB as
  /// `strtol` reads it into an `int`; text of no number, an empty value
  /// among it, reads as 0 dB — it replaces the LAME extension's gains and
  /// peak, all, with the tag's (`parse_value`, `ff_replaygain_export`,
  /// `libavformat/replaygain.c` 38–66, 94–106, after `mp3_read_header`
  /// read the Xing frame's, `libavformat/mp3dec.c` 407–410 in FFmpeg
  /// 9.0.1). A peak alone it does not take.
  ///
  /// mpg123 takes a `TXXX` of the description `REPLAYGAIN_TRACK_GAIN` or
  /// `REPLAYGAIN_TRACK_PEAK`, case aside, of a value not empty, for the
  /// track's gain or peak, and drops the LAME extension's gain of the
  /// track for it — for the peak alone too, the gain then none; the
  /// album's likewise (`process_extra`, `src/libmpg123/id3.c` 750–801,
  /// and `check_lame_tag`, `parse.c` 382–389, in mpg123 1.34.1).
  ReplayGainOverridden {
    /// The reader.
    reader: Reader,
  },
  /// The replay gain's peak the caller stated, to `reader`: written, and
  /// not read. mpg123 reads no peak of the LAME extension ("I won't use
  /// this", `check_lame_tag`, `src/libmpg123/parse.c` 334–353 in mpg123
  /// 1.34.1), so it does not keep a gain it applies below clipping by it,
  /// as it keeps one by a `TXXX` peak. FFmpeg reads it only beside a gain
  /// (`ff_replaygain_export_raw`, `libavformat/replaygain.c` 75 in FFmpeg
  /// 9.0.1), and there its `volume` filter keeps the track's gain below
  /// clipping by it (`replaygain_noclip`, `libavfilter/af_volume.c` 86,
  /// 341–364). Beside the album's gain alone FFmpeg reads it as the
  /// track's peak, which the LAME extension's peak is (`mp3_parse_info_tag`,
  /// `libavformat/mp3dec.c` 294), and its filter keeps the album's gain
  /// below clipping by the album's peak, of which there is none: read as
  /// written, and not reported.
  ///
  /// FFmpeg hands the peak over in hundred-thousandths of full scale
  /// (`AVReplayGain`'s `track_peak`), rounded to the nearest
  /// (`av_rescale(v, 100000, 1 << 23)`, `mp3dec.c` 224–225) — that API's
  /// precision, and not reported — of which zero states the peak
  /// unknown: so a peak below 42 of 2⁻²³, which rounds to zero, it reads
  /// as none beside a gain too, and that is reported.
  ReplayGainPeakUnread {
    /// The reader.
    reader: Reader,
  },
  /// The replay gain the caller stated in hundred-thousandths of a
  /// decibel, past its tenth: written cut to the tenth toward zero, as
  /// the LAME extension holds tenths and FFmpeg's muxer cuts it so
  /// (`mp3enc.c` 437, 444 in FFmpeg 9.0.1) — the hundred-thousandths cut
  /// of the track's gain and of the album's, of their sign, zero of one
  /// stated in tenths or not stated ([`Gain::cut`](crate::Gain::cut)).
  ReplayGainCut {
    /// The hundred-thousandths of a decibel cut of the track's gain.
    track: i16,
    /// Of the album's.
    album: i16,
  },
  /// The file, to FFmpeg: one it may take for another format, and so read
  /// none of its audio and none of its tags — by its name or not. Before it
  /// opens a file, FFmpeg asks every format's probe for a score, of the
  /// bytes from where the audio starts, after an ID3v2 tag, in rounds: of
  /// the file's first 2048 bytes, then twice as many each round, to 1 MiB.
  /// It takes the first format to score above 25 in a round. MPEG audio's
  /// chains frames, each a frame's length after the last, to the first it
  /// reads no header of — a free format frame's; of seven chained from
  /// where the audio starts, the Xing frame among them, within the round's
  /// bytes, it scores 52, and FFmpeg takes the file for MPEG audio at that
  /// round: the first, of frames of about 340 bytes or fewer past no tag,
  /// and a later one of longer frames — the second, of frames of 417 bytes
  /// at 128 kbit/s and 44.1 kHz. Of fewer it scores 25 at most — 25 of four
  /// to six that fill more than half the bytes, 1 of fewer. Of 25 or less,
  /// no more than FFmpeg asks a format to pass before the file's end, it
  /// picks at the end, by the highest score of every format's, and of two
  /// alike none (`mp3_read_probe`, `libavformat/mp3dec.c` 68–131, and
  /// `av_probe_input_format3` and `av_probe_input_buffer2`,
  /// `libavformat/format.c` 156–346, in FFmpeg 9.0.1). Other formats'
  /// probes score bytes of the frames and of an ID3v1 tag: MPEG-TS's 2 of a
  /// file of 204 bytes or more holding a `0x47` byte it counts — the `G` of
  /// `TAG` among them — and H.266's 12 of some of LAME's frames, each over
  /// MPEG audio's 1, which FFmpeg then opens as that format, of no sample.
  /// The name lends MPEG audio's probe little: a score of 1 at least, or 24
  /// beside an ID3v2 tag of more than half the bytes. The writer models
  /// MPEG audio's own score, at the round where FFmpeg settles, and no
  /// other format's: where MPEG audio's is 25, at the file's end, no other
  /// format's probe was seen to reach it; and in the rounds before FFmpeg
  /// reads seven frames, where MPEG audio's is 25 at most, no sweep found
  /// another format's scoring above 25 on these streams, which would take
  /// the file. It reports every file whose frames, by their headers, leave
  /// FFmpeg's probe unsure, as FFmpeg itself warns of it (`detected only
  /// with low score`). Of an ID3v2 tag
  /// of 1 MiB or more, which is all the probe reads, MPEG audio's scores 48
  /// by the tag at the round of 1 MiB, and FFmpeg takes it then — of the
  /// rounds before, it scores 12, or 50 by the name; of one within 16 bytes
  /// short of 1 MiB, it scores it 24. mpg123 reads no format's probe, and
  /// decodes every frame of such a stream as of a longer one. A file of no
  /// byte reports nothing.
  LowProbeScore {
    /// The frames FFmpeg's probe chains from where the audio starts, the
    /// Xing frame among them, each read whole, within the 1 MiB it reads:
    /// fewer than seven but for one whose seventh lies past it.
    chained: u64,
  },
  /// The file, to FFmpeg: one its demuxer opens no stream of, and reads
  /// nothing of, its tags with it. It looks for two consecutive frames
  /// alike in the header bits it compares ([`Self::FramesSkipped`]) where
  /// the audio starts, after the Xing frame where there is one, and fails
  /// where the file ends within the 64 KiB it searches
  /// (`mp3_read_header`, `libavformat/mp3dec.c` 414–431 in FFmpeg 9.0.1):
  /// a stream of fewer than two frames — one, or none beside a tag — or
  /// of frames each unlike the next, or a free format stream, of whose
  /// headers it reads none. mpg123 decodes the one frame of a stream with
  /// a Xing frame, and nothing of one without, and every frame of a
  /// longer stream. A file of no byte reports nothing.
  ShortStream {
    /// The stream's frames.
    frames: u64,
  },
  /// The audio the stream's first frames take from before its start, of
  /// a stream not stated a cut: the last `bytes` of it, which the stream
  /// does not hold. A layer III frame may hold its audio in the frames
  /// before it, the **bit reservoir**, and says how far back its own starts
  /// (`main_data_begin`, ISO/IEC 11172-3 2.4.1.7): an encoder's first frame
  /// nowhere before itself, and the first frame of a stream cut from the
  /// middle of another, most often, some way. The readers decode what it
  /// lacks as silence, and the times stay right: of one of LAME's streams
  /// of 128 kbit/s, cut where the first frame starts 489 bytes back, the
  /// first 2,784 samples of each channel are not the source's in FFmpeg,
  /// 1,729 of them silence, and the first 3,275 in libmpg123, 2,352 of
  /// them.
  ///
  /// Told nothing of a cut, the writer takes the frames for a whole
  /// recording, from its start ([the seam module](crate::seam)), of which
  /// this frame cannot be the first; it says no more than that. State the
  /// cut ([`Writer::splice`](crate::Writer::splice)), and the report says
  /// in its place how many of the sound's first samples are not the
  /// source's, of the reservoir's bytes and of what else the decoder
  /// carries from frame to frame, and the cut is exact where it says
  /// none ([`Self::CutHistory`]).
  ReservoirCut {
    /// The bytes before the stream its first frame's audio starts at: to
    /// 511 of MPEG-1, and to 255 of the lower sampling frequencies.
    bytes: u16,
  },
  /// The audio before the cut the caller stated
  /// ([`Writer::splice`](crate::Writer::splice)), which a decoder needs to
  /// decode the stream's first frames as the recording's: the first
  /// `samples` samples of the sound as stated, from where the delay says it
  /// starts, are not the source's. A decoder carries its filterbank's
  /// history from frame to frame and, of layer III, the transform's overlap
  /// and the bit reservoir's bytes ([the seam module](crate::seam)); a cut
  /// has none of them, so the samples its first frames decode to are not
  /// the recording's up to a bound the writer reads off the frames, and
  /// where the delay stated ([`Gapless`](crate::Gapless)) does not skip
  /// them all, the rest are played. It is the most that are: the last may differ by
  /// less than a sample's last bit, and FFmpeg decodes a frame's second
  /// granule whose audio is there though its first's is not.
  ///
  /// **No line is an exact cut in a reader that takes the delay.** The
  /// sound counted is what a reader plays that takes the delay and padding
  /// stated, from the sample the delay was set to. One that does not —
  /// beside an encoder named that it does not know, or of a stream with no
  /// Xing frame, written into a sink that cannot seek — plays from its own
  /// first sample, the samples begun early among them, and the report says
  /// so of it ([`Self::GaplessUnheeded`], [`Self::Gapless`],
  /// [`Self::DecoderDelayTrimmed`]), not here: of LAME's frames 37 to 76
  /// of 128 kbit/s without a reservoir, a frame early, a delay of 623 and
  /// no encoder named, FFmpeg plays the 1,152 samples before the one
  /// wanted, the first 992 not the source's, and libmpg123, which skips its
  /// decoder's 529, the 623, 456 of them not the source's.
  ///
  /// **To cut exactly, begin the stream early, and state the samples it is
  /// early by as the delay.** A reader skips the delay stated and its
  /// decoder's own 529 samples ([`Gapless::DECODER_DELAY`](crate::Gapless::DECODER_DELAY))
  /// of what the stream's frames decode to: to start at the `K`-th of them,
  /// counted from naught at the stream's first frame, state the delay `K −
  /// 529`, which `Gapless::from_skip_samples(K, discard)` states. Of a
  /// recording whose encoder states a delay `d`, its sample `s`, as it
  /// plays, is the `s + d + 529`-th its frames decode to: begun at its
  /// frame `f`, of `n` samples each, `K` is `s + d + 529 − f × n`. Begin at
  /// least one frame early, for the filterbank and the transform — two at
  /// the lower sampling frequencies, whose frames are of 576 samples — and
  /// more where the frames after the cut take audio from before it, up to
  /// 511 bytes back, 255 at the lower frequencies; the line says whether it
  /// was enough, and is not there where it was. The delay holds 4,095
  /// samples, so `K` is at most 4,624, four frames of 1,152 and 16: where
  /// the reservoir asks more, the line stays, or encode without one (`lame
  /// --nores`), whose cuts ask a frame, and two at the lower frequencies: of
  /// LAME's 64 kbit/s at 16 kHz without one, a cut begun a frame early has
  /// samples not the source's to the 392nd in FFmpeg and the 385th in
  /// libmpg123, and begun two early none.
  ///
  /// Of layers I and II, whose streams have no place for a delay
  /// ([`Self::Gapless`]), the filterbank's 480 samples are always played:
  /// `samples` is 480 less the delay stated, from whose end the sound is
  /// counted.
  CutHistory {
    /// The first samples of the sound that are not the source's, of each
    /// channel.
    samples: u64,
  },
  /// The padding and delay at the joins the caller stated
  /// ([`Writer::splice`](crate::Writer::splice), [`Seam`](crate::Seam)):
  /// `samples` in all, of the sound as stated, which every reader that
  /// takes the stream's delay and padding plays between the pieces'
  /// sounds, and counts in the duration it states. A stream has one delay,
  /// at its start, and one padding, at its end ([`Gapless`](crate::Gapless)),
  /// and no place for these: of two recordings LAME made of three seconds
  /// each, (576, 756) each, joined whole, FFmpeg and libmpg123 alike play
  /// 1,332 samples more than the two one after the other. What the
  /// stream's delay or padding drops is not played, and not counted
  /// ([the seam module](crate::seam)): of LAME's two frames of 320 samples,
  /// (576, 1408), before one of the three seconds, the 1,984 at the join
  /// are played of a delay of 576, 115 of one of 2,765, and none of one of
  /// 2,880, of which there is no line. No join in the sound is exact: to
  /// join without these, decode the pieces, and encode them again.
  JoinTrim {
    /// The samples played between the pieces' sounds, of each channel.
    samples: u64,
  },
  /// The audio before each piece joined on in its own recording, which a
  /// decoder needs to decode its first frames as the recording's
  /// ([`Writer::splice`](crate::Writer::splice)): `samples` of the sound
  /// as stated after the joins, in all, are not the source's
  /// ([the seam module](crate::seam)). A reader decodes the
  /// frames joined on with what it carries from the piece before — its
  /// filterbank's history, and of layer III the transform's overlap and
  /// the bit reservoir's bytes, which it takes for the piece's own audio
  /// ([the seam module](crate::seam)) — up to a bound the writer reads off
  /// the frames, and those past the piece's delay
  /// ([`Seam::delay`](crate::Seam::delay)) are its sound. And of layer III
  /// the piece before's last samples come out of the decoder 529 samples
  /// late, with the next piece's first frame, and are mixed with it where
  /// its padding does not cover them. It is the most that are, as of a cut
  /// ([`Self::CutHistory`]); a piece begun early by its delay has fewer,
  /// and as many more played between ([`Self::JoinTrim`]).
  JoinHistory {
    /// The samples of the sound after the joins that are not the source's,
    /// of each channel.
    samples: u64,
  },
  /// The average bit rate stated
  /// ([`Options::with_bit_rate`](crate::Options::with_bit_rate) beside
  /// [`BitRateKind::Average`](crate::BitRateKind::Average)), to mpg123:
  /// the LAME extension holds it in one byte of whole kbit/s, as LAME
  /// writes it (`VbrTag.c` 806–809 in LAME 4.0), and `stated` is no such.
  /// Past 255 kbit/s it is written as 255, as LAME writes its own `--abr
  /// 280` and `--abr 320`; of a part of a kbit/s, as the whole kbit/s
  /// below, and below one as zero, which states none. libmpg123 hands
  /// over what is written (`mpg123_info2`'s `abr_rate`, beside an encoder
  /// string); FFmpeg reads none of it.
  AverageBitRate {
    /// The rate stated, in bits a second.
    stated: u32,
  },
  /// The stream's first frames, to FFmpeg: `frames` of them, which its
  /// demuxer skips as junk. It opens a stream at the first two
  /// consecutive frames alike in the header bits it compares — all but
  /// the CRC bit, the bit rate, the padding, the private bit and the mode
  /// extension: the channel mode, copyright, original and emphasis among
  /// them (`MP3_MASK`) — that start within 64 KiB of where the audio
  /// starts, after the Xing frame (`mp3_read_header`,
  /// `libavformat/mp3dec.c` 414–436 in FFmpeg 9.0.1). The standard lets
  /// those bits change from frame to frame, and a stream joined from two
  /// sources' frames can open on a frame unlike the next. mpg123 decodes
  /// every frame. Where no two alike start within the 64 KiB, FFmpeg
  /// opens the stream at its first frame and skips none — or, where the
  /// file ends first, opens none ([`Self::ShortStream`]). The search is
  /// followed by the frames' headers: FFmpeg's looks at every byte, and
  /// bytes within a frame that read as two headers alike, a frame's
  /// length apart, it would open at first; the writer does not read the
  /// frames' contents for them.
  ///
  /// The padding at the end goes with them: FFmpeg cuts it at the sample
  /// the Xing frame's count of frames puts the end at
  /// (`first_discard_sample`, `libavformat/mp3dec.c` 263–265), which the
  /// frames it decodes, fewer by those it skips, do not reach. So it
  /// decodes `frames × 1152` samples fewer at the start, or 576 of MPEG-2
  /// and 2.5, and at the end the padding as audio but for the 529 samples
  /// the decoder holds back — one line, as the two follow from the one
  /// skip, and a stream FFmpeg skips nothing of it trims right.
  FramesSkipped {
    /// The frames FFmpeg skips, from the first.
    frames: u64,
  },
  /// The stream, to FFmpeg and symphonia: of free format, which neither
  /// decodes. FFmpeg decodes no sample of it (`Header missing`, FFmpeg
  /// 9.0.1): of a file whose stream runs past the 64 KiB it searches for
  /// two frames it reads the header of, it opens the stream and states
  /// its duration by the Xing frame where there is one; of a shorter one
  /// it opens no stream at all, which is reported too
  /// ([`Self::ShortStream`]). symphonia 0.6.1 refuses to open it. mpg123
  /// decodes it, from a file or any input it can read ahead of — where
  /// it finds the frames' spacing ([`Self::Unsynced`]).
  FreeFormat,
  /// The stream, to mpg123: of frames libmpg123 finds no spacing of from
  /// its first, and decodes none or a part of. Before it decodes, it
  /// looks for the next frame from the first it reads — the Xing frame
  /// where there is one — and of a free format stream it takes the
  /// frames' length from that search: the first four bytes after the
  /// first frame's header alike it in the sync bits, version, layer, bit
  /// rate index, sample rate and channel mode (`guess_freeformat_framesize`
  /// and `HDR_SAMEMASK`, `src/libmpg123/parse.c` 737–766 and
  /// `mpeghead.h` 81 in mpg123 1.34.1), searched to 3460 bytes, and then
  /// every frame after it of that length, less the first's padding bit
  /// and plus its own, each as a byte (847, 864). So:
  ///
  /// - a stream of one frame and no Xing frame, of which it finds no
  ///   frame after the first and decodes nothing (`do_readahead`, "a
  ///   one-frame stream", 1089–1135) — of the table's bit rates as of
  ///   free format — or, of a free format frame holding four bytes alike
  ///   its header, the frame to those bytes (below);
  /// - a free format frame of more than 3460 bytes, past the 3456 after
  ///   its header libmpg123 holds a frame to (`MAXFRAMESIZE`,
  ///   `frame.h` 31), which it takes to the first four bytes alike its
  ///   header at or before 3460 bytes where it finds such, and of which
  ///   it decodes nothing where it does not;
  /// - a free format stream whose first frame's header libmpg123 finds
  ///   alike elsewhere before the next frame — the next of another
  ///   channel mode (a stream of stereo then joint stereo), or four bytes
  ///   within the frame that read so — and takes its length wrong;
  /// - a free format layer I stream of a frame padded otherwise than the
  ///   first, whose padding slot is four bytes and not the one libmpg123
  ///   counts: an unpadded frame after a padded first it reads three
  ///   bytes long, past the next frame's header, and loses the next frame;
  ///   a padded one after an unpadded first three bytes short, and finds
  ///   the next frame three bytes on, or takes the slot's last bytes for
  ///   its header where they read as one. Either way it searches for the
  ///   next frame anew, and decodes it of a fresh decoder (`wetwork`,
  ///   1312–1400; `INT123_decode_update`, `libmpg123.c` 878–886), so of
  ///   other samples than the frames'. A padded last frame it reads
  ///   three bytes short, and finds none after.
  ///
  /// Where the frame libmpg123 takes short is the stream's last — a lone
  /// frame, to four bytes within it alike its header, where no frame fits
  /// after them; a padded last layer I frame after an unpadded first —
  /// it reads every frame where it was written, of the first frame's
  /// decoder, to the track's end; but for a lone frame before an ID3v1
  /// tag, of which it reads the bytes it left and the tag's for a frame,
  /// and decodes one more or ends in an error. It decodes that frame of
  /// the bytes it took (`mpg123_info2`'s frame size): of the frame's own
  /// samples where the frame's audio ends before the bytes it leaves, as
  /// a frame of silence's does, and of others where the audio runs into
  /// them — where it runs out of bits, and fills the frame's last
  /// samples with zeros (`NEED_BITS`, `layer1.c` 37–43). Where they are
  /// the frame's own, so is the track's length libmpg123 states after
  /// `mpg123_scan` or after decoding to the end, and the report names
  /// more than the samples and the scanned length need. Before any scan
  /// it states a length it guesses by the file's size and the bytes it
  /// took (`mpg123_length64`; [`Self::FrameCount`]): of a lone layer II
  /// frame of 1200 bytes, its header again at 700, 1974 samples, of 1152
  /// written. The writer reads no frame's audio — not layer I's or II's
  /// allocation, nor layer III's side information and main data — and
  /// names the stream either way. It counts none of the bits libmpg123
  /// checks a frame's audio against before decoding it (`NEED_BITS`,
  /// `needbits`, `part2_3_length`): that would model one libmpg123
  /// version's undocumented internals, and where the model drifted, a
  /// stream named now would go unnamed — a loss unreported, where the
  /// cost of naming it is a stream named that reads right.
  ///
  /// The standard lets the channel mode change from frame to frame, and
  /// FFmpeg decodes no free format stream at all ([`Self::FreeFormat`]).
  /// The Xing frame the writer reserves of a free format stream keeps the
  /// first frame's channel mode ([`FrameRefusal::XingFrame`] aside), so
  /// libmpg123 finds the spacing from it where no four bytes within it
  /// read as the header.
  ///
  /// [`FrameRefusal::XingFrame`]: crate::FrameRefusal::XingFrame
  Unsynced,
  /// The audio's end, to FFmpeg and mpg123: of a stream of no ID3v1 tag
  /// whose last 128 bytes open with `TAG`, which is an ID3v1 tag's place
  /// and its first three bytes, and all either reader asks of one. mpg123
  /// hands over the bytes as a tag (`mpg123_id3`), and FFmpeg reads them
  /// as one where the ID3v2 tag gives it no text (`ff_id3v1_read`,
  /// `libavformat/id3v1.c` 278–300 in FFmpeg 9.0.1): a title and a genre
  /// nobody stated. Both decode the frames whole. A frame may hold the
  /// three bytes there in its ancillary data, or its audio, and is an
  /// MPEG audio frame all the same; one in 2²⁴ ends so by chance. Only the
  /// last frames' bytes matter, and no frame is known for the last as it
  /// is taken, so none is refused for it; a stream that states an ID3v1
  /// tag of its own ([`Options::with_id3v1`](crate::Options::with_id3v1))
  /// is not read so. The ID3v2 tag's bytes are not looked at: of fewer
  /// than 128 bytes of frames and no Xing frame, nothing is named.
  AudioReadAsId3v1,
  /// The ID3v2 tag the options held: a layer I or II stream is frames
  /// alone.
  Id3v2,
  /// The ID3v2 tag, to FFmpeg: a version 2.3 tag that unsynchronisation
  /// put a zero into a frame of. It is written as the format has it, and
  /// FFmpeg's reader takes a frame's size for its bytes in the file: it
  /// reads the frame the first zero falls in cut short, and the frames
  /// after it from the wrong place or not at all
  /// ([`Id3v2::with_unsynchronisation`](crate::Id3v2::with_unsynchronisation)).
  /// A zero after the last frame it takes for padding, and reads right;
  /// version 2.4's tag it reads right. mpg123 reads none of such a tag
  /// ([`Self::Id3v2Skipped`]).
  Id3v2Unsynchronised,
  /// The ID3v2 tag, to mpg123: a version 2.3 tag written with
  /// unsynchronisation — where the scheme put a zero in, anywhere, as a
  /// tag it leaves as it was is written without — which mpg123 skips
  /// whole, reading none of its frames: its text, its pictures, a replay
  /// gain it holds (`INT123_parse_new_id3`, `src/libmpg123/id3.c`
  /// 1081–1086 in mpg123 1.34.1: "v2.3 de-unsync not implemented yet").
  /// FFmpeg reads it, but where a zero falls in a frame
  /// ([`Self::Id3v2Unsynchronised`]).
  Id3v2Skipped,
  /// A text frame, to FFmpeg and mutagen: one whose first value is empty
  /// and which is no `TXXX` — written, of its encoding byte alone where
  /// it holds no other value, as the format has it, and read as no frame
  /// at all (`read_ttag`, `libavformat/id3v2.c` 368–369 in FFmpeg 9.0.1).
  /// ExifTool and the `id3` crate read the empty string back, and so
  /// does libmpg123 of a frame of no other value; what it makes of a
  /// list that opens with empty values is its own line
  /// ([`Self::Id3v2EmptyValuesDropped`]). The first such frame, of the
  /// tag's and then its chapters'.
  Id3v2EmptyText {
    /// The frame.
    at: Place,
  },
  /// A text frame's values after its first, to FFmpeg: a version 2.4
  /// list, written as the format has it, of which FFmpeg reads the first
  /// value alone (`read_ttag`, `libavformat/id3v2.c` 351–374 in FFmpeg
  /// 9.0.1). mutagen and the `id3` crate read every value, and libmpg123
  /// hands each over, parted by zeros (`INT123_id3_to_utf8`,
  /// `src/libmpg123/id3.c` 395–408 in mpg123 1.34.1) — but the empty
  /// values a list opens with ([`Self::Id3v2EmptyValuesDropped`]). The
  /// first such frame.
  Id3v2ValuesUnread {
    /// The frame.
    at: Place,
  },
  /// A genre, to FFmpeg: a `TCON` whose first value is a number of ID3v1's
  /// list or opens with one — `17`, `(17)`, `80s Pop`, `(4)Eurodisco` —
  /// of which FFmpeg reads the number and presents the name of ID3v1's
  /// genre of that index in its place, the rest dropped: `Rock`, `Rock`,
  /// `Folk`, `Disco` (`read_ttag`, `libavformat/id3v2.c` 356–360 in FFmpeg
  /// 9.0.1). Of a number alone that is what the format means by it
  /// (ID3v2.4 §4.2.3; ID3v2.3 §4.2.1), and the number is not handed over
  /// all the same. A value that opens with a number past C's `int` is
  /// named too, as one FFmpeg **may** read so: it reads the number with
  /// `%d`, which C leaves undefined there, so what it presents is the
  /// platform's to make — FFmpeg on macOS presents `Rock` of
  /// `4294967313foo`, of `-4294967279tail` and of `(4294967313)`, and
  /// `4294967500` as it is written.
  /// libmpg123 hands the `TCON` over as written (`process_text`,
  /// `src/libmpg123/id3.c` 465–509 in mpg123 1.34.1): its genre is the
  /// application's to read. The first such frame: of one FFmpeg renames,
  /// where there is one, before any it may.
  Id3v2GenreRenamed {
    /// The frame.
    at: Place,
  },
  /// Two text frames, to FFmpeg: read under one key of its metadata.
  /// FFmpeg files a text frame under a key — a `TXXX`'s description, any
  /// other frame's identifier — with case ignored, and drops a frame of a
  /// key a frame before it was filed under (`read_ttag`'s
  /// `AV_DICT_DONT_OVERWRITE`, `libavformat/id3v2.c` 342, 374 in FFmpeg
  /// 9.0.1); it renames the identifiers it knows to keys of its own —
  /// `TPE1` to `artist`, both `TDRC` and `TDRL` to `date`, and in the tag,
  /// not a chapter, version 2.2's `TT2` to `title`
  /// (`ff_id3v2_34_metadata_conv`, `id3v2_2_metadata_conv`,
  /// `ff_id3v2_4_metadata_conv`, 48–91) — and keeps two values under one
  /// key, or one where they are equal (`ff_metadata_conv`,
  /// `libavformat/metadata.c` 52), and in a chapter the last
  /// (`ff_id3v2_parse_chapters`'s `av_dict_copy`, `id3v2.c` 1243); and in
  /// the tag it makes a version 2.3 year, day and time one `date`
  /// (`merge_date`, `id3v2.c` 566–598), dropping a frame of a key it took
  /// another of and the `date` it writes over. So two `TXXX` of descriptions alike but for case, a
  /// `TXXX` of a key FFmpeg gives a frame — `artist` beside a `TPE1`,
  /// `TIT2` beside a `TIT2` — or `TDRC` beside `TDRL` reach FFmpeg as one
  /// value, or as two under one key, which FFprobe prints twice and a
  /// reader of one value a key — `av_dict_get`, a JSON reader of
  /// FFprobe's output — takes one of. The year, day and time `merge_date`
  /// makes the date of are the format's date (ID3v2.3 §4.2.1), and not
  /// reported. mutagen reads each frame as its own. The first such frame,
  /// of the tag's and then each chapter's.
  Id3v2KeyShared {
    /// The later frame.
    at: Place,
    /// The earlier frame, whose key it is read under.
    first: Place,
  },
  /// A text frame's name, to FFmpeg: one it presents under a key that is
  /// another frame's, so that a reader of its API finds a frame nobody
  /// wrote. A `TXXX` it files under its description, and then renames as
  /// it renames the frame of that name, case ignored (`ff_metadata_conv`,
  /// `libavformat/metadata.c` 26–55 in FFmpeg 9.0.1): described `TIT2`, as
  /// `title`; described `TCMP`, as `compilation` — which FFmpeg's own
  /// muxer writes so, of a `TCMP` key — and in the tag, not a chapter,
  /// described by version 2.2's `TT2` as well. In the tag a `TXXX`
  /// described `TYER` (or `TYE`), of four digits, it makes its `date` of,
  /// and one described `TDAT` or `TIME` beside it a part of that date
  /// (`merge_date`, `libavformat/id3v2.c` 566–598). And the release time,
  /// `TDRL`, it presents as `date`, as it does the recording time, `TDRC`
  /// (48–91). Every other text frame's key is its identifier, or the name
  /// FFmpeg gives that identifier alone, and every other `TXXX`'s is its
  /// description. libmpg123 hands the identifier and the description over
  /// as written. The first such frame, of the tag's and then each
  /// chapter's.
  Id3v2KeyRenamed {
    /// The frame.
    at: Place,
  },
  /// A chapter, to FFmpeg: one of a version 2.4 tag holding a text frame
  /// after which FFmpeg's reader loses its place (`read_chapter`,
  /// `libavformat/id3v2.c` 731–747 in FFmpeg 9.0.1).
  ///
  /// - One of 128 bytes or more. Its size is written as every version 2.4
  ///   frame's is, in 28 synchsafe bits, and FFmpeg takes a chapter's
  ///   frame's size for 32 plain bits, which from 128 on is more than the
  ///   frame. 43 Chinese characters are 129 bytes of UTF-8.
  /// - A list before another frame of the chapter. FFmpeg reads the list's
  ///   first value, and the next frame from where the second begins; in the
  ///   tag it goes to where the next frame is. A list that is the chapter's
  ///   last frame leads nothing astray ([`Self::Id3v2ValuesUnread`]).
  ///
  /// Where what it then reads runs past the chapter, FFmpeg drops the
  /// chapter whole, its title and its times with it; where not, it hands
  /// it over with other frames. What it would have made of the chapter's
  /// frames no other line says. mutagen reads the chapter right, and a
  /// version 2.3 tag's frame sizes are plain, and it holds no list. The
  /// first such frame.
  Id3v2ChapterMisread {
    /// The frame.
    at: Place,
  },
  /// A chapter, to FFmpeg: one of no title, which FFmpeg presents titled
  /// with its element identifier — `ch0` for the first chapter. It titles
  /// each chapter so before it reads the chapter's frames
  /// (`avpriv_new_chapter`, `libavformat/id3v2.c` 1238 in FFmpeg 9.0.1),
  /// and a frame it files under `title` replaces it (`av_dict_copy`,
  /// 1243): a `TIT2` of a first value, a `TXXX` of the description `title`
  /// or `TIT2`, case aside. The identifier is the writer's
  /// ([`Id3v2`](crate::Id3v2)'s chapters), and no title the caller gave;
  /// mutagen reads none. The first such chapter of those FFmpeg reads
  /// right: none of a version 2.3 tag it misreads
  /// ([`Self::Id3v2Unsynchronised`]), as unsynchronisation puts zeros into
  /// every chapter's offsets, eight bytes of `0xFF`. FFmpeg reads the
  /// chapter the first zero falls in short by them, and what follows from
  /// the wrong place: it presents that chapter at its times, titled with
  /// its element identifier unless a title frame lies whole before the
  /// cut, or drops it — a misread, which that line names. Nor one whose
  /// frame it misreads ([`Self::Id3v2ChapterMisread`]).
  Id3v2ChapterUntitled {
    /// The chapter.
    chapter: usize,
  },
  /// A string, to mpg123: of a version 2.3 tag it reads, a text frame's
  /// value or a `TXXX`'s description, or a picture's description, that
  /// opens with U+FEFF or U+FFFE. Version 2.3 holds ISO-8859-1, which has
  /// neither, and UTF-16 behind a byte order mark, so it is written as
  /// the format has it — the writer's mark, `FF FE`, then the character,
  /// `FF FE` or `FE FF` — and there is no other way to write it.
  /// libmpg123 takes each such pair a string opens with for a byte order
  /// mark, the last setting the byte order (`check_bom`,
  /// `src/libmpg123/id3.c` 1508–1529 in mpg123 1.34.1): it hands an
  /// application the string without the character, and after U+FFFE the
  /// rest read with its bytes swapped — `愀戀挀` of U+FFFE `abc` — and
  /// judges a replay gain by what it hands over
  /// ([`Self::ReplayGainOverridden`]): it applies the gain of a `TXXX`
  /// described U+FEFF then `REPLAYGAIN_TRACK_GAIN`, and takes no peak of
  /// one whose value is U+FEFF alone. It files a `TXXX` and a picture
  /// under the description it hands over, too, and keeps one of each
  /// description — of a picture, of each type — the later in the
  /// earlier's place (`add_id3_text`, `add_id3_picture`, 225–295): one
  /// of a description `Stimmung` and one of U+FEFF then `Stimmung` it
  /// hands over as one, the later of the two. FFmpeg reads one byte order
  /// mark, and the character after it as written; version 2.4's UTF-8
  /// libmpg123 hands over as written; it reads no chapter. The first such
  /// frame — the marked one, where it takes another's place or gives way
  /// to one: of the text frames, then of the pictures, which libmpg123
  /// hands an application that asks for them (`MPG123_PICTURE`).
  Id3v2ByteOrderMark {
    /// The frame.
    at: Place,
  },
  /// A text frame's empty values, to mpg123, written as the format has
  /// them.
  ///
  /// - Of a version 2.4 tag, a list — a text frame's values, or a
  ///   `TXXX`'s — that opens with an empty value and holds a byte after
  ///   it, its values parted by zeros. libmpg123 drops the zeros a
  ///   string's bytes open with while more than one is left
  ///   (`INT123_id3_to_utf8`, `src/libmpg123/id3.c` 399–405 in mpg123
  ///   1.34.1), so hands over the list without the empty values it opens
  ///   with: `second` of the list of an empty value and `second`, and one
  ///   empty value of three. FFmpeg reads a list's first value alone,
  ///   which its own lines name ([`Self::Id3v2EmptyText`],
  ///   [`Self::Id3v2ValuesUnread`]); version 2.3 holds no list.
  /// - A `TXXX` of one empty value, of version 2.4's UTF-8 or 2.3's
  ///   ISO-8859-1, which write it as no byte: the frame ends at its
  ///   description's terminator — no terminator follows a frame's last
  ///   string, as one after it would make version 2.4's value a list of
  ///   two. libmpg123 finds no value after the description (`next_text`,
  ///   418–451, of a string that ends where the frame does) and hands
  ///   over no `TXXX` of it, its description with it (`process_extra`,
  ///   723–729). Version 2.3's UTF-16 writes the value's byte order mark,
  ///   and libmpg123 hands the empty value over; of a text frame other
  ///   than a `TXXX` it hands one over too. FFmpeg reads the `TXXX` as
  ///   written.
  ///
  /// The first such frame of the tag's: libmpg123 reads no chapter
  /// ([`Self::Id3v2ChaptersUnread`]).
  Id3v2EmptyValuesDropped {
    /// The frame.
    at: Place,
  },
  /// The chapters, to mpg123: written — each `CHAP` frame, its times and
  /// its frames, and the `CTOC` frame — and handed over by none of
  /// libmpg123's API, whose ID3v2 structure has no place for a chapter
  /// (`mpg123_id3v2`, `mpg123.h` in mpg123 1.34.1): an application would
  /// read them from the tag's bytes with a parser of its own. FFmpeg
  /// reads them ([`Self::Id3v2ChapterMisread`] and
  /// [`Self::Id3v2ChapterUntitled`] aside). Reported of a tag of
  /// chapters libmpg123 reads; a tag it skips whole is
  /// [`Self::Id3v2Skipped`].
  Id3v2ChaptersUnread,
  /// A picture's description, to FFmpeg: one that ends in a space, which
  /// FFmpeg drops the spaces of before it presents the description as
  /// the attached picture's `title` (`rstrip_spaces`, `read_apic`,
  /// `libavformat/id3v2.c` 605–610, 689 in FFmpeg 9.0.1) — `Cover` of
  /// `Cover  `, and of a description of spaces alone no `title` at all
  /// (`ff_id3v2_parse_apic`, 1216). libmpg123 hands the description over
  /// as written. Of an empty description FFmpeg presents no `title`, the
  /// way its API states an empty one, and that is not reported. The first
  /// such picture.
  Id3v2DescriptionTrimmed {
    /// The picture.
    picture: usize,
  },
  /// The ID3v1 tag the options held: a layer I or II stream is frames
  /// alone.
  Id3v1,
  /// An ID3v1 field longer than its place, written cut.
  Id3v1Cut {
    /// The field.
    field: Id3v1Field,
  },
  /// An ID3v1 field holding a character ISO-8859-1 has none for, written
  /// as `?`.
  Id3v1Respelled {
    /// The field.
    field: Id3v1Field,
  },
  /// An ID3v1 field, to FFmpeg: written in ISO-8859-1 as the format has
  /// it, and read otherwise. FFmpeg copies a field's bytes into its UTF-8
  /// metadata as they are, so a character past ASCII reads as a byte that
  /// is no UTF-8 — `D�j� vu` for `Déjà vu` — and it drops the spaces a
  /// field ends with, and a field of spaces alone (`get_string`,
  /// `libavformat/id3v1.c` 221–248 in FFmpeg 9.0.1); and a genre past
  /// the last of its list, 191 ([`id3v1::GENRE_MAX`](crate::id3v1::GENRE_MAX)),
  /// it reads as none (`parse_tag`, 272–274). It reads the ID3v1 tag only
  /// where the ID3v2 tag gives it no text (`mp3_read_header`,
  /// `libavformat/mp3dec.c` 401–402), and only then is this reported.
  /// ExifTool reads the field as written, and libmpg123 hands the tag's
  /// bytes over as they are, beside any ID3v2 tag (`mpg123_id3`).
  Id3v1Misread {
    /// The field.
    field: Id3v1Field,
  },
  /// The ID3v1 tag, to FFmpeg: written, and none of it read, as the
  /// ID3v2 tag gives FFmpeg text. FFmpeg reads the ID3v1 tag only where
  /// the metadata the ID3v2 tag gave it is empty (`mp3_read_header`'s
  /// `av_dict_count`, `libavformat/mp3dec.c` 401–402 in FFmpeg 9.0.1),
  /// so beside a `TPE1` an ID3v1 title is in no key of its metadata.
  /// Reported where the ID3v1 tag holds anything FFmpeg would have read
  /// of it (`parse_tag`, `libavformat/id3v1.c` 256–277): a field of a
  /// byte other than a space before its first zero, a track number, or a
  /// genre within its list. libmpg123 hands the ID3v1 tag over beside any
  /// ID3v2 tag (`mpg123_id3`).
  Id3v1Unread,
}

impl fmt::Display for Uncarried {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::FrameCount => f.write_str(
        "the count of frames and bytes: a reader that opens the file estimates its duration",
      ),
      Self::SeekTable => f.write_str("the table of contents"),
      Self::AudioChecksum => f.write_str("the music length and CRC"),
      Self::Encoder => f.write_str("the encoder's short version string"),
      Self::BitRateKind { read } => write!(
        f,
        "the kind of bit rate, to mpg123: read as {read}, which was not stated, or which the \
         frames are not"
      ),
      Self::Gapless { delay, padding } => {
        write!(
          f,
          "the encoder delay of {delay} samples and padding of {padding}"
        )
      }
      Self::GaplessUnheeded { delay, padding } => {
        write!(
          f,
          "the encoder delay of {delay} samples and padding of {padding}, to FFmpeg and \
           symphonia: written, and taken only beside an encoder string that opens with LAME, \
           Lavf or Lavc"
        )
      }
      Self::FrameCountUnheeded { bytes } => write!(
        f,
        "the count of frames, and the padding with it, to FFmpeg: written, and dropped, as the \
         ID3v1 tag after a stream of {bytes} bytes makes the file a concatenated one to FFmpeg"
      ),
      Self::DecoderDelayTrimmed { reader } => write!(
        f,
        "the first 529 samples, to {reader}: it drops them as the decoder's own delay, as the \
         Xing frame gives it no delay and padding to trim by"
      ),
      Self::GaplessPastStream {
        delay,
        padding,
        samples,
      } => write!(
        f,
        "the encoder delay of {delay} samples and padding of {padding}, past the {samples} \
         samples of the stream"
      ),
      Self::PaddingBelowDecoderDelay { padding } => write!(
        f,
        "the last samples of the audio: a padding of {padding} samples, below the decoder's \
         delay of 529, leaves them undecoded"
      ),
      Self::ReplayGain => f.write_str("the replay gain"),
      Self::ReplayGainUnheeded => f.write_str(
        "the replay gain, to mpg123: written, beside no encoder string or with no originator",
      ),
      Self::ReplayGainRaised => f.write_str(
        "the replay gain, to mpg123: automatic, beside a LAME before 3.95, and applied 6 dB \
         louder",
      ),
      Self::ReplayGainOverridden { reader } => write!(
        f,
        "the replay gain, to {reader}: beside the ID3v2 tag's REPLAYGAIN_ TXXX, which it takes \
         in its place"
      ),
      Self::ReplayGainPeakUnread { reader } => {
        write!(
          f,
          "the replay gain's peak, to {reader}: written, and not read"
        )
      }
      Self::ReplayGainCut { track, album } => write!(
        f,
        "the replay gain's hundred-thousandths of a decibel past its tenth: {track} of the \
         track's, {album} of the album's, written cut toward zero"
      ),
      Self::LowProbeScore { chained } => write!(
        f,
        "the file, to FFmpeg's probe: {chained} frames chained from where the audio starts, \
         each read whole, fewer than the seven within 1 MiB it is sure of MPEG audio by, so that \
         FFmpeg may take it for another format"
      ),
      Self::ShortStream { frames } => write!(
        f,
        "the stream, to FFmpeg: {frames} frames, ending before two consecutive frames alike, \
         and opened as no stream"
      ),
      Self::FramesSkipped { frames } => write!(
        f,
        "the first {frames} frames, to FFmpeg: before the first two consecutive frames alike in \
         channel mode, copyright, original and emphasis, and skipped as junk"
      ),
      Self::FreeFormat => {
        f.write_str("the stream, to FFmpeg and symphonia: free format, which neither decodes")
      }
      Self::Unsynced => f.write_str(
        "the stream, to mpg123: of frames it finds no spacing of from its first, and decodes \
         none or a part of",
      ),
      Self::ReservoirCut { bytes } => write!(
        f,
        "the audio the first frames take from before the stream: the {bytes} bytes before it, \
         which they are decoded without"
      ),
      Self::CutHistory { samples } => write!(
        f,
        "the audio before the cut: the first {samples} samples of the sound are decoded without \
         it, and are not the source's"
      ),
      Self::JoinTrim { samples } => write!(
        f,
        "the padding and delay at the joins: {samples} samples, played between the pieces' sounds"
      ),
      Self::JoinHistory { samples } => write!(
        f,
        "the audio before the pieces joined on: {samples} samples of the sound after the joins \
         are decoded without it, and are not the source's"
      ),
      Self::AverageBitRate { stated } => write!(
        f,
        "the average bit rate of {stated} bits a second, to mpg123: written as {} kbit/s, the \
         whole kbit/s to 255 LAME's field holds",
        crate::xing::average_field(*stated)
      ),
      Self::Id3v2 => f.write_str("the ID3v2 tag"),
      Self::Id3v2Unsynchronised => f.write_str(
        "the ID3v2 tag, to FFmpeg: written as version 2.3 has it, with the zeros of \
         unsynchronisation in it, which FFmpeg's reader misreads",
      ),
      Self::Id3v2Skipped => f.write_str(
        "the ID3v2 tag, to mpg123: of version 2.3 and unsynchronised, which mpg123 skips whole",
      ),
      Self::Id3v2EmptyText { at } => write!(
        f,
        "{at} of the ID3v2 tag, to FFmpeg and mutagen: its first value is empty, and read as \
         no frame"
      ),
      Self::Id3v2ValuesUnread { at } => write!(
        f,
        "the values after the first of {at} of the ID3v2 tag, to FFmpeg, which reads the first"
      ),
      Self::Id3v2GenreRenamed { at } => write!(
        f,
        "the genre of {at} of the ID3v2 tag, to FFmpeg: a number, or opening with one, which \
         FFmpeg reads as ID3v1's genre of that index — and may, of a number past C's int"
      ),
      Self::Id3v2KeyShared { at, first } => write!(
        f,
        "{at} of the ID3v2 tag, to FFmpeg: read under the key of {first}, one of their values \
         kept, or both under one key"
      ),
      Self::Id3v2KeyRenamed { at } => write!(
        f,
        "the name of {at} of the ID3v2 tag, to FFmpeg, which presents it under the key of \
         another frame"
      ),
      Self::Id3v2ChapterMisread { at } => write!(
        f,
        "{at} of the ID3v2 tag, to FFmpeg: 128 bytes or more, its synchsafe size read as \
         plain, or a list before another frame, and the chapter dropped or misread"
      ),
      Self::Id3v2ChapterUntitled { chapter } => write!(
        f,
        "chapter {chapter} of the ID3v2 tag, to FFmpeg: of no title, and titled with its \
         element identifier, ch{chapter}"
      ),
      Self::Id3v2ByteOrderMark { at } => write!(
        f,
        "{at} of the ID3v2 tag, to mpg123: a string opening with U+FEFF or U+FFFE, which it \
         takes for a byte order mark"
      ),
      Self::Id3v2EmptyValuesDropped { at } => write!(
        f,
        "the empty values {at} of the ID3v2 tag opens with, to mpg123, which drops them — \
         of a TXXX of one, the frame"
      ),
      Self::Id3v2ChaptersUnread => f.write_str(
        "the chapters of the ID3v2 tag, to mpg123: written, and handed over by none of its API",
      ),
      Self::Id3v2DescriptionTrimmed { picture } => write!(
        f,
        "the description of picture {picture} of the ID3v2 tag, to FFmpeg: ending in a space, \
         which it drops"
      ),
      Self::AudioReadAsId3v1 => f.write_str(
        "the end of the audio, to FFmpeg and mpg123: the file's last 128 bytes open with TAG, \
         and are read as an ID3v1 tag",
      ),
      Self::Id3v1 => f.write_str("the ID3v1 tag"),
      Self::Id3v1Cut { field } => write!(f, "the end of the ID3v1 {field}"),
      Self::Id3v1Respelled { field } => {
        write!(f, "the ID3v1 {field}'s characters outside ISO-8859-1")
      }
      Self::Id3v1Misread {
        field: Id3v1Field::Genre,
      } => f.write_str("the ID3v1 genre, to FFmpeg: past the 191 of its list, read as none"),
      Self::Id3v1Misread { field } => write!(
        f,
        "the ID3v1 {field}, to FFmpeg: its characters past ASCII, or the spaces it ends with"
      ),
      Self::Id3v1Unread => f.write_str(
        "the ID3v1 tag, to FFmpeg: written, and none of it read, as the ID3v2 tag gives it text",
      ),
    }
  }
}

/// What the stream could not carry: what is known at open, and what
/// `finish` learns ([`Writer::report`](crate::Writer::report),
/// [`Finished::report`](crate::Finished::report)).
///
/// Empty when the stream holds everything the options and the caller
/// stated. It is of a fixed size — every line it can hold is one of a
/// closed set — so it allocates nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Report {
  lines: [Uncarried; Self::LINES],
  len: usize,
}

impl Report {
  /// The most lines a report holds, which is every line there is, each
  /// once: the Xing frame's three and the encoder not carried, the kind of
  /// bit rate read otherwise; the gapless fields not carried, not heeded
  /// and past the stream, the padding below the decoder's delay, the
  /// decoder's delay dropped by each of the two readers, the count not
  /// heeded, the replay gain not carried, not heeded and raised, overridden
  /// and its peak unread to each of the two readers, and cut; the probe's
  /// low score, the short stream, the frames skipped, free format,
  /// unsynced, the bit reservoir cut, the cut's history, the joins' trim
  /// and history, the average bit rate cut, and the audio's end read as an
  /// ID3v1 tag — thirty-one; the ID3v2 tag not carried, misread, skipped, its
  /// empty text, its list, its genre, its shared key, its misread chapter,
  /// its untitled one, its string opening with a byte order mark's
  /// character, its list's empty values dropped, its chapters unread, its
  /// renamed key and its description trimmed — fourteen; the ID3v1 tag, each of ID3v1's five fields cut and
  /// respelled, each of its six misread, and the tag unread — eighteen.
  /// A line of the ID3v2 tag's frames names the first frame of its kind
  /// alone, and the replay gain's cut is made once, so each is held
  /// once. No stream has them all at once: some exclude others.
  const LINES: usize = 63;

  /// A report of nothing.
  pub(crate) const fn new() -> Self {
    Self {
      lines: [Uncarried::FrameCount; Self::LINES],
      len: 0,
    }
  }

  /// One more line; a line already there is not repeated.
  pub(crate) fn push(&mut self, line: Uncarried) {
    if self.uncarried().contains(&line) {
      return;
    }
    // Every line is one of the closed set counted in `LINES`, each held
    // once, so there is room; a line past it would be dropped rather than
    // panic.
    if let Some(slot) = self.lines.get_mut(self.len) {
      *slot = line;
      self.len += 1;
    }
  }

  /// Each thing not carried, in the order learned: what was known at open
  /// first — the Xing frame's fields, then the tags — then what the frames
  /// showed, then what `finish` learned.
  pub fn uncarried(&self) -> &[Uncarried] {
    &self.lines[..self.len]
  }

  /// Whether everything was carried.
  pub const fn is_empty(&self) -> bool {
    self.len == 0
  }

  /// The most lines one call of `step` adds to a report, so that a caller
  /// that copies the lines each call adds, as it adds them, can hold room
  /// for them and keep no count of its own. **Every frame taken may add a
  /// line**, not the first alone, and `finish` adds its lines whether or
  /// not the sink then takes the stream's end.
  ///
  /// - **Opening**, 34: of a stream with no Xing frame, the Xing frame's
  ///   three, the encoder and the kind of bit rate; of the ID3v2 tag,
  ///   unsynchronisation's two and its frames' eleven; of the ID3v1 tag,
  ///   each of its five fields cut and respelled, and each of its six
  ///   misread, or else the tag unread.
  /// - **A frame**, 6: of the stream's first, the Xing frame's three, where
  ///   a free format frame too short or too long for one leaves it out,
  ///   free format, the bit reservoir cut, and unsynced; of a later one,
  ///   unsynced — of the second, or a later layer I frame.
  /// - **Finishing**, 20: of a stream with a Xing frame, the delay and
  ///   padding past the stream or else the padding below the decoder's
  ///   delay, the kind of bit rate, the average bit rate, unsynced, the
  ///   count unheeded or else the audio's end read as an ID3v1 tag, the
  ///   delay and padding unheeded, the replay gain's seven — unheeded,
  ///   raised, overridden to each reader, its peak unread by each, and cut —
  ///   the probe's low score, the frames skipped or else the short stream,
  ///   the decoder's delay dropped by each reader, and the cut's history and
  ///   the joins' trim and history; of a stream without, eleven at most.
  ///
  /// A line is held once, so a call adds no more than the lines it has;
  /// some exclude others, and a stream need not reach these.
  pub const fn most_added(step: Step) -> usize {
    match step {
      Step::Open => 34,
      Step::Frame => 6,
      Step::Finish => 20,
    }
  }
}

/// One of a writer's three steps, each of which adds lines to its report
/// ([`Report::most_added`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Step {
  /// Opening a stream ([`Writer::open`](crate::Writer::open)).
  Open,
  /// Taking a frame ([`Writer::frame`](crate::Writer::frame)).
  Frame,
  /// Finishing the stream ([`Writer::finish`](crate::Writer::finish)).
  Finish,
}

impl Default for Report {
  fn default() -> Self {
    Self::new()
  }
}

impl fmt::Debug for Report {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.debug_list().entries(self.uncarried()).finish()
  }
}
