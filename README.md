<div align="center">
<h1>mpegoat</h1>
</div>
<div align="center">

A pure-Rust writer for MPEG audio elementary streams (MP1, MP2 and MP3), with the Xing/LAME frame and ID3 tags.

[<img alt="github" src="https://img.shields.io/badge/github-findit--studio/mpegoat-8da0cb?style=for-the-badge&logo=Github" height="22">][Github-url]
<img alt="LoC" src="https://img.shields.io/endpoint?url=https%3A%2F%2Fgist.githubusercontent.com%2Fal8n%2F327b2a8aef9003246e45c6e47fe63937%2Fraw%2Fmpegoat" height="22">
[<img alt="Build" src="https://img.shields.io/github/actions/workflow/status/findit-studio/mpegoat/ci.yml?logo=Github-Actions&style=for-the-badge" height="22">][CI-url]
[<img alt="codecov" src="https://img.shields.io/codecov/c/gh/findit-studio/mpegoat?style=for-the-badge&token=6R3QFWRWHL&logo=codecov" height="22">][codecov-url]

[<img alt="docs.rs" src="https://img.shields.io/badge/docs.rs-mpegoat-66c2a5?style=for-the-badge&labelColor=555555&logo=data:image/svg+xml;base64,PHN2ZyByb2xlPSJpbWciIHhtbG5zPSJodHRwOi8vd3d3LnczLm9yZy8yMDAwL3N2ZyIgdmlld0JveD0iMCAwIDUxMiA1MTIiPjxwYXRoIGZpbGw9IiNmNWY1ZjUiIGQ9Ik00ODguNiAyNTAuMkwzOTIgMjE0VjEwNS41YzAtMTUtOS4zLTI4LjQtMjMuNC0zMy43bC0xMDAtMzcuNWMtOC4xLTMuMS0xNy4xLTMuMS0yNS4zIDBsLTEwMCAzNy41Yy0xNC4xIDUuMy0yMy40IDE4LjctMjMuNCAzMy43VjIxNGwtOTYuNiAzNi4yQzkuMyAyNTUuNSAwIDI2OC45IDAgMjgzLjlWMzk0YzAgMTMuNiA3LjcgMjYuMSAxOS45IDMyLjJsMTAwIDUwYzEwLjEgNS4xIDIyLjEgNS4xIDMyLjIgMGwxMDMuOS01MiAxMDMuOSA1MmMxMC4xIDUuMSAyMi4xIDUuMSAzMi4yIDBsMTAwLTUwYzEyLjItNi4xIDE5LjktMTguNiAxOS45LTMyLjJWMjgzLjljMC0xNS05LjMtMjguNC0yMy40LTMzLjd6TTM1OCAyMTQuOGwtODUgMzEuOXYtNjguMmw4NS0zN3Y3My4zek0xNTQgMTA0LjFsMTAyLTM4LjIgMTAyIDM4LjJ2LjZsLTEwMiA0MS40LTEwMi00MS40di0uNnptODQgMjkxLjFsLTg1IDQyLjV2LTc5LjFsODUtMzguOHY3NS40em0wLTExMmwtMTAyIDQxLjQtMTAyLTQxLjR2LS42bDEwMi0zOC4yIDEwMiAzOC4ydi42em0yNDAgMTEybC04NSA0Mi41di03OS4xbDg1LTM4Ljh2NzUuNHptMC0xMTJsLTEwMiA0MS40LTEwMi00MS40di0uNmwxMDItMzguMiAxMDIgMzguMnYuNnoiPjwvcGF0aD48L3N2Zz4K" height="20">][doc-url]
[<img alt="crates.io" src="https://img.shields.io/crates/v/mpegoat?style=for-the-badge&logo=data:image/svg+xml;base64,PD94bWwgdmVyc2lvbj0iMS4wIiBlbmNvZGluZz0iaXNvLTg4NTktMSI/Pg0KPCEtLSBHZW5lcmF0b3I6IEFkb2JlIElsbHVzdHJhdG9yIDE5LjAuMCwgU1ZHIEV4cG9ydCBQbHVnLUluIC4gU1ZHIFZlcnNpb246IDYuMDAgQnVpbGQgMCkgIC0tPg0KPHN2ZyB2ZXJzaW9uPSIxLjEiIGlkPSJMYXllcl8xIiB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHhtbG5zOnhsaW5rPSJodHRwOi8vd3d3LnczLm9yZy8xOTk5L3hsaW5rIiB4PSIwcHgiIHk9IjBweCINCgkgdmlld0JveD0iMCAwIDUxMiA1MTIiIHhtbDpzcGFjZT0icHJlc2VydmUiPg0KPGc+DQoJPGc+DQoJCTxwYXRoIGQ9Ik0yNTYsMEwzMS41MjgsMTEyLjIzNnYyODcuNTI4TDI1Niw1MTJsMjI0LjQ3Mi0xMTIuMjM2VjExMi4yMzZMMjU2LDB6IE0yMzQuMjc3LDQ1Mi41NjRMNzQuOTc0LDM3Mi45MTNWMTYwLjgxDQoJCQlsMTU5LjMwMyw3OS42NTFWNDUyLjU2NHogTTEwMS44MjYsMTI1LjY2MkwyNTYsNDguNTc2bDE1NC4xNzQsNzcuMDg3TDI1NiwyMDIuNzQ5TDEwMS44MjYsMTI1LjY2MnogTTQzNy4wMjYsMzcyLjkxMw0KCQkJbC0xNTkuMzAzLDc5LjY1MVYyNDAuNDYxbDE1OS4zMDMtNzkuNjUxVjM3Mi45MTN6IiBmaWxsPSIjRkZGIi8+DQoJPC9nPg0KPC9nPg0KPGc+DQo8L2c+DQo8Zz4NCjwvZz4NCjxnPg0KPC9nPg0KPGc+DQo8L2c+DQo8Zz4NCjwvZz4NCjxnPg0KPC9nPg0KPGc+DQo8L2c+DQo8Zz4NCjwvZz4NCjxnPg0KPC9nPg0KPGc+DQo8L2c+DQo8Zz4NCjwvZz4NCjxnPg0KPC9nPg0KPGc+DQo8L2c+DQo8Zz4NCjwvZz4NCjxnPg0KPC9nPg0KPC9zdmc+DQo=" height="22">][crates-url]
[<img alt="crates.io" src="https://img.shields.io/crates/d/mpegoat?color=critical&logo=data:image/svg+xml;base64,PD94bWwgdmVyc2lvbj0iMS4wIiBzdGFuZGFsb25lPSJubyI/PjwhRE9DVFlQRSBzdmcgUFVCTElDICItLy9XM0MvL0RURCBTVkcgMS4xLy9FTiIgImh0dHA6Ly93d3cudzMub3JnL0dyYXBoaWNzL1NWRy8xLjEvRFREL3N2ZzExLmR0ZCI+PHN2ZyB0PSIxNjQ1MTE3MzMyOTU5IiBjbGFzcz0iaWNvbiIgdmlld0JveD0iMCAwIDEwMjQgMTAyNCIgdmVyc2lvbj0iMS4xIiB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHAtaWQ9IjM0MjEiIGRhdGEtc3BtLWFuY2hvci1pZD0iYTMxM3guNzc4MTA2OS4wLmkzIiB3aWR0aD0iNDgiIGhlaWdodD0iNDgiIHhtbG5zOnhsaW5rPSJodHRwOi8vd3d3LnczLm9yZy8xOTk5L3hsaW5rIj48ZGVmcz48c3R5bGUgdHlwZT0idGV4dC9jc3MiPjwvc3R5bGU+PC9kZWZzPjxwYXRoIGQ9Ik00NjkuMzEyIDU3MC4yNHYtMjU2aDg1LjM3NnYyNTZoMTI4TDUxMiA3NTYuMjg4IDM0MS4zMTIgNTcwLjI0aDEyOHpNMTAyNCA2NDAuMTI4QzEwMjQgNzgyLjkxMiA5MTkuODcyIDg5NiA3ODcuNjQ4IDg5NmgtNTEyQzEyMy45MDQgODk2IDAgNzYxLjYgMCA1OTcuNTA0IDAgNDUxLjk2OCA5NC42NTYgMzMxLjUyIDIyNi40MzIgMzAyLjk3NiAyODQuMTYgMTk1LjQ1NiAzOTEuODA4IDEyOCA1MTIgMTI4YzE1Mi4zMiAwIDI4Mi4xMTIgMTA4LjQxNiAzMjMuMzkyIDI2MS4xMkM5NDEuODg4IDQxMy40NCAxMDI0IDUxOS4wNCAxMDI0IDY0MC4xOTJ6IG0tMjU5LjItMjA1LjMxMmMtMjQuNDQ4LTEyOS4wMjQtMTI4Ljg5Ni0yMjIuNzItMjUyLjgtMjIyLjcyLTk3LjI4IDAtMTgzLjA0IDU3LjM0NC0yMjQuNjQgMTQ3LjQ1NmwtOS4yOCAyMC4yMjQtMjAuOTI4IDIuOTQ0Yy0xMDMuMzYgMTQuNC0xNzguMzY4IDEwNC4zMi0xNzguMzY4IDIxNC43MiAwIDExNy45NTIgODguODMyIDIxNC40IDE5Ni45MjggMjE0LjRoNTEyYzg4LjMyIDAgMTU3LjUwNC03NS4xMzYgMTU3LjUwNC0xNzEuNzEyIDAtODguMDY0LTY1LjkyLTE2NC45MjgtMTQ0Ljk2LTE3MS43NzZsLTI5LjUwNC0yLjU2LTUuODg4LTMwLjk3NnoiIGZpbGw9IiNmZmZmZmYiIHAtaWQ9IjM0MjIiIGRhdGEtc3BtLWFuY2hvci1pZD0iYTMxM3guNzc4MTA2OS4wLmkwIiBjbGFzcz0iIj48L3BhdGg+PC9zdmc+&style=for-the-badge" height="22">][crates-url]
<img alt="license" src="https://img.shields.io/badge/License-Apache%202.0/MIT-blue.svg?style=for-the-badge&fontColor=white&logoColor=f5c076&logo=data:image/svg+xml;base64,PCFET0NUWVBFIHN2ZyBQVUJMSUMgIi0vL1czQy8vRFREIFNWRyAxLjEvL0VOIiAiaHR0cDovL3d3dy53My5vcmcvR3JhcGhpY3MvU1ZHLzEuMS9EVEQvc3ZnMTEuZHRkIj4KDTwhLS0gVXBsb2FkZWQgdG86IFNWRyBSZXBvLCB3d3cuc3ZncmVwby5jb20sIFRyYW5zZm9ybWVkIGJ5OiBTVkcgUmVwbyBNaXhlciBUb29scyAtLT4KPHN2ZyBmaWxsPSIjZmZmZmZmIiBoZWlnaHQ9IjgwMHB4IiB3aWR0aD0iODAwcHgiIHZlcnNpb249IjEuMSIgaWQ9IkNhcGFfMSIgeG1sbnM9Imh0dHA6Ly93d3cudzMub3JnLzIwMDAvc3ZnIiB4bWxuczp4bGluaz0iaHR0cDovL3d3dy53My5vcmcvMTk5OS94bGluayIgdmlld0JveD0iMCAwIDI3Ni43MTUgMjc2LjcxNSIgeG1sOnNwYWNlPSJwcmVzZXJ2ZSIgc3Ryb2tlPSIjZmZmZmZmIj4KDTxnIGlkPSJTVkdSZXBvX2JnQ2FycmllciIgc3Ryb2tlLXdpZHRoPSIwIi8+Cg08ZyBpZD0iU1ZHUmVwb190cmFjZXJDYXJyaWVyIiBzdHJva2UtbGluZWNhcD0icm91bmQiIHN0cm9rZS1saW5lam9pbj0icm91bmQiLz4KDTxnIGlkPSJTVkdSZXBvX2ljb25DYXJyaWVyIj4gPGc+IDxwYXRoIGQ9Ik0xMzguMzU3LDBDNjIuMDY2LDAsMCw2Mi4wNjYsMCwxMzguMzU3czYyLjA2NiwxMzguMzU3LDEzOC4zNTcsMTM4LjM1N3MxMzguMzU3LTYyLjA2NiwxMzguMzU3LTEzOC4zNTcgUzIxNC42NDgsMCwxMzguMzU3LDB6IE0xMzguMzU3LDI1OC43MTVDNzEuOTkyLDI1OC43MTUsMTgsMjA0LjcyMywxOCwxMzguMzU3UzcxLjk5MiwxOCwxMzguMzU3LDE4IHMxMjAuMzU3LDUzLjk5MiwxMjAuMzU3LDEyMC4zNTdTMjA0LjcyMywyNTguNzE1LDEzOC4zNTcsMjU4LjcxNXoiLz4gPHBhdGggZD0iTTE5NC43OTgsMTYwLjkwM2MtNC4xODgtMi42NzctOS43NTMtMS40NTQtMTIuNDMyLDIuNzMyYy04LjY5NCwxMy41OTMtMjMuNTAzLDIxLjcwOC0zOS42MTQsMjEuNzA4IGMtMjUuOTA4LDAtNDYuOTg1LTIxLjA3OC00Ni45ODUtNDYuOTg2czIxLjA3Ny00Ni45ODYsNDYuOTg1LTQ2Ljk4NmMxNS42MzMsMCwzMC4yLDcuNzQ3LDM4Ljk2OCwyMC43MjMgYzIuNzgyLDQuMTE3LDguMzc1LDUuMjAxLDEyLjQ5NiwyLjQxOGM0LjExOC0yLjc4Miw1LjIwMS04LjM3NywyLjQxOC0xMi40OTZjLTEyLjExOC0xNy45MzctMzIuMjYyLTI4LjY0NS01My44ODItMjguNjQ1IGMtMzUuODMzLDAtNjQuOTg1LDI5LjE1Mi02NC45ODUsNjQuOTg2czI5LjE1Miw2NC45ODYsNjQuOTg1LDY0Ljk4NmMyMi4yODEsMCw0Mi43NTktMTEuMjE4LDU0Ljc3OC0zMC4wMDkgQzIwMC4yMDgsMTY5LjE0NywxOTguOTg1LDE2My41ODIsMTk0Ljc5OCwxNjAuOTAzeiIvPiA8L2c+IDwvZz4KDTwvc3ZnPg==" height="22">

