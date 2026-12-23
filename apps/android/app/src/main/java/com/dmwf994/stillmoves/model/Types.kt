package com.dmwf994.stillmoves.model

import com.dmwf994.stillmoves.core.Note
import org.json.JSONArray
import org.json.JSONObject

enum class Dir(val key: String) {
    /** Samsung motion photo in, iPhone Live Photo (two files) out. */
    ToIphone("to_iphone"),

    /** iPhone Live Photo (two files) in, Samsung motion photo out. */
    ToSamsung("to_samsung");

    companion object {
        fun of(key: String?) = entries.firstOrNull { it.key == key } ?: ToIphone
    }
}

/** A file the person chose. [uri] is a content:// (or, in tests, file://) address; the original is only ever read. */
data class Picked(val uri: String, val name: String, val size: Long, val mime: String?) {
    val kind: FileKind get() = kindOf(name, mime)
    val stem: String get() = stemOf(name)
}

enum class FileKind { Photo, Video, Other }

enum class Role { Photo, Video }

/** A file we wrote in our own folder. [saved] says it was also written to Pictures/照样. */
data class OutFile(val path: String, val name: String, val role: Role, val size: Long, val savedAs: String? = null)

/**
 * The outcome for one photo (to iPhone) or one pair (to Samsung). A failure keeps its [sources] so that
 * it can be tried again or replaced.
 */
data class ItemResult(
    val id: String,
    val stem: String,
    val sources: List<Picked>,
    val ok: Boolean,
    val failCode: String? = null,
    val failMessage: String? = null,
    val outputs: List<OutFile> = emptyList(),
    val keepOriginal: Boolean = false,
    val dropped: List<Note> = emptyList(),
    val hints: List<Note> = emptyList(),
) {
    val saved: Boolean get() = ok && outputs.isNotEmpty() && outputs.all { it.savedAs != null }
    val bytes: Long get() = outputs.sumOf { it.size }
}

enum class Phase { Idle, Converting }

/** Everything that survives the app being killed. */
data class Session(
    val dir: Dir = Dir.ToIphone,
    val files: List<Picked> = emptyList(),
    val results: List<ItemResult> = emptyList(),
    val phase: Phase = Phase.Idle,
    val job: String = "",
    val total: Int = 0,
    /** How often this run was taken up again after a restart without getting one piece further. */
    val resumes: Int = 0,
)

// ---- file names ----

private val photoExt = setOf("heic", "heif", "jpg", "jpeg")
private val videoExt = setOf("mov", "mp4", "m4v")

fun extOf(name: String): String = name.substringAfterLast('.', "").lowercase()

fun stemOf(name: String): String = if ('.' in name) name.substringBeforeLast('.') else name

fun kindOf(name: String, mime: String?): FileKind {
    val m = mime?.lowercase().orEmpty()
    val e = extOf(name)
    return when {
        e in photoExt -> FileKind.Photo
        e in videoExt -> FileKind.Video
        m.startsWith("image/") -> FileKind.Photo
        m.startsWith("video/") -> FileKind.Video
        else -> FileKind.Other
    }
}

/** The part of a name that is the same for the two halves of one Live Photo. IMG_E5131 (edited) pairs with IMG_5131.MOV. */
fun pairKey(stem: String): String = stem.lowercase().replace(Regex("^(img_)e(\\d+)"), "$1$2")

/** A name that is safe in our own folders and in MediaStore. */
fun safeStem(stem: String): String {
    val s = stem.map { if (it.code < 32 || it in "/\\:*?\"<>|") '_' else it }.joinToString("").trim().trim('.')
    return clip(s, STEM_CHARS, STEM_BYTES).ifEmpty { "photo" }
}

/** A file name may hold 255 bytes; this leaves room for a suffix and the extension. */
private const val STEM_CHARS = 100
private const val STEM_BYTES = 200

/** The longest start of [s] within both limits, never cutting a character in two. */
private fun clip(s: String, chars: Int, bytes: Int): String {
    var t = s.take(chars)
    while (t.isNotEmpty() && (t.last().isHighSurrogate() || t.toByteArray().size > bytes)) t = t.dropLast(1)
    return t
}

