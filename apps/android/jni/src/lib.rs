//! JNI bridge for `com.dmwf994.stillmoves.core.Native`. It only moves texts across: every function returns
//! `{"n":<error number, 0 = done>,"r":<the core's JSON text, or null>}` and the Kotlin side takes it from there.
//! The conversions themselves are the core's (`motion-ffi`), called unchanged.
use jni::JNIEnv;
use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jlong, jstring, JNI_TRUE};
use std::ffi::{CStr, CString, c_char};
use std::ptr;

/// A Java text as a C text; `None` for null (or a text with a zero byte), which the core answers with error 100.
fn text(env: &mut JNIEnv, s: &JString) -> Option<CString> {
    if s.is_null() {
        return None;
    }
    let s: String = env.get_string(s).ok()?.into();
    CString::new(s).ok()
}

fn raw(s: &Option<CString>) -> *const c_char {
    s.as_ref().map_or(ptr::null(), |c| c.as_ptr())
}

fn reply(env: &mut JNIEnv, code: i32, out: *mut c_char) -> jstring {
    let body = if out.is_null() {
        "null".to_string()
    } else {
        // SAFETY: the core wrote a zero-terminated text there and we free it exactly once
        let s = unsafe { CStr::from_ptr(out) }.to_string_lossy().into_owned();
        unsafe { stillmoves::sm_free_text(out) };
        s
    };
    let full = format!("{{\"n\":{code},\"r\":{body}}}");
    env.new_string(full).map_or(ptr::null_mut(), |s| s.into_raw())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dmwf994_stillmoves_core_Native_inspectFile(
    mut env: JNIEnv,
    _class: JClass,
    file: JString,
) -> jstring {
    let file = text(&mut env, &file);
    let mut out: *mut c_char = ptr::null_mut();
    // SAFETY: valid zero-terminated texts or NULL, and a place for one pointer
    let n = unsafe { stillmoves::sm_inspect_file(raw(&file), &mut out) };
    reply(&mut env, n, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dmwf994_stillmoves_core_Native_inspectVideoFile(
    mut env: JNIEnv,
    _class: JClass,
    file: JString,
) -> jstring {
    let file = text(&mut env, &file);
    let mut out: *mut c_char = ptr::null_mut();
    // SAFETY: as above
    let n = unsafe { stillmoves::sm_inspect_video_file(raw(&file), &mut out) };
    reply(&mut env, n, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dmwf994_stillmoves_core_Native_toIphone(
    mut env: JNIEnv,
    _class: JClass,
    photo: JString,
    still_out: JString,
    video_out: JString,
    content_id: JString,
    still_time_us: jlong,
) -> jstring {
    let (photo, still_out, video_out) = (
        text(&mut env, &photo),
        text(&mut env, &still_out),
        text(&mut env, &video_out),
    );
    let content_id = text(&mut env, &content_id);
    let mut out: *mut c_char = ptr::null_mut();
    // SAFETY: as above; a NULL content_id means "derive one"
    let n = unsafe {
        stillmoves::sm_to_iphone_file(
            raw(&photo),
            raw(&still_out),
            raw(&video_out),
            raw(&content_id),
            still_time_us,
            &mut out,
        )
    };
    reply(&mut env, n, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dmwf994_stillmoves_core_Native_toSamsung(
    mut env: JNIEnv,
    _class: JClass,
    still: JString,
    video: JString,
    out_file: JString,
    allow_mismatch: jboolean,
    still_time_us: jlong,
) -> jstring {
    let (still, video, out_file) = (
        text(&mut env, &still),
        text(&mut env, &video),
        text(&mut env, &out_file),
    );
    let mut out: *mut c_char = ptr::null_mut();
    // SAFETY: as above
    let n = unsafe {
        stillmoves::sm_to_samsung_file(
            raw(&still),
            raw(&video),
            raw(&out_file),
            allow_mismatch == JNI_TRUE,
            still_time_us,
            &mut out,
        )
    };
    reply(&mut env, n, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_dmwf994_stillmoves_core_Native_removeLeftovers(
    mut env: JNIEnv,
    _class: JClass,
    folder: JString,
    older_than_seconds: jlong,
) -> jstring {
    let folder = text(&mut env, &folder);
    let mut out: *mut c_char = ptr::null_mut();
    // SAFETY: as above
    let n = unsafe {
        stillmoves::sm_remove_leftovers(raw(&folder), older_than_seconds.max(0) as u64, &mut out)
    };
    reply(&mut env, n, out)
}
