use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can go wrong. [`Error::code`] and [`Error::number`] are stable; the texts are not.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The file stops before its own structure says it should.
    Truncated,
    /// The structure contradicts itself.
    Damaged(&'static str),
    /// Not a HEIC, JPEG or movie file.
    UnknownFormat,
    /// A healthy photo that never had a clip.
    NotMotionPhoto,
    /// The photo is marked as a motion photo, but the clip is gone.
    VideoMissing,
    /// The still given for Samsung already carries a clip.
    AlreadyMotionPhoto,
    /// Photo and movie carry different pairing identifiers.
    PairMismatch,
    /// Photo or movie carries no pairing identifier.
    PairIdMissing,
    /// The requested identifier is not a UUID.
    InvalidContentId,
    /// Valid, but uses something this library cannot rewrite safely.
    Unsupported(&'static str),
    /// An output would not fit the size limits of its format.
    TooLarge,
    /// The destination already exists. Existing files are never replaced.
    OutputExists,
    /// Reading or writing failed.
    Io(String),
    /// The finished plan did not match the source, so nothing was written.
    SelfCheck(&'static str),
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Error::Truncated => "truncated",
            Error::Damaged(_) => "damaged",
            Error::UnknownFormat => "unknown_format",
            Error::NotMotionPhoto => "not_motion_photo",
            Error::VideoMissing => "video_missing",
            Error::AlreadyMotionPhoto => "already_motion_photo",
            Error::PairMismatch => "pair_mismatch",
            Error::PairIdMissing => "pair_id_missing",
            Error::InvalidContentId => "invalid_content_id",
            Error::Unsupported(_) => "unsupported",
            Error::TooLarge => "too_large",
            Error::OutputExists => "output_exists",
            Error::Io(_) => "io",
            Error::SelfCheck(_) => "self_check",
        }
    }

    /// The same codes as numbers, for the C interface. 0 is success.
    pub fn number(&self) -> i32 {
        match self {
            Error::Truncated => 1,
            Error::Damaged(_) => 2,
            Error::UnknownFormat => 3,
            Error::NotMotionPhoto => 4,
            Error::VideoMissing => 5,
            Error::AlreadyMotionPhoto => 6,
            Error::PairMismatch => 7,
            Error::PairIdMissing => 8,
            Error::InvalidContentId => 9,
            Error::Unsupported(_) => 10,
            Error::TooLarge => 11,
            Error::OutputExists => 12,
            Error::Io(_) => 13,
            Error::SelfCheck(_) => 14,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Truncated => f.write_str("the file is incomplete"),
            Error::Damaged(what) => write!(f, "the file is damaged: {what}"),
            Error::UnknownFormat => f.write_str("not a HEIC, JPEG or movie file"),
            Error::NotMotionPhoto => f.write_str("this photo has no clip"),
            Error::VideoMissing => {
                f.write_str("marked as a motion photo, but the clip is not in the file")
            }
            Error::AlreadyMotionPhoto => f.write_str("this photo already contains a clip"),
            Error::PairMismatch => {
                f.write_str("the photo and the movie do not belong together: identifiers differ")
            }
            Error::PairIdMissing => f.write_str("the photo or the movie has no pairing identifier"),
            Error::InvalidContentId => f.write_str("the content identifier must be a UUID"),
            Error::Unsupported(what) => write!(f, "not supported: {what}"),
            Error::TooLarge => f.write_str("the result would be too large for its format"),
            Error::OutputExists => f.write_str("the output file already exists"),
            Error::Io(e) => write!(f, "read or write failed: {e}"),
            Error::SelfCheck(what) => {
                write!(f, "internal check failed, nothing was written: {what}")
            }
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::UnexpectedEof => Error::Truncated,
            std::io::ErrorKind::AlreadyExists => Error::OutputExists,
            _ => Error::Io(e.to_string()),
        }
    }
}