</div>

## Overview

`mpegoat` writes MPEG audio elementary streams: `.mp3`, `.mp2` and `.mp1` files. It is a writer only: it takes the frames an encoder made and lays them out as a stream, with what a reader needs around them.

- **Sans-I/O.** The core does no I/O and allocates nothing. It is handed coded frames, answers bytes for the caller to write, and at the end answers the one patch a finished stream is owed: an offset and the bytes to write there. `mpegoat::io` is a thin adapter over `std::io::Write`, and the only part that needs `std`.
- **Frames as the encoder made them.** A frame is judged — its header, its length, its stream — and handed back as the caller's own slice, never copied. An MPEG-1 layer II frame of a bit rate the standard does not allow its channel mode, and an encoder's own Xing, Info or VBRI frame handed in as the first, are refused by name. Free format frames are carried, held to their first frame's length. A raw MP1 or MP2 stream is frames and nothing else.
- **The Xing/Info + LAME frame.** Reserved before the first MP3 frame and filled in after the last, from a bag of 400 byte counts and a CRC-16 of the audio, so the stream carries its frame count for VBR durations, a table of contents for seeking, and the encoder's delay and padding for gapless playback — with one seek back. Readers take the delay and padding only beside an encoder they know ([below](#what-readers-make-of-it)), so a stream that states them names its encoder, or the report says they are not heeded. A sink that cannot seek gets no Xing frame, and the loss is reported by name.
- **Tags.** ID3v2.3 and ID3v2.4 — text frames and version 2.4's lists of values, pictures (`APIC`), chapters (`CHAP`, `CTOC`) — and ID3v1. Each is held to its version's rules, and what they forbid is refused by name: a newline, a character past UCS-2 in version 2.3, two pictures of one description. Cover art is given at open and written from the caller's own bytes; no audio is ever buffered for it.
- **Constant memory.** A writer is about 9 KiB however long the stream, 3 KiB of it the Xing frame and 2.5 KiB its report, which a free format stream's may take whole. Nothing allocates, so no allocation can fail.
- **Refused by name, reported by name.** What cannot be written is refused with a typed error and nothing written; what can only be written by leaving something out is written, and the report says what was left out — and what was written where readers are known not to take it.

