# UNRELEASED

- The writer: `Writer`, a Sans-I/O core that takes coded MP1, MP2 and MP3 frames and answers the bytes to write, and `mpegoat::io::SinkWriter`, the adapter over `std::io::Write`.
- The Xing/Info + LAME frame for MP3: reserved before the first frame and patched once at the end, with the frame and byte counts, the table of contents, the encoder delay and padding, the replay gain, and the CRC-16 of the audio.
- ID3v2.3 and ID3v2.4 tags (text frames, `APIC`, `CHAP` and `CTOC`, both unsynchronisation schemes) and ID3v1 tags.
- The report: what a stream could not carry — a Xing frame into a sink that cannot seek, tags on a layer I or II stream, an ID3v1 field cut or respelled — by name; and what it carries where readers are known not to take it: a delay and padding beside an encoder string FFmpeg and symphonia do not heed them under (`Uncarried::GaplessUnheeded`), an ID3v2.3 tag unsynchronisation put a zero into a frame of, which FFmpeg misreads (`Uncarried::Id3v2Unsynchronised`); a stream so short that FFmpeg takes the ID3v1 tag after it for a concatenated file's, and drops the count of frames (`Uncarried::FrameCountUnheeded`).
- A replay gain's originator (`Originator`), "determined automatically" unless set otherwise: a gain with none is one mpg123 does not apply.
- `SinkWriter::finish` answers a fault where the sink did not take the patch at its place: a file opened to append.
- CRC-16/ARC by slicing by eight, on every target; no `unsafe` in the crate (`#![forbid(unsafe_code)]`).