/**
 * [stem], or with _2, _3, ... if it is taken (compared as the file system will: case ignored). The stem is shortened
 * to make room for the number, so that a very long name cannot swallow it and be "taken" for ever.
 */
fun uniqueStem(stem: String, taken: Collection<String>): String {
    val used = taken.mapTo(HashSet()) { safeStem(it).lowercase() }
    val base = safeStem(stem)
    if (base.lowercase() !in used) return stem
    var n = 2
    while (true) {
        val end = "_${n++}"
        val s = clip(base, STEM_CHARS - end.length, STEM_BYTES - end.length) + end
        if (s.lowercase() !in used) return s
    }
}

// ---- JSON of the session ----

/** The text under [k], or null if it is absent or JSON null. (optString says "null" for a JSON null on Android; the JVM library says "".) */
private fun JSONObject.str(k: String): String? = if (isNull(k)) null else optString(k).ifEmpty { null }

private fun Picked.toJson() = JSONObject().put("uri", uri).put("name", name).put("size", size).put("mime", mime ?: JSONObject.NULL)
private fun pickedOf(o: JSONObject) = Picked(o.getString("uri"), o.getString("name"), o.optLong("size", -1), o.str("mime"))
private fun Note.toJson() = JSONObject().put("code", code).put("detail", detail).put("important", important)
private fun noteOf(o: JSONObject) = Note(o.optString("code"), o.optString("detail"), o.optBoolean("important"))
private fun OutFile.toJson() = JSONObject().put("path", path).put("name", name).put("role", role.name).put("size", size).put("savedAs", savedAs ?: JSONObject.NULL)
private fun outOf(o: JSONObject) = OutFile(o.getString("path"), o.getString("name"), Role.valueOf(o.getString("role")), o.optLong("size"), o.str("savedAs"))

private fun <T> JSONArray?.mapAll(f: (JSONObject) -> T): List<T> = if (this == null) emptyList() else (0 until length()).mapNotNull { runCatching { f(getJSONObject(it)) }.getOrNull() }

private fun ItemResult.toJson() = JSONObject()
    .put("id", id).put("stem", stem).put("ok", ok).put("failCode", failCode ?: JSONObject.NULL).put("failMessage", failMessage ?: JSONObject.NULL)
    .put("keepOriginal", keepOriginal)
    .put("sources", JSONArray(sources.map { it.toJson() })).put("outputs", JSONArray(outputs.map { it.toJson() }))
    .put("dropped", JSONArray(dropped.map { it.toJson() })).put("hints", JSONArray(hints.map { it.toJson() }))

private fun resultOf(o: JSONObject) = ItemResult(
    id = o.getString("id"), stem = o.getString("stem"), sources = o.optJSONArray("sources").mapAll(::pickedOf), ok = o.getBoolean("ok"),
    failCode = o.str("failCode"), failMessage = o.str("failMessage"),
    outputs = o.optJSONArray("outputs").mapAll(::outOf), keepOriginal = o.optBoolean("keepOriginal"),
    dropped = o.optJSONArray("dropped").mapAll(::noteOf), hints = o.optJSONArray("hints").mapAll(::noteOf),
)

fun Session.toJson(): String = JSONObject()
    .put("v", 1).put("dir", dir.key).put("phase", phase.name).put("job", job).put("total", total).put("resumes", resumes)
    .put("files", JSONArray(files.map { it.toJson() })).put("results", JSONArray(results.map { it.toJson() }))
    .toString()

/** Null if the text is not a session we wrote. */
fun sessionOf(text: String): Session? = try {
    val o = JSONObject(text)
    if (o.optInt("v") != 1) null else Session(
        dir = Dir.of(o.optString("dir")), files = o.optJSONArray("files").mapAll(::pickedOf), results = o.optJSONArray("results").mapAll(::resultOf),
        phase = Phase.entries.firstOrNull { it.name == o.optString("phase") } ?: Phase.Idle, job = o.optString("job"), total = o.optInt("total"), resumes = o.optInt("resumes"),
    )
} catch (e: Exception) { null }
