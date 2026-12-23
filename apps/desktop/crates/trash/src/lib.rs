//! Moves a file to the system's trash. There is no way through here that deletes a file: where a disk has no
//! trash, or the system would rather delete, the file stays where it is and the caller is told.
use std::path::{Path, PathBuf};

/// What [`put`] says if there is no trash for the file. It has not moved.
pub const NO_TRASH: &str = "no trash";

/// Can the disk this file is on have a trash? Only asks. Some outer disks say so only when it is tried.
pub fn has(file: &Path) -> bool {
    system::has(file)
}

/// Move one file there. `Ok` may tell where it is now. Blocks; not for the main thread.
pub fn put(file: &Path) -> Result<Option<PathBuf>, String> {
    if !file.is_absolute() {
        return Err("not a full path".into());
    }
    if !has(file) {
        return Err(NO_TRASH.into());
    }
    system::put(file)
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use objc2_foundation::{
        NSFeatureUnsupportedError, NSFileManager, NSNumber, NSSearchPathDirectory,
        NSSearchPathDomainMask, NSString, NSURL, NSURLResourceKey, NSURLVolumeIsLocalKey,
        NSURLVolumeIsReadOnlyKey,
    };

    fn url(p: &Path) -> Option<objc2::rc::Retained<NSURL>> {
        // a name that is not text cannot be handed over exactly, so it is not handed over at all
        Some(NSURL::fileURLWithPath(&NSString::from_str(p.to_str()?)))
    }

    fn volume(u: &NSURL, key: &NSURLResourceKey) -> Option<bool> {
        let mut v = None;
        // SAFETY: both keys used here belong to values that are numbers, which is checked again below.
        unsafe { u.getResourceValue_forKey_error(&mut v, key) }.ok()?;
        Some(v?.downcast::<NSNumber>().ok()?.as_bool())
    }

    pub fn has(file: &Path) -> bool {
        let Some(u) = url(file) else {
            return false;
        };
        let known = NSFileManager::defaultManager()
            .URLForDirectory_inDomain_appropriateForURL_create_error(
                NSSearchPathDirectory::TrashDirectory,
                NSSearchPathDomainMask::UserDomainMask,
                Some(&u),
                false,
            )
            .is_ok();
        // SAFETY: constants of the system.
        let (local, fixed) = unsafe { (NSURLVolumeIsLocalKey, NSURLVolumeIsReadOnlyKey) };
        // An outer disk that never had anything in its trash is not known to have one.
        known || volume(&u, local) == Some(true) && volume(&u, fixed) == Some(false)
    }

    pub fn put(file: &Path) -> Result<Option<PathBuf>, String> {
        let u = url(file).ok_or("file name is not text")?;
        let mut now = None;
        // Fails on a disk without a trash. This method never deletes instead.
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&u, Some(&mut now))
            .map_err(|e| {
                if e.code() == NSFeatureUnsupportedError {
                    return NO_TRASH.to_string();
                }
                format!("{} {}", e.domain(), e.code())
            })?;
        Ok(now
            .and_then(|u| u.path())
            .map(|p| PathBuf::from(p.to_string())))
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::{Arc, Mutex};
    use windows::Win32::Foundation::{E_ABORT, S_OK};
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumePathNameW};
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
        CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::Shell::{
        FILEOPERATION_FLAGS, FOF_NO_UI, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation,
        IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
        SHCreateItemFromParsingName, SHQUERYRBINFO, SHQueryRecycleBinW, SIGDN_FILESYSPATH,
        TSF_DELETE_RECYCLE_IF_POSSIBLE,
    };
    use windows_core::{HRESULT, PCWSTR, Ref, Result as Win, implement};

    const FIXED: u32 = 3; // DRIVE_FIXED

    /// The shell does not take the `\\?\` form.
    fn wide(p: &Path) -> Vec<u16> {
        let all: Vec<u16> = p.as_os_str().encode_wide().collect();
        let long: Vec<u16> = r"\\?\".encode_utf16().collect();
        let plain = all.strip_prefix(&*long).unwrap_or(&all);
        plain.iter().copied().chain([0]).collect()
    }

    /// Network drives, memory cards and sticks have no recycle bin; Windows deletes there for good.
    pub fn has(file: &Path) -> bool {
        let name = wide(file);
        let mut root = [0u16; 261];
        // SAFETY: the name ends with a zero, and the buffers live through the calls.
        unsafe {
            if GetVolumePathNameW(PCWSTR(name.as_ptr()), &mut root).is_err() {
                return false;
            }
            let root = PCWSTR(root.as_ptr());
            let mut info = SHQUERYRBINFO {
                cbSize: size_of::<SHQUERYRBINFO>() as u32,
                ..Default::default()
            };
            GetDriveTypeW(root) == FIXED && SHQueryRecycleBinW(root, &mut info).is_ok()
        }
    }

    #[derive(Default)]
    struct Said {
        /// Went through the recycle bin.
        kept: bool,
        now: Option<PathBuf>,
        error: Option<HRESULT>,
    }

    /// Watches the one deletion. It is called off if Windows says that it would not go to the recycle bin: the
    /// bin may be switched off for this disk, or too small for the file.
    #[implement(IFileOperationProgressSink)]
    struct Watch(Arc<Mutex<Said>>);

    #[allow(non_snake_case)]
    impl IFileOperationProgressSink_Impl for Watch_Impl {
        fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Win<()> {
            if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
                return Err(E_ABORT.into());
            }
            Ok(())
        }
        fn PostDeleteItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            result: HRESULT,
            new: Ref<IShellItem>,
        ) -> Win<()> {
            let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if result.is_err() {
                s.error = Some(result);
            }
            if let Some(n) = new.as_ref() {
                s.kept = true;
                // SAFETY: the string is copied and then freed once, as the call demands.
                s.now = unsafe {
                    n.GetDisplayName(SIGDN_FILESYSPATH).ok().and_then(|p| {
                        let t = p.to_string().ok();
                        CoTaskMemFree(Some(p.0 as *const _));
                        t.map(PathBuf::from)
                    })
                };
            }
            Ok(())
        }
        fn StartOperations(&self) -> Win<()> {
            Ok(())
        }
        fn FinishOperations(&self, _: HRESULT) -> Win<()> {
            Ok(())
        }
        fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Win<()> {
            Ok(())
        }
        fn PostRenameItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Win<()> {
            Ok(())
        }
        fn PreMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> Win<()> {
            Ok(())
        }
        fn PostMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Win<()> {
            Ok(())
        }
        fn PreCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> Win<()> {
            Ok(())
        }
        fn PostCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Win<()> {
            Ok(())
        }
        fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Win<()> {
            Ok(())
        }
        fn PostNewItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: &PCWSTR,
            _: u32,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Win<()> {
            Ok(())
        }
        fn UpdateProgress(&self, _: u32, _: u32) -> Win<()> {
            Ok(())
        }
        fn ResetTimer(&self) -> Win<()> {
            Ok(())
        }
        fn PauseTimer(&self) -> Win<()> {
            Ok(())
        }
        fn ResumeTimer(&self) -> Win<()> {
            Ok(())
        }
    }

    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            // SAFETY: made only after a successful CoInitializeEx on this thread.
            unsafe { CoUninitialize() }
        }
    }

    pub fn put(file: &Path) -> Result<Option<PathBuf>, String> {
        let said = Arc::new(Mutex::new(Said::default()));
        let text = |e: windows_core::Error| format!("{:#010x}", e.code().0);
        // SAFETY: COM is ready on this thread before anything uses it, everything made here is released before
        // `Com` is, and the name ends with a zero and lives through the calls.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
                .ok()
                .map_err(text)?;
            let _com = Com;
            let op: IFileOperation =
                CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(text)?;
            // No questions, and to the recycle bin even if the user set Windows to delete at once.
            let flags =
                FILEOPERATION_FLAGS(FOF_NO_UI.0 | FOFX_RECYCLEONDELETE.0 | FOFX_EARLYFAILURE.0);
            op.SetOperationFlags(flags).map_err(text)?;
            let name = wide(file);
            let item: IShellItem =
                SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None).map_err(text)?;
            let sink: IFileOperationProgressSink = Watch(said.clone()).into();
            op.DeleteItem(&item, &sink).map_err(text)?;
            op.PerformOperations().map_err(text)?;
            if op.GetAnyOperationsAborted().map_err(text)?.as_bool() {
                return Err("aborted".into());
            }
        }
        let s = said.lock().unwrap_or_else(|e| e.into_inner());
        match s.error {
            Some(e) if e != S_OK => Err(format!("{:#010x}", e.0)),
            _ if s.kept => Ok(s.now.clone()),
            _ => Err("not confirmed".into()),
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod system {
    use super::*;
    pub fn has(_: &Path) -> bool {
        false
    }
    pub fn put(_: &Path) -> Result<Option<PathBuf>, String> {
        Err(NO_TRASH.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing is moved here: the real trash belongs to whoever runs the tests.
    #[test]
    fn only_full_paths() {
        assert!(put(Path::new("a.jpg")).is_err());
    }
}
