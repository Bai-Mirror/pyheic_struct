//! Adds photo and movie to the Photos library as one Live Photo, into an album if the user wants one. Never changes
//! or removes anything that is there. Without an album it asks for no more than the right to add; the system lets
//! only programs with full access make or find an album.
//! The same code runs on the Mac and in the iOS simulator, where it can be tested without anybody's photos.
#![cfg(target_vendor = "apple")]
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::{NSArray, NSBundle, NSString, NSURL};
use objc2_photos::{
    PHAccessLevel, PHAssetCollection, PHAssetCollectionChangeRequest, PHAssetCollectionSubtype,
    PHAssetCollectionType, PHAssetCreationRequest, PHAssetResourceType, PHAuthorizationStatus,
    PHObjectPlaceholder, PHPhotoLibrary,
};
use std::path::Path;
use std::sync::mpsc::channel;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// The user has not been asked.
    Unknown,
    Yes,
    No,
}

fn level(album: bool) -> PHAccessLevel {
    if album {
        PHAccessLevel::ReadWrite
    } else {
        PHAccessLevel::AddOnly
    }
}

fn access(s: PHAuthorizationStatus, album: bool) -> Access {
    match s {
        PHAuthorizationStatus::NotDetermined => Access::Unknown,
        PHAuthorizationStatus::Authorized => Access::Yes,
        // selected photos only: albums cannot be seen or made
        PHAuthorizationStatus::Limited if !album => Access::Yes,
        _ => Access::No,
    }
}

/// How things stand. Never shows a question.
pub fn status(album: bool) -> Access {
    // SAFETY: only reads a number.
    let s = unsafe { PHPhotoLibrary::authorizationStatusForAccessLevel(level(album)) };
    access(s, album)
}

/// Ask once; the system remembers. Blocks until the user has answered, so never call it on the main thread.
pub fn allowed(album: bool) -> bool {
    // The system ends a program that asks without having said why in its bundle.
    let reason = NSString::from_str(if album {
        "NSPhotoLibraryUsageDescription"
    } else {
        "NSPhotoLibraryAddUsageDescription"
    });
    let said = NSBundle::mainBundle().objectForInfoDictionaryKey(&reason);
    if said.is_none() {
        return false;
    }
    let (tell, answer) = channel();
    let done = RcBlock::new(move |s: PHAuthorizationStatus| {
        let _ = tell.send(s);
    });
    // SAFETY: the block only sends a number and may run on any thread.
    unsafe { PHPhotoLibrary::requestAuthorizationForAccessLevel_handler(level(album), &done) };
    answer.recv().is_ok_and(|s| access(s, album) == Access::Yes)
}

/// The user's own album with this name.
fn find(title: &NSString) -> Option<Retained<PHAssetCollection>> {
    // SAFETY: plain reading; indexes stay below the count of the same, unchanging result.
    unsafe {
        let all = PHAssetCollection::fetchAssetCollectionsWithType_subtype_options(
            PHAssetCollectionType::Album,
            PHAssetCollectionSubtype::AlbumRegular,
            None,
        );
        (0..all.count())
            .map(|i| all.objectAtIndex(i))
            .find(|a| a.localizedTitle().is_some_and(|t| &*t == title))
    }
}

/// Add one Live Photo, to the album of this name if one is given; it is made if there is none. All of it or
/// nothing. The files stay where they are.
pub fn add(photo: &Path, movie: &Path, album: Option<&str>) -> Result<(), String> {
    let url = |p: &Path| {
        let p = p.to_str().ok_or("file name is not text")?;
        Ok::<_, String>(NSURL::fileURLWithPath(&NSString::from_str(p)))
    };
    let (photo, movie) = (url(photo)?, url(movie)?);
    let album = album.map(NSString::from_str);
    // looked up every time, because the user may rename or remove it meanwhile
    let there = album.as_deref().and_then(find);
    let change = RcBlock::new(move || {
        // SAFETY: called inside a change block, as the framework demands; both are file URLs, and the album is
        // given an array of what has just been made.
        unsafe {
            let new = PHAssetCreationRequest::creationRequestForAsset();
            new.addResourceWithType_fileURL_options(PHAssetResourceType::Photo, &photo, None);
            new.addResourceWithType_fileURL_options(PHAssetResourceType::PairedVideo, &movie, None);
            let Some(title) = &album else { return };
            let into = match &there {
                Some(a) => PHAssetCollectionChangeRequest::changeRequestForAssetCollection(a),
                None => Some(
                    PHAssetCollectionChangeRequest::creationRequestForAssetCollectionWithTitle(
                        title,
                    ),
                ),
            };
            if let (Some(into), Some(it)) = (into, new.placeholderForCreatedAsset()) {
                let list: Retained<NSArray<PHObjectPlaceholder>> =
                    NSArray::from_retained_slice(&[it]);
                into.addAssets(ProtocolObject::from_ref(&*list));
            }
        }
    });
    // SAFETY: the block owns what it uses and is done when this returns.
    unsafe {
        PHPhotoLibrary::sharedPhotoLibrary().performChangesAndWait_error(RcBlock::as_ptr(&change))
    }
    .map_err(|e| format!("{} {}", e.domain(), e.code()))
}