## Example

The core, driven by hand: every byte it answers is written by the caller.

```rust
use mpegoat::{Encoder, FrameId, Gapless, Id3v2, Layer, Options, Picture, TextFrame, Writer};

// A frame as an encoder hands it over: MPEG-1 layer III at 128 kbit/s and
// 44.1 kHz, 417 bytes — here, of silence.
let mut frame = [0u8; 417];
frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);

// The tags, and the cover art, are known at open; and so is the encoder,
// named by its own string — LAME's here, or for libavcodec's libmp3lame
// the `Lavc…` one FFmpeg's muxer writes of it — for readers show it as
// the file's encoder, and take the delay and padding only beside a
// string they know (below).
let cover = [0xFF, 0xD8, 0xFF, 0xE0];
let text = [TextFrame::new(FrameId::TIT2, "A title")];
let pictures = [Picture::new("image/jpeg", &cover)];
let options = Options::new(Layer::III)
  .with_encoder(Encoder::new(b"LAME3.100")?)
  .with_id3v2(Id3v2::new().with_text(&text).with_pictures(&pictures));

let mut file = Vec::new();

// The head: the ID3v2 tag, in runs.
let (mut writer, mut head) = Writer::open(&options)?;
while let Some(run) = head.next() {
  file.extend_from_slice(run);
}
// The frames: before the first, the reserved Xing frame.
for _ in 0..100 {
  let yielded = writer.frame(&frame)?;
  file.extend_from_slice(yielded.reserved());
  file.extend_from_slice(yielded.frame());
}
// The end: the tail, and the one patch — the Xing frame, filled in.
writer.set_gapless(Gapless::new(576, 1105)?);
let finished = writer.finish();
file.extend_from_slice(finished.tail());
if let Some(patch) = finished.patch() {
  let at = patch.offset() as usize;
  file[at..at + patch.bytes().len()].copy_from_slice(patch.bytes());
}

assert_eq!(finished.frames(), 100);
assert_eq!(file.len() as u64, finished.len());
// Nothing the options and the caller stated was left out.
assert!(finished.report().is_empty());
# Ok::<(), Box<dyn core::error::Error>>(())
```

