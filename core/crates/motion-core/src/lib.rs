//! Recognise motion photos and convert between Samsung's single file and iPhone's photo + movie pair.
//!
//! Only containers are edited: compressed picture, sound and video bytes are copied unchanged.
//! Conversions are first planned as an [`Output`] (new bytes plus ranges copied from the source), so the
//! in-memory functions and the file functions share all of their logic and large files are never loaded whole.
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::indexing_slicing,
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic
    )
)]

mod bmff;
mod convert;
mod error;
mod files;
mod heif;
mod ident;
mod inspect;
mod jpeg;
pub mod json;
mod mp4;
mod notice;
mod sef;
mod source;
mod tiff;
mod xmp;

pub use convert::{
    IphonePair, IphonePlan, SamsungPhoto, SamsungPlan, ToIphone, ToSamsung, forecast, plan_iphone,
    plan_samsung, to_iphone, to_samsung,
};
pub use error::{Error, Result};
pub use files::{
    Outcome, Saved, inspect_file, inspect_video_file, remove_leftovers, to_iphone_file,
    to_samsung_file,
};
pub use inspect::{
    Container, Info, Kind, QUICK_HEAD, QUICK_TAIL, Quick, Span, VideoInfo, inspect, inspect_quick,
    inspect_source, inspect_video, inspect_video_source,
};
pub use notice::{Notice, Report};
pub use source::{FileSource, Output, Source};
