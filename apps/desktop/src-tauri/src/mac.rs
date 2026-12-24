//! The few things only macOS has: one dialog for files and folders, Finder, and its own notifications.
use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::runtime::Bool;
use objc2_app_kit::{NSAlert, NSApplication, NSModalResponseOK, NSOpenPanel, NSWorkspace};
use objc2_foundation::{NSArray, NSBundle, NSError, NSString, NSURL};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest,
    UNUserNotificationCenter,
};
use std::path::{Path, PathBuf};

pub struct Ask<'a> {
    pub files: bool,
    pub many: bool,
    pub button: &'a str,
    pub near: Option<&'a Path>,
}

/// The system's open dialog. Has to run on the main thread.
pub fn open(a: &Ask) -> Option<Vec<PathBuf>> {
    let p = NSOpenPanel::openPanel(MainThreadMarker::new()?);
    p.setCanChooseFiles(a.files);
    p.setCanChooseDirectories(true);
    p.setCanCreateDirectories(!a.files);
    p.setAllowsMultipleSelection(a.many);
    p.setPrompt(Some(&NSString::from_str(a.button)));
    if let Some(n) = a.near.and_then(Path::to_str) {
        p.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(n))));
    }
    if p.runModal() != NSModalResponseOK {
        return None;
    }
    let list = p.URLs();
    Some(
        list.iter()
            .filter_map(|u| Some(u.path()?.to_string().into()))
            .collect(),
    )
}

/// A message with one button. Has to run on the main thread.
pub fn say(title: &str, more: &str, button: &str) {
    let Some(m) = MainThreadMarker::new() else {
        return;
    };
    let a = NSAlert::new(m);
    a.setMessageText(&NSString::from_str(title));
    a.setInformativeText(&NSString::from_str(more));
    a.addButtonWithTitle(&NSString::from_str(button));
    // there is no window yet that could bring it to the front; what replaces this needs macOS 14
    #[allow(deprecated)]
    NSApplication::sharedApplication(m).activateIgnoringOtherApps(true);
    a.runModal();
}

pub fn reveal(list: &[PathBuf]) -> bool {
    let urls: Vec<_> = list
        .iter()
        .filter_map(|p| Some(NSURL::fileURLWithPath(&NSString::from_str(p.to_str()?))))
        .collect();
    if urls.is_empty() {
        return false;
    }
    NSWorkspace::sharedWorkspace()
        .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&urls));
    true
}

/// Finder's window for the trash. This program does not look inside.
pub fn open_trash() -> bool {
    std::env::home_dir()
        .and_then(|h| Some(h.join(".Trash").to_str()?.to_string()))
        .is_some_and(|p| {
            let u = NSURL::fileURLWithPath(&NSString::from_str(&p));
            NSWorkspace::sharedWorkspace().openURL(&u)
        })
}

/// In the program the user has chosen for such addresses.
pub fn browse(address: &str) -> bool {
    NSURL::URLWithString(&NSString::from_str(address))
        .is_some_and(|u| NSWorkspace::sharedWorkspace().openURL(&u))
}

/// Asks for permission the first time. Does nothing outside a bundle, where the system would end the program.
pub fn notify(title: &str, body: &str) {
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        return;
    }
    let (title, body) = (title.to_string(), body.to_string());
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let send = RcBlock::new(move |ok: Bool, _: *mut NSError| {
        if !ok.as_bool() {
            return;
        }
        let c = UNMutableNotificationContent::new();
        c.setTitle(&NSString::from_str(&title));
        c.setBody(&NSString::from_str(&body));
        let id = NSString::from_str("done");
        let r = UNNotificationRequest::requestWithIdentifier_content_trigger(&id, &c, None);
        UNUserNotificationCenter::currentNotificationCenter()
            .addNotificationRequest_withCompletionHandler(&r, None);
    });
    center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert, &send);
}
