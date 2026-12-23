package com.dmwf994.stillmoves.work

import android.content.ContentResolver
import android.content.ContentUris
import android.database.Cursor
import android.os.Build
import android.os.Bundle
import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.os.StatFs
import android.provider.MediaStore
import com.dmwf994.stillmoves.model.ItemResult
import com.dmwf994.stillmoves.model.OutFile
import com.dmwf994.stillmoves.model.Role
import com.dmwf994.stillmoves.model.extOf
import java.io.File
import java.io.IOException
import java.security.MessageDigest

/** What was written does not match what we meant to write. The half-written file has been deleted. */
class VerifyException(val name: String) : IOException("written file differs: $name")

/**
 * Saves converted files to Pictures/照样 through MediaStore. A file is invisible to other apps (IS_PENDING) until it
 * has been written, read back and compared with the original; only then is it made public. Needs no permission.
 */
class Saver(private val ctx: Context) {
    /** For tests: called each time a file has become visible. */
    internal var onPublished: (OutFile) -> Unit = {}

    private val resolver: ContentResolver get() = ctx.contentResolver

    /**
     * Delete the invisible half-written files a killed save left in our folder, ours only: still pending, and made by
     * this app. Without this the system keeps them for about a week, where they take room nobody can see. Files being
     * written right now are left alone. Returns how many were deleted.
     */
    fun removeLeftovers(): Int {
        var n = 0
        for (role in Role.entries) runCatching {
            val c = collection(role)
            val where = "${MediaStore.MediaColumns.RELATIVE_PATH}=? AND ${MediaStore.MediaColumns.OWNER_PACKAGE_NAME}=? AND ${MediaStore.MediaColumns.IS_PENDING}=1"
            pendingQuery(c, where, arrayOf("$FOLDER/", ctx.packageName)).use { found ->
                while (found != null && found.moveToNext()) {
                    val uri = ContentUris.withAppendedId(c, found.getLong(0))
                    if (uri !in writing) n += resolver.delete(uri, null, null)
                }
            }
        }
        return n
    }

