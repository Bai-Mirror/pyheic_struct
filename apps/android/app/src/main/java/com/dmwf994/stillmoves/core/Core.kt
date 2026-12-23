package com.dmwf994.stillmoves.core

import org.json.JSONObject
import java.io.File

/** What the core says about one file, in the words of `stillmoves.h`. */
data class Info(val kind: String, val container: String, val contentId: String?, val issue: Failure?, val make: String? = null) {
    /** A photo with a clip inside that can be taken out. */
    val hasClip get() = kind.startsWith("samsung_") || kind.startsWith("android_")

    /**
     * A motion photo of another maker (Xiaomi, Google, ...), which the first release leaves alone. Samsung's trailer
     * makes it "samsung_" even if the photo does not say who made it. The same rule as the desktop app's.
     */
    val otherMaker get() = kind.startsWith("android_") && make?.trim().equals("samsung", ignoreCase = true).not()
}

data class Failure(val code: String, val message: String)

/** One entry of "dropped" or "hints". */
data class Note(val code: String, val detail: String, val important: Boolean)

data class Conversion(val result: String, val keepOriginal: Boolean, val dropped: List<Note>, val hints: List<Note>)

class CoreException(val failure: Failure) : Exception("${failure.code}: ${failure.message}")

/** The core as the app uses it. A seam for tests; [NativeCore] is the real one. */
interface CoreApi {
    fun inspect(file: File): Info
    fun toIphone(photo: File, stillOut: File, videoOut: File): Conversion
    fun toSamsung(still: File, video: File, out: File): Conversion
    fun removeLeftovers(folder: File, olderThanSeconds: Long)
}

object NativeCore : CoreApi {
    override fun inspect(file: File): Info {
        val o = answer(Native.inspectFile(file.path))
        val issue = o.optJSONObject("issue")?.let { Failure(it.optString("code"), it.optString("message")) }
        return Info(o.optString("kind"), o.optString("container"), if (o.isNull("content_id")) null else o.optString("content_id"), issue,
            if (o.isNull("make")) null else o.optString("make"))
    }

    override fun toIphone(photo: File, stillOut: File, videoOut: File): Conversion =
        conversion(Native.toIphone(photo.path, stillOut.path, videoOut.path, null, -1))

    override fun toSamsung(still: File, video: File, out: File): Conversion =
        conversion(Native.toSamsung(still.path, video.path, out.path, false, -1))

    override fun removeLeftovers(folder: File, olderThanSeconds: Long) {
        runCatching { Native.removeLeftovers(folder.path, olderThanSeconds) }
    }

    private fun conversion(text: String): Conversion = parseConversion(answer(text))
}

/** Unpack the bridge's envelope; throw the core's failure when the number is not 0. */
internal fun answer(text: String?): JSONObject {
    val env = try { JSONObject(text ?: "") } catch (e: Exception) {
        throw CoreException(Failure("internal", "unreadable answer"))
    }
    val n = env.optInt("n", 101)
    val r = env.optJSONObject("r")
    if (n != 0) throw CoreException(Failure(r?.optString("code") ?: "internal", r?.optString("message") ?: "error $n"))
    return r ?: throw CoreException(Failure("internal", "empty answer"))
}

internal fun parseConversion(o: JSONObject): Conversion {
    fun notes(key: String) = o.optJSONArray(key)?.let { a ->
        (0 until a.length()).map { i -> a.getJSONObject(i).let { Note(it.optString("code"), it.optString("detail"), it.optBoolean("important")) } }
    } ?: emptyList()
    return Conversion(o.optString("result"), o.optBoolean("keep_original"), notes("dropped"), notes("hints"))
}
