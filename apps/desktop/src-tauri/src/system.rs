//! The real trash and the real Photos library, for the batch engine. Tests use stand-ins of their own.
use std::path::{Path, PathBuf};
use stillmoves_batch::{NO_TRASH, Photos, Room, Trash};

pub struct SystemTrash;

impl Trash for SystemTrash {
    fn begin(&self) {
        stillmoves_trash::begin();
    }
    fn room(&self, files: &[&Path]) -> Room {
        match stillmoves_trash::room(files) {
            stillmoves_trash::Room::Yes => Room::Yes,
            stillmoves_trash::Room::None => Room::None,
            stillmoves_trash::Room::Off => Room::Off,
            stillmoves_trash::Room::Full => Room::Full,
            stillmoves_trash::Room::Long => Room::Long,
        }
    }
    fn put(&self, file: &Path) -> Result<Option<PathBuf>, String> {
        stillmoves_trash::put(file).map_err(|e| {
            if e == stillmoves_trash::NO_TRASH {
                NO_TRASH.into()
            } else {
                e
            }
        })
    }
}

pub struct SystemPhotos;

#[cfg(target_os = "macos")]
impl Photos for SystemPhotos {
    fn allowed(&self, album: bool) -> bool {
        stillmoves_photos::allowed(album)
    }
    fn add(&self, photo: &Path, movie: &Path, album: Option<&str>) -> Result<(), String> {
        stillmoves_photos::add(photo, movie, album)
    }
}

#[cfg(not(target_os = "macos"))]
impl Photos for SystemPhotos {
    fn allowed(&self, _: bool) -> bool {
        false
    }
    fn add(&self, _: &Path, _: &Path, _: Option<&str>) -> Result<(), String> {
        Err("no Photos here".into())
    }
}

/// May this program add to Photos? `yes`, `no` or `unknown` (not asked yet). Never shows a question.
pub fn photos(album: bool) -> &'static str {
    #[cfg(target_os = "macos")]
    {
        use stillmoves_photos::Access;
        match stillmoves_photos::status(album) {
            Access::Yes => "yes",
            Access::No => "no",
            Access::Unknown => "unknown",
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = album;
        "no"
    }
}
