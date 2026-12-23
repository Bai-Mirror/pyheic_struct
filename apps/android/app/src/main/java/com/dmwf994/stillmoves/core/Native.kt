package com.dmwf994.stillmoves.core

/** The JNI bridge (jni/src/lib.rs). Every call returns `{"n":<error number>,"r":<core JSON or null>}`; see [Core]. */
object Native {
    init {
        System.loadLibrary("stillmoves_jni")
    }

    @JvmStatic external fun inspectFile(path: String): String
    @JvmStatic external fun inspectVideoFile(path: String): String
    @JvmStatic external fun toIphone(photo: String, stillOut: String, videoOut: String, contentId: String?, stillTimeUs: Long): String
    @JvmStatic external fun toSamsung(still: String, video: String, out: String, allowMismatch: Boolean, stillTimeUs: Long): String
    @JvmStatic external fun removeLeftovers(folder: String, olderThanSeconds: Long): String
}