    /** A query that sees our own pending files too, which a plain one leaves out. */
    @Suppress("DEPRECATION")
    private fun pendingQuery(c: Uri, where: String, args: Array<String>): Cursor? {
        val columns = arrayOf(MediaStore.MediaColumns._ID)
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) resolver.query(c, columns, Bundle().apply {
            putString(ContentResolver.QUERY_ARG_SQL_SELECTION, where)
            putStringArray(ContentResolver.QUERY_ARG_SQL_SELECTION_ARGS, args)
            putInt(MediaStore.QUERY_ARG_MATCH_PENDING, MediaStore.MATCH_INCLUDE)
        }, null) else resolver.query(MediaStore.setIncludePending(c), columns, where, args, null)
    }

    fun freeBytes(): Long = StatFs(Environment.getExternalStorageDirectory().path).availableBytes

    /**
     * Save every file of [item]. All of them are written and compared while still invisible, the movie first, and only
     * then made public, the movie first again: a photo that can be seen always has its movie.
     *
     * The two keep one name. MediaStore renames on its own, when a file is made public, if another app's file that we
     * cannot see has the name ("x (1).HEIC" next to "x.MOV"); then both are taken back and saved under the next name.
     * (Renaming instead does not work: MediaStore turns a renamed movie into "x (1).MOV.mp4".)
     * On any failure the files of this item are deleted again.
     */
    fun save(item: ItemResult): ItemResult {
        val order = item.outputs.sortedBy { if (it.role == Role.Video) 0 else 1 }
        var stem = freeStem(item)
        var next = 1
        while (true) {
            val written = LinkedHashMap<OutFile, Uri>()
            var kept = false
            try {
                for (o in order) written[o] = write(o, stem + "." + ext(o))
                for ((o, uri) in written) {
                    publish(o, uri)
                    onPublished(o)
                }
                val names = written.mapValues { nameOf(it.value) }
                if (names.values.mapTo(HashSet()) { it.substringBeforeLast('.') }.size == 1) {
                    kept = true
                    return item.copy(outputs = item.outputs.map { it.copy(savedAs = names.getValue(it)) })
                }
            } finally {
                writing -= written.values.toSet()
                if (!kept) written.values.forEach { runCatching { resolver.delete(it, null, null) } }
            }
            do {
                if (next > 50) throw IOException("no common name for ${item.stem}")
                stem = "${item.stem} (${next++})"
            } while (item.outputs.any { exists(it, stem + "." + ext(it)) })
        }
    }

    private fun nameOf(uri: Uri): String =
        resolver.query(uri, arrayOf(MediaStore.MediaColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null }
            ?: throw IOException("the saved file is gone")

    /** A name under which none of the item's files exists yet, so that the two files of a pair keep the same name. */
    private fun freeStem(item: ItemResult): String {
        var n = 1
        while (n < 1000) {
            val stem = if (n == 1) item.stem else "${item.stem} ($n)"
            if (item.outputs.none { exists(it, stem + "." + ext(it)) }) return stem
            n++
        }
        return item.stem + "_" + System.currentTimeMillis()
    }

    /** The extension as the core wrote it (HEIC and MOV for an iPhone, heic for a Samsung): its case is part of the convention. */
    private fun ext(o: OutFile) = o.name.substringAfterLast('.')

    private fun collection(role: Role): Uri = if (role == Role.Video)
        MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
    else MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)

    private fun exists(o: OutFile, name: String): Boolean =
        resolver.query(collection(o.role), arrayOf(MediaStore.MediaColumns._ID),
            "${MediaStore.MediaColumns.DISPLAY_NAME}=? AND ${MediaStore.MediaColumns.RELATIVE_PATH}=?", arrayOf(name, "$FOLDER/"), null)
            ?.use { it.count > 0 } ?: false

    private fun mimeOf(name: String) = when (extOf(name)) {
        "heic", "heif" -> "image/heic"
        "jpg", "jpeg" -> "image/jpeg"
        "mov" -> "video/quicktime"
        else -> "application/octet-stream"
    }

    /** Write one file, still invisible to others, and compare what the store holds with it. */
    private fun write(o: OutFile, name: String): Uri {
        val src = File(o.path)
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, name)
            put(MediaStore.MediaColumns.MIME_TYPE, mimeOf(name))
            put(MediaStore.MediaColumns.RELATIVE_PATH, FOLDER)
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val uri = resolver.insert(collection(o.role), values) ?: throw IOException("MediaStore refused $name")
        writing += uri
        try {
            val pfd = resolver.openFileDescriptor(uri, "w") ?: throw IOException("cannot open $name")
            ParcelFileDescriptor.AutoCloseOutputStream(pfd).use { out ->
                src.inputStream().use { it.copyTo(out, 64 * 1024) }
                out.flush()
                out.fd.sync()
            }
            // Read it back from the store and compare with the file we meant to write.
            val back = resolver.openInputStream(uri)?.use { sha256(it) }
            if (back == null || back != src.inputStream().use { sha256(it) }) throw VerifyException(name)
            return uri
        } catch (t: Throwable) {
            runCatching { resolver.delete(uri, null, null) }
            throw t
        }
    }

    private fun publish(o: OutFile, uri: Uri) {
        resolver.update(uri, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        val size = resolver.query(uri, arrayOf(MediaStore.MediaColumns.SIZE), null, null, null)?.use { if (it.moveToFirst()) it.getLong(0) else null }
        if (size != File(o.path).length()) throw VerifyException(File(o.path).name)
    }

    private fun sha256(i: java.io.InputStream): String {
        val md = MessageDigest.getInstance("SHA-256")
        val buf = ByteArray(64 * 1024)
        while (true) {
            val n = i.read(buf)
            if (n < 0) break
            md.update(buf, 0, n)
        }
        return md.digest().joinToString("") { "%02x".format(it) }
    }

    companion object {
        const val FOLDER = "Pictures/照样"
        /** Files being written by this process right now. */
        private val writing: MutableSet<Uri> = java.util.concurrent.ConcurrentHashMap.newKeySet()
        /** Room we want to be left with after saving. */
        const val MARGIN = 2L * 1024 * 1024
    }
}