Over a `std::io::Write`, the adapter does the writing — and, over a sink that seeks, the patching:

```rust
# #[cfg(feature = "std")]
# fn main() -> Result<(), Box<dyn std::error::Error>> {
use mpegoat::{Layer, Options, Uncarried, io::SinkWriter};

let mut frame = [0u8; 417];
frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);

// A file, or anything else that is `Write + Seek`.
let file = std::io::Cursor::new(Vec::new());
let mut writer = SinkWriter::open(file, &Options::new(Layer::III))?;
writer.write_frame(&frame)?;
let (file, finished) = writer.finish()?;
assert_eq!(file.into_inner().len() as u64, finished.len());

// A pipe: no Xing frame, and the report says what that leaves out.
let mut writer = SinkWriter::open_unseekable(Vec::new(), &Options::new(Layer::III))?;
writer.write_frame(&frame)?;
let (pipe, finished) = writer.finish()?;
assert_eq!(pipe, frame);
assert_eq!(finished.report().uncarried()[0], Uncarried::FrameCount);
# Ok(())
# }
# #[cfg(not(feature = "std"))]
# fn main() {}
```

## Features

| feature | default | what it adds |
|---|---|---|
| `std` | yes | `mpegoat::io`, the adapter over `std::io::Write`; `std::error::Error` on the error types |
| `alloc` | with `std` | nothing today: the writer does not allocate. Kept as the family's allocating tier |

With neither, the crate is `no_std` and the whole writer is there: `Writer`, the tags, the Xing frame, the report.

The CRC-16 of the audio is summed by slicing by eight, from four kibibytes of tables computed at compile time: the same code on every target. The crate holds no `unsafe` (`#![forbid(unsafe_code)]`).

