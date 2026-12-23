//! Moves a file to the system's trash. There is no way through here that deletes a file: where a disk has no
//! trash, or the system would rather delete, the file stays where it is and the caller is told.
use std::path::{Path, PathBuf};

#[cfg(any(windows, test))]
mod count;
mod names;
#[cfg(any(windows, test))]
mod rules;

/// The name as people know it and other programs take it. This program itself uses the long way of writing it on
/// Windows, `\\?\UNC\server\…`, because network and very long names need it; the shell does not open such names.
pub fn plain(file: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let name: Vec<u16> = file.as_os_str().encode_wide().collect();
        std::ffi::OsString::from_wide(&names::plain(&name)).into()
    }
    #[cfg(not(windows))]
    file.into()
}

/// Would Windows take this for the name of another file? See [`names::ends_badly`]. Other systems have no trouble
/// with such names; asked about them only in tests.
pub fn ends_badly(file: &Path) -> bool {
    #[cfg(windows)]
    let name: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(file.as_os_str()).collect();
    #[cfg(not(windows))]
    let name: Vec<u16> = file.to_string_lossy().encode_utf16().collect();
    names::ends_badly(&name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Room {
    Yes,
    /// The disk has no trash.
    None,
    /// Set to delete at once, or how it is set cannot be told.
    Off,
    /// They would not fit, or push something else out.
    Full,
    /// The path of one of them is longer than the system's trash can take.
    Long,
}

/// Is there room for a whole batch? Only for telling the user before it starts: [`room`] is asked about every file
/// all the same. The later, the worse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Space {
    Enough,
    /// The system does not say.
    Unknown,
    /// Not all of them may fit.
    Tight,
    /// A disk is set to delete at once, so what is there stays.
    Off,
}

/// `going`: folders, how many bytes and how many files would go from each. A disk without a trash does not count
/// here: nothing goes from there.
pub fn space(going: &[(PathBuf, u64, u64)]) -> Space {
    #[cfg(windows)]
    return system::space(going);
    #[cfg(not(windows))]
    {
        let _ = going;
        Space::Enough
    }
}

/// What [`put`] says if there is no trash for the file. It has not moved.
pub const NO_TRASH: &str = "no trash";

/// Can the disk this file is on have a trash? Only asks. Some outer disks say so only when it is tried.
pub fn has(file: &Path) -> bool {
    system::has(file)
}

/// A new batch: what was worked out about how full the trash is does not count any more, see `count.rs`.
pub fn begin() {
    #[cfg(windows)]
    system::begin();
}

/// How often Windows was asked how full a bin is. Only for the test with a real one.
#[cfg(windows)]
#[doc(hidden)]
pub fn asked() -> u32 {
    system::asked()
}

/// Would the trash take all of these files together, and keep what it has? They are on one disk. The Mac's trash
/// has no limit; the Recycle Bin of Windows has one, and deletes for good what goes beyond.
pub fn room(files: &[&Path]) -> Room {
    system::room(files)
}

/// Move one file there. `Ok` may tell where it is now. Blocks; not for the main thread.
pub fn put(file: &Path) -> Result<Option<PathBuf>, String> {
    if !file.is_absolute() {
        return Err("not a full path".into());
    }
    match room(&[file]) {
        Room::Yes => system::put(file),
        Room::None => Err(NO_TRASH.into()),
        Room::Off => Err("trash is off".into()),
        Room::Full => Err("trash is full".into()),
        Room::Long => Err("path is too long".into()),
    }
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

    pub fn room(files: &[&Path]) -> Room {
        match files.iter().all(|f| has(f)) {
            true => Room::Yes,
            false => Room::None,
        }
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
    use crate::count::Count;
    use crate::names;
    use crate::rules::Rules;
    use std::collections::HashMap;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Mutex, MutexGuard};
    use std::time::Instant;
    use windows::Win32::Foundation::{
        E_ABORT, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS,
        S_OK, WIN32_ERROR,
    };
    use windows::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
        CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_DWORD, RegCloseKey,
        RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
    };
    use windows::Win32::UI::Shell::{
        FILEOPERATION_FLAGS, FOF_NO_UI, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation,
        IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
        SHCreateItemFromParsingName, SHQUERYRBINFO, SHQueryRecycleBinW, SIGDN_FILESYSPATH,
        TSF_DELETE_RECYCLE_IF_POSSIBLE,
    };
    use windows_core::{HRESULT, PCWSTR, Ref, Result as Win, implement};

    const FIXED: u32 = 3; // DRIVE_FIXED

    fn wide(p: &Path) -> Vec<u16> {
        let all: Vec<u16> = p.as_os_str().encode_wide().collect();
        names::plain(&all).into_iter().chain([0]).collect()
    }

    /// Where the disk of this file begins, if it is one with a recycle bin. Network drives, memory cards and
    /// sticks have none; Windows deletes there for good. A disk without a letter, shown as a folder of another
    /// one, may have one, but which one that is and how it is set would be a guess.
    fn root(file: &Path) -> Option<[u16; 261]> {
        let name = wide(file);
        if !names::on_drive(&name) {
            return None;
        }
        let mut root = [0u16; 261];
        // SAFETY: the name ends with a zero, and the buffers live through the calls.
        unsafe {
            GetVolumePathNameW(PCWSTR(name.as_ptr()), &mut root).ok()?;
            (names::is_drive(&root) && GetDriveTypeW(PCWSTR(root.as_ptr())) == FIXED)
                .then_some(root)
        }
    }

    /// How often [`used`] has asked.
    static ASKED: AtomicU32 = AtomicU32::new(0);
    pub fn asked() -> u32 {
        ASKED.load(Ordering::Relaxed)
    }

    /// How many bytes are in the bin of this disk.
    fn used(root: &[u16; 261]) -> Option<u64> {
        ASKED.fetch_add(1, Ordering::Relaxed);
        let mut info = SHQUERYRBINFO {
            cbSize: size_of::<SHQUERYRBINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: the name ends with a zero, and both live through the call.
        unsafe { SHQueryRecycleBinW(PCWSTR(root.as_ptr()), &mut info) }.ok()?;
        u64::try_from(info.i64Size).ok()
    }

    fn zero(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// `Ok(None)`: not set. `Err`: it is there, but not as it should be.
    fn number(at: HKEY, key: &str, name: &str) -> Result<Option<u32>, ()> {
        let (key, name) = (zero(key), zero(name));
        let (mut v, mut size) = (0u32, 4u32);
        // SAFETY: both names end with a zero, and `size` is the size of `v`.
        let e = unsafe {
            RegGetValueW(
                at,
                PCWSTR(key.as_ptr()),
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some((&raw mut v).cast()),
                Some(&mut size),
            )
        };
        match e {
            ERROR_SUCCESS => Ok(Some(v)),
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
            _ => Err(()),
        }
    }

    /// The names of the keys inside.
    fn inside(key: &str) -> Result<Vec<String>, ()> {
        let name = zero(key);
        let mut h = HKEY::default();
        let mut all = Vec::new();
        // SAFETY: the name ends with a zero, the buffer is as long as it says, and the key is closed once.
        unsafe {
            match RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(name.as_ptr()),
                None,
                KEY_READ,
                &mut h,
            ) {
                ERROR_SUCCESS => {}
                ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => return Ok(all),
                _ => return Err(()),
            }
            let end = loop {
                let mut b = [0u16; 256];
                let mut n = b.len() as u32;
                let out = windows_core::PWSTR(b.as_mut_ptr());
                let e: WIN32_ERROR = RegEnumKeyExW(
                    h,
                    all.len() as u32,
                    Some(out),
                    &mut n,
                    None,
                    None,
                    None,
                    None,
                );
                if e != ERROR_SUCCESS {
                    break e;
                }
                all.push(String::from_utf16_lossy(b.get(..n as usize).unwrap_or(&[])));
            };
            let _ = RegCloseKey(h);
            (end == ERROR_NO_MORE_ITEMS).then_some(all).ok_or(())
        }
    }

    /// `{…}` of the disk: its settings are kept under that name.
    fn id(root: &[u16; 261]) -> Option<String> {
        let mut b = [0u16; 64];
        // SAFETY: the name ends with a zero, and the buffer lives through the call.
        unsafe { GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut b) }.ok()?;
        let s = String::from_utf16_lossy(&b);
        let (from, to) = (s.find('{')?, s.find('}')?);
        s.get(from..=to).map(str::to_string)
    }

    /// All there is to know about how the bin of this disk is set. `None` if any of it cannot be read.
    fn rules(root: &[u16; 261], id: &str) -> Option<Rules> {
        const BIN: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket";
        const POLICY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
        let mut r = Rules::default();
        for at in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            r.off |= number(at, POLICY, "NoRecycleFiles").ok()?.unwrap_or(0) != 0;
            r.percent.extend(number(at, POLICY, "RecycleBinSize").ok()?);
        }
        // Folders such as Pictures have settings of their own if they were moved elsewhere. Which file is in
        // which of them does not matter: the strictest counts for all.
        let folders = inside(&format!(r"{BIN}\KnownFolder")).ok()?;
        let folders = folders.iter().map(|f| format!(r"{BIN}\KnownFolder\{f}"));
        for key in folders {
            r.off |= number(HKEY_CURRENT_USER, &key, "NukeOnDelete")
                .ok()?
                .unwrap_or(0)
                != 0;
            r.folders
                .extend(number(HKEY_CURRENT_USER, &key, "MaxCapacity").ok()?);
        }
        let key = format!(r"{BIN}\Volume\{id}");
        r.off |= number(HKEY_CURRENT_USER, &key, "NukeOnDelete")
            .ok()?
            .unwrap_or(0)
            != 0;
        r.cap = number(HKEY_CURRENT_USER, &key, "MaxCapacity").ok()?;
        // what this user may use, which is less than the disk if there is a quota
        // SAFETY: the name ends with a zero, and the number lives through the call.
        unsafe { GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), None, Some(&mut r.disk), None) }
            .ok()?;
        Some(r)
    }

    struct Bin {
        /// The smallest size since this program started. Windows reads the size once for each program and goes by
        /// that, even if the user makes the bin larger meanwhile.
        most: u64,
        count: Count,
    }

    /// By the names of the disks, see [`id`].
    static BINS: Mutex<Option<HashMap<String, Bin>>> = Mutex::new(None);

    fn bins() -> MutexGuard<'static, Option<HashMap<String, Bin>>> {
        BINS.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// How the bin of this disk is set, and what is remembered about it.
    fn look<T>(root: &[u16; 261], then: impl FnOnce(&Rules, &mut Bin) -> T) -> Option<T> {
        let id = id(root)?;
        let r = rules(root, &id)?;
        let mut all = bins();
        let bin = all.get_or_insert_default().entry(id).or_insert(Bin {
            most: u64::MAX,
            count: Count::default(),
        });
        bin.most = r.cap().min(bin.most);
        Some(then(&r, bin))
    }

    pub fn begin() {
        for b in bins().iter_mut().flat_map(HashMap::values_mut) {
            b.count.forget();
        }
    }

    pub fn has(file: &Path) -> bool {
        let Some(root) = root(file) else {
            return false;
        };
        // before Windows looks for the first time, see `Bin`
        let _ = look(&root, |_, _| ());
        used(&root).is_some()
    }

    pub fn room(files: &[&Path]) -> Room {
        // Asked about by its ordinary name, this would be another file. Such files are left out long before.
        if files.iter().any(|f| ends_badly(f)) {
            return Room::Off;
        }
        // `root` could not tell either, so this comes first; about the disk, its own name is enough
        if let Some(name) = files.iter().map(|f| wide(f)).find(|n| names::too_long(n)) {
            let disk = String::from_utf16_lossy(name.get(..3).unwrap_or(&[]));
            return match root(Path::new(&disk)) {
                Some(_) => Room::Long,
                None => Room::None,
            };
        }
        let mut roots = files.iter().map(|f| root(f));
        let Some(Some(root)) = roots.next() else {
            return Room::None;
        };
        // photo and movie are in one folder
        if !roots.all(|r| r == Some(root)) {
            return Room::Off;
        }
        let sizes = files.iter().map(|f| f.symlink_metadata().map(|m| m.len()));
        let Ok(sizes) = sizes.collect::<Result<Vec<_>, _>>() else {
            return Room::Off;
        };
        look(&root, |rules, bin| {
            let ask = || used(&root);
            bin.count.room(rules, bin.most, &sizes, Instant::now, ask)
        })
        .unwrap_or(Room::Off)
    }

    pub fn space(going: &[(PathBuf, u64, u64)]) -> Space {
        let mut disks: HashMap<[u16; 261], (u64, u64)> = HashMap::new();
        let mut worst = Space::Enough;
        for (folder, bytes, files) in going {
            let Some(root) = root(folder) else {
                continue;
            };
            let d = disks.entry(root).or_default();
            *d = (d.0.saturating_add(*bytes), d.1.saturating_add(*files));
        }
        for (root, (bytes, files)) in disks {
            let used = used(&root);
            let here = look(&root, |rules, bin| {
                rules.space(used, bytes, files, bin.most)
            });
            worst = worst.max(here.unwrap_or(Space::Unknown));
        }
        worst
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
        let size = file.symlink_metadata().map(|m| m.len());
        let id = root(file).and_then(|r| id(&r));
        let said = recycle(file);
        // anything but a clear yes: Windows is asked again before the next one
        match (&said, size, id) {
            (Ok(Some(_)), Ok(size), Some(id)) => {
                if let Some(b) = bins().as_mut().and_then(|all| all.get_mut(&id)) {
                    b.count.moved(size);
                }
            }
            _ => begin(),
        }
        said
    }

    fn recycle(file: &Path) -> Result<Option<PathBuf>, String> {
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
    pub fn room(_: &[&Path]) -> Room {
        Room::None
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
