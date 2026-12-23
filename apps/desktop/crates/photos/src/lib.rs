//! Adds photo and movie to the Photos library as one Live Photo. Only ever adds; asks for nothing more than that.
//! The same code runs on the Mac and in the iOS simulator, where it can be tested without anybody's photos.
#![cfg(target_vendor = "apple")]
use block2::RcBlock;
use objc2_foundation::{NSString, NSURL};
use objc2_photos::{
    PHAccessLevel, PHAssetCreationRequest, PHAssetResourceType, PHAuthorizationStatus,
    PHPhotoLibrary,
};
use std::path::Path;
use std::sync::mpsc::channel;

/// Ask once; the system remembers. Blocks until the user has answered, so never call it on the main thread.
pub fn allowed() -> bool {
    let (tell, answer) = channel();
    let done = RcBlock::new(move |s: PHAuthorizationStatus| {
        let _ = tell.send(s);
    });
    // SAFETY: the block only sends a number and may run on any thread.
    unsafe {
        PHPhotoLibrary::requestAuthorizationForAccessLevel_handler(PHAccessLevel::AddOnly, &done)
    };
    matches!(
        answer.recv(),
        Ok(PHAuthorizationStatus::Authorized | PHAuthorizationStatus::Limited)
    )
}

/// Add these pairs (photo, movie), all of them or none. The files stay where they are.
pub fn add(pairs: &[(&Path, &Path)]) -> Result<(), String> {
    let url = |p: &Path| {
        p.to_str()
            .map(|p| NSURL::fileURLWithPath(&NSString::from_str(p)))
    };
    let mut list = Vec::new();
    for (a, b) in pairs {
        list.push((
            url(a).ok_or("file name is not text")?,
            url(b).ok_or("file name is not text")?,
        ));
    }
    let change = RcBlock::new(move || {
        for (photo, movie) in &list {
            // SAFETY: called inside a change block, as the framework demands; both are file URLs.
            unsafe {
                let new = PHAssetCreationRequest::creationRequestForAsset();
                new.addResourceWithType_fileURL_options(PHAssetResourceType::Photo, photo, None);
                new.addResourceWithType_fileURL_options(
                    PHAssetResourceType::PairedVideo,
                    movie,
                    None,
                );
            }
        }
    });
    // SAFETY: the block owns what it uses and is done when this returns.
    unsafe {
        PHPhotoLibrary::sharedPhotoLibrary().performChangesAndWait_error(RcBlock::as_ptr(&change))
    }
    .map_err(|e| format!("{} {}", e.domain(), e.code()))
}
