#![doc = include_str!("../README.md")]
#![cfg_attr(not(feature = "std"), no_std)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![cfg_attr(docsrs, allow(unused_attributes))]
#![deny(missing_docs)]
#![forbid(unsafe_code)]

#[cfg(any(feature = "std", test))]
extern crate std;

pub mod crc;
pub mod header;
pub mod id3v1;
pub mod id3v2;
#[cfg(feature = "std")]
#[cfg_attr(docsrs, doc(cfg(feature = "std")))]
pub mod io;
pub mod report;
pub mod seam;
pub mod writer;
pub mod xing;

pub use header::{ChannelMode, FrameHeader, HeaderRefusal, Layer, Version};
pub use id3v1::Id3v1;
pub use id3v2::{
  Chapter, FrameId, Head, Id3v2, Id3v2Refusal, Id3v2Version, Picture, PictureType, Place, TextFrame,
};
pub use report::{Id3v1Field, Reader, Report, Step, Uncarried};
pub use seam::Seam;
pub use writer::{Finished, FrameRefusal, OpenError, Options, Patch, Sink, Writer, Yielded};
pub use xing::{BitRateKind, Encoder, Gain, Gapless, LameRefusal, Originator, ReplayGain};