## Against FFmpeg and LAME

The stream is what FFmpeg's MP3 muxer writes of the same frames, and what LAME writes around its own: the tests compare the files byte for byte — the ID3v2 tags too, their encoding bytes and byte order marks among them — and name each deliberate difference — the Xing tag's CRC follows LAME's rule (FFmpeg's fails its own reader's check on anything but MPEG-1 stereo), a text frame's last string has no terminator (as the format says, and as LAME writes it), a chapter frame's size in an ID3v2.4 tag is synchsafe, a character past U+FFFF in an ID3v2.3 tag is refused (FFmpeg writes UTF-16's surrogate pair, which version 2.3's UCS-2 has no character for), an ID3v1 tag asked for is written though it holds no field (FFmpeg's muxer then writes none), and the Xing frame is signed `Info` only where every frame, the Xing frame among them, is of one bit rate (FFmpeg signs `Info` of a constant bit rate whose Xing frame had to be of a higher rate, and LAME signs by its mode; `Options::with_vbr` signs `Xing` whatever the rates). Each is laid out in the module it belongs to.

## What readers make of it

The bytes are the format's. What a reader does with them is the reader's, and where that is known to be less than what was stated, the writer says so: in the report where it can tell, and here.

- **Gapless playback needs the encoder named.** The delay and padding are in every Xing frame. FFmpeg and symphonia trim by them only where the frame's encoder string opens with `LAME`, `Lavf` or `Lavc`; mpg123 and LAME's decoder only where it names an encoder at all. `Options` names none unless told to, so a delay stated with nothing else is written, FFmpeg decodes the file untrimmed, and `finish` reports the delay as not heeded (`Uncarried::GaplessUnheeded`). Name the encoder that made the frames by its own string: `LAME3.100` for LAME's, and for libavcodec's libmp3lame what FFmpeg's muxer writes of it, the first nine bytes of the stream's `encoder` tag — `Lavc63.1.` from FFmpeg 9.0 (`Encoder::truncated`). `Encoder::LAVF` is FFmpeg's string for a stream it was told no encoder of, and FFprobe shows the string as the file's encoder. Beside a string it knows FFmpeg trims whether or not a delay was stated: with none stated, the decoder's own 529 samples from the start, which it leaves in beside no string.
- **A delay and padding are held to the stream.** More of them than the frames' samples is a duration below zero, which FFprobe states and no reader can trim: they are written as none, and reported (`Uncarried::GaplessPastStream`). A padding below the decoder's own delay of 529 samples leaves the last `529 − padding` samples stated as audio inside the decoder: FFmpeg and mpg123 decode that many fewer, and it is reported (`Uncarried::PaddingBelowDecoderDelay`). A padding of zero states no end, as FFmpeg's muxer writes it of a last packet with no side data. `Gapless::from_skip_samples` refuses a first packet's skip below 529 (`LameRefusal::Skip`), which the tag has no delay for.
- **FFmpeg takes a very short stream before an ID3v1 tag for a concatenated file.** It measures the file from the Xing frame's header to its end, and where that is more than the frame counts by over a sixteenth of the count, it drops the count of frames: it states the duration by the bit rate, and decodes the padding it would have cut off. The tag's 128 bytes are that much of a stream of fewer than 1984 bytes — about an eighth of a second at 128 kbit/s, two seconds at 8 kbit/s — and `finish` reports such a stream (`Uncarried::FrameCountUnheeded`). Without the ID3v1 tag, FFmpeg takes the count.
- **mpg123 applies a replay gain only beside an encoder string, and only one with an originator.** It reads the LAME extension only where the encoder string names an encoder — and `Options` names none unless told to — and takes a gain of no originator for a gain not set. A gain is written as determined automatically, which is how LAME marks its own; `Gain::with_originator` sets another, FFmpeg's none among them. Where mpg123 will not apply a gain written — beside no encoder string, or of no originator, the track's or the album's — `finish` reports it (`Uncarried::ReplayGainUnheeded`). Beside a string it takes for a LAME before 3.95 (`LAME3.90.`), mpg123 applies a gain determined automatically 6 dB louder, as such a LAME wrote it 6 dB low: reported (`Uncarried::ReplayGainRaised`). FFmpeg reads and applies the gain either way.
- **A replay gain in the ID3v2 tag comes first, each reader by its own rule.** FFmpeg takes the first `TXXX` of `REPLAYGAIN_TRACK_GAIN` or `REPLAYGAIN_ALBUM_GAIN`, case aside, whose value it reads a number of — an empty one is 0 dB, one past ±21474.83647 dB none — in place of all the Xing frame's gains and its peak; mpg123 takes a `TXXX` of a gain or a peak of the track or the album, of a value not empty, in place of the Xing frame's gain of that kind — a peak alone too, which leaves that gain at 0 dB. Where a reader takes the tag's in place of a gain written, and only where it reads the tag — mpg123 skips an unsynchronised version 2.3 tag, FFmpeg loses such a tag's frames from its first zero on — `finish` names the reader (`Uncarried::ReplayGainOverridden`). The peak FFmpeg reads only beside a gain, and its `volume` filter keeps the track's gain below clipping by it; mpg123 reads none of the Xing frame's, though it keeps a gain below clipping by a `TXXX` peak: a peak written is reported to each reader that does not read it (`Uncarried::ReplayGainPeakUnread`). FFmpeg holds the peak in hundred-thousandths of full scale (`AVReplayGain`), rounding the field's 2²³ to them, which is its precision and not reported, but for a peak below 42, which it reads as 0, unknown: reported. The field holds a gain in tenths of a decibel to ±51.1 dB; `Gain::from_microbels` refuses one past that before it divides, and writes one finer than a tenth cut toward zero, which `finish` reports (`Uncarried::ReplayGainCut`).
- **FFmpeg here is libavformat.** What the report names of FFmpeg is what libavformat hands an application — the metadata, the chapters, the stream — and the gain its `volume` filter applies (`Reader::Ffmpeg`); FFprobe's printing of the metadata, which writes a noncharacter such as U+FFFE as U+FFFD, is presentation, as the `mpg123` program's display is below.
- **FFmpeg reads some ID3 text otherwise than it is written.** A text frame whose first value is empty it reads as no frame, as mutagen does (`Uncarried::Id3v2EmptyText`); of a version 2.4 list it reads the first value (`Uncarried::Id3v2ValuesUnread`); a genre that opens with a number it is more than — `80s Pop` — it reads as ID3v1's genre of that number, `Folk`, and one of a number past C's `int` it reads as the platform's `sscanf` makes it — `4294967313foo` is `Rock` on macOS — so every such genre is reported (`Uncarried::Id3v2GenreRenamed`). A picture of a MIME type outside its table — `image/svg+xml`, the format's `-->` link — it attaches none of (`Uncarried::Id3v2PictureUnread`), and a picture's description it titles without the spaces it ends with (`Uncarried::Id3v2DescriptionTrimmed`). It files each frame under a key, case aside — a `TXXX`'s description, a frame's own name for those it knows, `TDRC` and `TDRL` both `date` — and of two frames under one key keeps one value, or both under the key, which a reader of one value a key takes one of (`Uncarried::Id3v2KeyShared`). It reads a version 2.4 chapter's own frames' sizes as plain, and drops or misreads a chapter whose text frame is of 128 bytes or more (`Uncarried::Id3v2ChapterMisread`). A chapter of no title it titles with the element identifier the writer gives it, `ch0` for the first (`Uncarried::Id3v2ChapterUntitled`). Where the ID3v2 tag gives it no text of its own — a chapter's is the chapter's — it reads the ID3v1 tag — and beside one that does, none of it (`Uncarried::Id3v1Unread`) — copying each field's ISO-8859-1 bytes into its UTF-8 metadata as they are and dropping the spaces a field ends with: a field past ASCII or ending in a space, and a genre past the 191 of its list, are reported (`Uncarried::Id3v1Misread`). Each is reported at open, the first frame of its kind named; the bytes stay the format's, which mutagen, ExifTool and the `id3` crate read as written.
- **mpg123 here is libmpg123's API.** What the report names of mpg123 is what libmpg123 hands an application otherwise than written: of the tags, the decoded samples, the replay gain and the gapless trim (`Reader::Mpg123`). Of the times, that is the length it states after `mpg123_scan` or after decoding to the end, beside the samples it decodes: `mpg123_length64` "relies either on an Info frame at the beginning or a previous call to mpg123_scan()", and "will guess based on file size if neither Info frame nor scan data are present" (`mpg123.h`), and `mpg123_scan` stores "an accurate length value". libmpg123 reads an Info frame of layer III alone, so of layer III the writer's Info frame — into a sink that seeks; of one that cannot, the count is reported unwritten (`Uncarried::FrameCount`) — makes the length it states at open exact, and of layer I and II no writer can give it one before a scan: what it states there is its guess by the file's size and the first frame's length — off where the frames are padded otherwise than the first — and is not reported. It hands the tags over as written — the ID3v1 tag's bytes, beside any ID3v2 tag; the ID3v2 tag's text as UTF-8, a `TCON` as written, a list's values parted by zeros — but the empty values a list opens with, which it drops, and a `TXXX` of one empty value, which it drops whole, description and all (`Uncarried::Id3v2EmptyValuesDropped`), the chapters, which its API has no place for (`Uncarried::Id3v2ChaptersUnread`), a version 2.3 tag written unsynchronised, which it skips (below), and a version 2.3 string that opens with U+FEFF or U+FFFE (`Uncarried::Id3v2ByteOrderMark`). A `TXXX` of one empty value is written as its description and nothing after it — no terminator follows a frame's last string, and one would make version 2.4's value a list of two — and libmpg123 finds no value after the description; version 2.3's UTF-16 writes the value's byte order mark, and libmpg123 hands the empty value over. Version 2.3 writes text past ASCII as UTF-16 behind a byte order mark, so the character's two bytes follow the mark's, and are a byte order mark's too: libmpg123 takes them for one, hands the string over without the character — and after U+FFFE the rest with its bytes swapped — judges a `REPLAYGAIN_` `TXXX` by what it hands over, and files a `TXXX` or a picture under the description it hands over, where it takes the place of one of that description before it, or gives way to one after it. There is no other way to write the string in version 2.3; version 2.4's UTF-8 it hands over as written. The `mpg123` program's display of the tags (`-t`, `--long-tag`) is presentation, and nothing of it is reported: it rewrites the text by the locale and by whether its output is a terminal — in the C locale into a pipe it prints none of it — and names genres by its own list of 147.
- **FFmpeg misreads an unsynchronised ID3v2.3 tag.** Version 2.3 counts a frame's size before unsynchronisation's zeros go in; FFmpeg's reader does not, and loses the frames from the first zero on. A stream opened with a tag the scheme put a zero into a frame of reports it (`Uncarried::Id3v2Unsynchronised`); a zero after the last frame, where it ends on `0xFF`, FFmpeg takes for padding, and a tag the scheme leaves as it was is written without it. Version 2.4, the default, FFmpeg reads right, unsynchronised or not. mpg123 skips a version 2.3 tag written unsynchronised whole, a zero in a frame or not: reported too (`Uncarried::Id3v2Skipped`).
- **A file opened to append does not seek.** It takes the seek and writes at its end all the same. `SinkWriter::finish` writes the Xing frame's patch a byte first — the byte already there — and asks where the sink stands: a file that appends put it after the frames, takes the ID3v1 tag after it, and gets no more of the patch. So the file ends with its tag, as a tag must, after one stray byte, and the reserved frame stays as it was reserved; `finish` answers a fault rather than `Ok` — a `FinishError`, which hands back the sink and what the stream was, the report whole among it — and answers it even where the tail's write or the flush then fails, the tail then missing or partial. Read by its path, the file's tag is found by libmpg123 and FFmpeg; libmpg123 reading it as a stream, over a pipe or fed, does not find it past the stray byte. Open such a file with `SinkWriter::open_unseekable`.
- **A stream the patch never reaches reads back its samples; its time is the readers' estimate.** The Xing frame is reserved as an `Info` frame of no flag and no count, its header's original bit set against the first audio frame's; the patch is the frame whole, header and all, so a finished stream is byte for byte what it would be otherwise. libmpg123 takes an `Info` frame of layer III for a tag frame, and decodes none of it. FFmpeg takes a Xing frame for a tag frame only where it counts the frames or the bytes, and otherwise opens the stream at its first two consecutive frames alike, skipping what is before them as junk: the original bit keeps the reserved frame from being one of them. Of the bits FFmpeg compares, the original and copyright bits alone change neither how a frame decodes nor its side information's length; and the reserved frame alone carries the bit so set. So a file finished over a sink that appends or was moved, or cut before `finish`, decodes in both to the samples written, no more and no fewer — read by its path, over a pipe or fed — but of free format, which neither reads back so of a stream finished either (below). A reader that knows no `Info` frame decodes the reserved frame as one frame of silence. Its time each estimates: libmpg123 states the samples written after `mpg123_scan` or decoding to the end; before, it guesses by the file's size where it knows the file's size, and states no length where it does not — over a pipe — or, fed, where it stands; FFmpeg states the duration by the bit rate, seeks exactly by its default seek, and by its fast one (`AVFMT_FLAG_FAST_SEEK`) places the time by the file's size, which of a stream of a variable bit rate is off by what the bit rate varies. A reserved frame that counted the bytes or the frames would lead both astray: libmpg123 would take the count for the file's length over a pipe or fed, and FFmpeg's fast seek the bytes for the file's size.
- **A stream of very short frames opens with a Xing frame of a higher bit rate** — 16 kbit/s at 8 kHz, 32 kbit/s mono at 44.1 kHz — for the frame must hold the tag; and is signed `Xing`, as its frames are not of that rate. FFmpeg's muxer writes the same frame and signs it `Info` of a constant bit rate; LAME writes no tag there. ExifTool takes an `Info` stream's bit rate from its first frame, and of FFmpeg's file states a duration as much too short; of a `Xing` stream it takes the counts.
- **FFmpeg opens a stream at its first two consecutive frames alike**, within 64 KiB of where the audio starts, after the Xing frame where there is one: alike in all but the CRC bit, the bit rate, the padding, the private bit and the mode extension — so in the channel mode, copyright, original and emphasis, which the standard lets change from frame to frame. The frames before them it skips as junk, and `finish` names them (`Uncarried::FramesSkipped`). Where the file ends within the search before it finds two — a stream of one frame, with a Xing frame or without, or of frames each unlike the next, or of free format — it opens no stream at all, its tags with it, and `finish` reports it (`Uncarried::ShortStream`). Apple's decoder (afinfo, afconvert) reads one frame either way; mpg123 1.34 reads the one with a Xing frame, and decodes nothing of the one without, which is what a sink that cannot seek gets — reported too (`Uncarried::Unsynced`) — and decodes every frame of a longer stream.
- **FFmpeg is sure of a file only of seven frames.** Before it opens a file, FFmpeg asks every format's probe for a score of its first 1 MiB, past the ID3v2 tag. MPEG audio's scores 52, and FFmpeg takes it at once, only where it chains seven frames from where the audio starts, the Xing frame among them: each a frame's length after the last, none holding more than two runs of four bytes alike its header. Of fewer it scores 25 at most, and FFmpeg picks at the file's end, by the highest score of every format's, and warns of it (`detected only with low score`). Of the writer's short streams, MPEG-TS's probe scored 2 — of a file of 204 bytes or more holding a `0x47` byte it counts, the `G` of an ID3v1 tag's `TAG` among them — and H.266's 12 of some of LAME's frames: over MPEG audio's 1, of three frames or fewer, or of four of 26 bytes before an ID3v1 tag, FFmpeg opened the file as that format, by its `.mp3` name, by none and over a pipe alike, and decoded none of it, nor read its tags. The name lends MPEG audio's probe little: 1, or 24 beside an ID3v2 tag of more than half the bytes. Of four to six frames, which it scores 25, no other format's probe was seen to score as much, but the writer models none of theirs: `finish` reports every file the probe is not sure of, by the frames it chains (`Uncarried::LowProbeScore`) — a stream of fewer than seven frames, or six beside a Xing frame; free format, of whose headers it reads none; one whose seventh frame lies past 1 MiB, behind a tag of nearly that. A tag of 1 MiB or more it scores 48 by, and is sure of. libmpg123 reads no format's probe, and decodes such a stream as a longer one.
- **FFmpeg and symphonia decode no free format stream.** Of a file that runs past the 64 KiB it searches, FFmpeg opens the stream and states its duration by the Xing frame, and decodes no sample; of a shorter one it opens none (`Uncarried::ShortStream`). symphonia refuses it. mpg123 decodes it, as it decodes LAME's own, where it finds the frames' spacing: it takes their length from the first frame it reads — the Xing frame, where there is one — to the first four bytes after it alike its header in the channel mode among the rest, to 3460 bytes. Of one frame and no Xing frame, of frames past 3460 bytes, and of a first frame whose header recurs before the next — a stream of stereo then joint stereo, which the standard allows, into a sink that cannot seek — it decodes none or a part: reported (`Uncarried::Unsynced`). It counts a padding slot a byte, where a layer I slot is four: of a free format layer I stream of a frame padded otherwise than the first, it reads that frame three bytes long, and loses the next, or three short, and searches for the next anew, which it decodes of a fresh decoder — of other samples, and reported too. Where the frame it takes short is the last — a padded last layer I frame, or a lone frame up to four bytes within it alike its header — it reads every frame where written and decodes that one of the bytes it took: of the frame's own samples only where the frame's audio ends before the bytes it leaves. But of a lone frame at least twice the bytes it took it decodes a frame more, at those four bytes; and of a lone frame before an ID3v1 tag it reads the bytes it left and the tag's for a frame, and decodes one more or ends in an error. Where the samples are the frame's own, so is the length libmpg123 states after a scan; before one it guesses the length by the file's size and the bytes it took — of a lone layer II frame of 1200 bytes, its header again at 700, 1974 samples, of 1152 written. The writer reads no frame's audio and reports these too: more than the samples and the scanned length need, and of a lone layer I or II frame, which no Info frame counts, the only report that names a stream whose guess is off. A free format stream is reported (`Uncarried::FreeFormat`); a free format layer I frame of no whole count of four-byte slots is refused (`FrameRefusal::Slots`).

