//! C interface; see `include/stillmoves.h`. This is the only crate that contains unsafe code.
//!
//! Callers must pass valid pointers: texts end with a zero byte, buffers have at least the given length.
#![allow(clippy::missing_safety_doc)]
use motion_core::{Error, ToIphone, ToSamsung, json};
use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

enum Failure {
    Core(Error),
    BadArgument,
}
impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        Failure::Core(e)
    }
}

/// Run `work`, hand its text to the caller and turn every outcome, even a panic, into a number.
unsafe fn answer(out: *mut *mut c_char, work: impl FnOnce() -> Result<String, Failure>) -> i32 {
    let fixed = |code: &str, message: &str| {
        format!(
            "{{\"code\":{},\"message\":{}}}",
            json::string(code),
            json::string(message)
        )
    };
    let (number, text) = match catch_unwind(AssertUnwindSafe(work)) {
        Ok(Ok(t)) => (0, t),
        Ok(Err(Failure::Core(e))) => (e.number(), json::error(&e)),
        Ok(Err(Failure::BadArgument)) => (
            100,
            fixed("bad_argument", "a required argument is NULL or not UTF-8"),
        ),
        Err(_) => (101, fixed("internal", "unexpected failure")),
    };
    if !out.is_null() {
        // the texts are JSON, so they cannot contain a zero byte
        let p = CString::new(text).map_or(std::ptr::null_mut(), CString::into_raw);
        // SAFETY: the caller passed a valid place for one pointer
        unsafe { out.write(p) };
    }
    number
}

unsafe fn text<'a>(p: *const c_char) -> Result<&'a str, Failure> {
    if p.is_null() {
        return Err(Failure::BadArgument);
    }
    // SAFETY: not NULL, and the caller promises a zero-terminated text
    unsafe { CStr::from_ptr(p) }
        .to_str()
        .map_err(|_| Failure::BadArgument)
}

unsafe fn path<'a>(p: *const c_char) -> Result<&'a Path, Failure> {
    unsafe { text(p) }.map(Path::new)
}

unsafe fn data<'a>(p: *const u8, len: usize) -> Result<&'a [u8], Failure> {
    match (p.is_null(), len) {
        (_, 0) => Ok(&[]),
        (true, _) => Err(Failure::BadArgument),
        // SAFETY: not NULL, and the caller promises `len` readable bytes
        _ if len <= isize::MAX as usize => Ok(unsafe { std::slice::from_raw_parts(p, len) }),
        _ => Err(Failure::BadArgument),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sm_inspect_file(file: *const c_char, json: *mut *mut c_char) -> i32 {
    unsafe {
        answer(json, || {
            Ok(motion_core::inspect_file(path(file)?)?.to_json())
        })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sm_inspect(p: *const u8, len: usize, json: *mut *mut c_char) -> i32 {
    unsafe { answer(json, || Ok(motion_core::inspect(data(p, len)?).to_json())) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sm_inspect_quick(
    head: *const u8,
    head_len: usize,
    tail: *const u8,
    tail_len: usize,
    total: u64,
    json: *mut *mut c_char,
) -> i32 {
    unsafe {
        answer(json, || {
            let (h, t) = (data(head, head_len)?, data(tail, tail_len)?);
            Ok(motion_core::inspect_quick(h, t, total).to_json())
        })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sm_inspect_video_file(file: *const c_char, json: *mut *mut c_char) -> i32 {
    unsafe {
        answer(json, || {
            Ok(motion_core::inspect_video_file(path(file)?)?.to_json())
        })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sm_to_iphone_file(
    photo: *const c_char,
    still_out: *const c_char,
    video_out: *const c_char,
    content_id: *const c_char,
    still_time_us: i64,
    json: *mut *mut c_char,
) -> i32 {
    unsafe {
        answer(json, || {
            let options = ToIphone {
                content_id: if content_id.is_null() {
                    None
                } else {
                    Some(text(content_id)?.into())
                },
                still_time_us: u64::try_from(still_time_us).ok(),
            };
            let (p, s, v) = (path(photo)?, path(still_out)?, path(video_out)?);
            let w = motion_core::to_iphone_file(p, s, v, &options)?;
            Ok(format!("{{{}}}", w.json_fields()))
        })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sm_to_samsung_file(
    still: *const c_char,
    video: *const c_char,
    out: *const c_char,
    allow_mismatch: bool,
    still_time_us: i64,
    json: *mut *mut c_char,
) -> i32 {
    unsafe {
        answer(json, || {
            let options = ToSamsung {
                allow_mismatch,
                still_time_us: u64::try_from(still_time_us).ok(),
            };
            let w = motion_core::to_samsung_file(path(still)?, path(video)?, path(out)?, &options)?;
            Ok(format!("{{{}}}", w.json_fields()))
        })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sm_remove_leftovers(
    folder: *const c_char,
    older_than_seconds: u64,
    json: *mut *mut c_char,
) -> i32 {
    unsafe {
        answer(json, || {
            let age = std::time::Duration::from_secs(older_than_seconds);
            let n = motion_core::remove_leftovers(path(folder)?, age)?;
            Ok(format!("{{\"deleted\":{n}}}"))
        })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sm_free_text(text: *mut c_char) {
    if !text.is_null() {
        // SAFETY: only texts handed out by `answer` may be passed in
        drop(unsafe { CString::from_raw(text) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take(p: *mut c_char) -> String {
        let s = unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_string();
        unsafe { sm_free_text(p) };
        s
    }

    #[test]
    fn results_and_errors_reach_the_caller() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../examples/");
        let c = |s: String| CString::new(s).unwrap();
        let file = c(format!("{dir}samsung.heic"));
        let mut out = std::ptr::null_mut();
        assert_eq!(unsafe { sm_inspect_file(file.as_ptr(), &mut out) }, 0);
        assert!(take(out).contains("\"kind\":\"samsung_heic\""));

        let still = c(format!("{dir}apple.HEIC"));
        let n = unsafe {
            sm_to_iphone_file(
                still.as_ptr(),
                c"/nonexistent/a".as_ptr(),
                c"/nonexistent/b".as_ptr(),
                std::ptr::null(),
                -1,
                &mut out,
            )
        };
        assert_eq!(n, 4);
        assert!(take(out).contains("not_motion_photo"));

        assert_eq!(unsafe { sm_inspect_file(std::ptr::null(), &mut out) }, 100);
        take(out);
        assert_eq!(
            unsafe { sm_inspect(std::ptr::null(), 0, std::ptr::null_mut()) },
            0
        );
    }
}