## Tests

`cargo test` runs the laws that need nothing but Rust, among them two readers that share none of the writer's code: symphonia, which reads back the frames, the trim and — seeking by the frames, not the table — the frame a time is in, and the `id3` crate, which reads back the tags. The laws that hold the writer's files against FFmpeg's and LAME's own, and read them back with FFmpeg and mpg123 — the samples, the trim and the gain each decodes, the text and pictures FFmpeg reads and where it seeks to, against what the writer was given — need the `ffmpeg` and `ffprobe` programs, built with libmp3lame, the `lame` and `mpg123` programs, and `mpg123-tags` and `avformat-tags` — callers of libmpg123's and libavformat's APIs that print what each hands an application (`ci/mpg123-tags.c`, `ci/avformat-tags.c`) — on `PATH`. A machine may have none of them, so these laws are `#[ignore]`d — counted as ignored on the result line, never passed without running — and asked for by name:

```sh
cargo test -- --include-ignored
```

Asked for, a law whose tool does not run fails, and says which. The laws compare bytes with what the tools write, so the tools' versions are part of them: FFmpeg 9.0, LAME 4.0 and mpg123 1.34, which `ci/tools.sh` builds from the release tarballs, pinned by checksum — `mpg123-tags` and `avformat-tags` linked against those libraries — and which CI runs every law against.

## MSRV

Rust 1.95.

#### License

`mpegoat` is under the terms of both the MIT license and the
Apache License (Version 2.0).

See [LICENSE-APACHE](LICENSE-APACHE), [LICENSE-MIT](LICENSE-MIT) for details.

Copyright (c) 2026 FinDIT Studio authors.

[Github-url]: https://github.com/findit-studio/mpegoat/
[CI-url]: https://github.com/findit-studio/mpegoat/actions/workflows/ci.yml
[doc-url]: https://docs.rs/mpegoat
[crates-url]: https://crates.io/crates/mpegoat
[codecov-url]: https://app.codecov.io/gh/findit-studio/mpegoat/
