package com.dmwf994.stillmoves

import android.content.ContentUris
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import android.provider.MediaStore
import androidx.test.platform.app.InstrumentationRegistry
import com.dmwf994.stillmoves.model.Picked
import java.io.File
import java.security.MessageDigest

/** Synthetic files only: the drawings of examples/ plus a few made here (a plain JPEG, a cut-off file). */
object Fixtures {
    val target: Context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private val dir get() = File(target.cacheDir, "fixtures").also { it.mkdirs() }

    /** A copy in our cache of an asset of the test APK, under [as]. */
    fun asset(name: String, `as`: String = name): File {
        val out = File(dir, `as`)
        InstrumentationRegistry.getInstrumentation().context.assets.open(name).use { i -> out.outputStream().use { i.copyTo(it) } }
        return out
    }

    fun plainJpeg(name: String = "ordinary.jpg"): File {
        val b = Bitmap.createBitmap(64, 48, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(90, 140, 220)) }
        return File(dir, name).also { f -> f.outputStream().use { b.compress(Bitmap.CompressFormat.JPEG, 90, it) } }
    }

    /** The first [bytes] of an asset: a transfer that did not finish. */
    fun cutOff(name: String, bytes: Int, `as`: String): File {
        val src = asset(name, "full-" + `as`)
        return File(dir, `as`).also { it.writeBytes(src.readBytes().copyOf(bytes)) }
    }

    fun picked(f: File, mime: String? = null) = Picked(Uri.fromFile(f).toString(), f.name, f.length(), mime)

    fun sha256(f: File): String = sha256(f.readBytes())
    fun sha256(b: ByteArray): String = MessageDigest.getInstance("SHA-256").digest(b).joinToString("") { "%02x".format(it) }

    /** What Pictures/照样 holds that this app wrote: display name -> bytes. */
    fun savedFiles(): Map<String, ByteArray> {
        val out = HashMap<String, ByteArray>()
        for (coll in listOf(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, MediaStore.Video.Media.EXTERNAL_CONTENT_URI)) {
            target.contentResolver.query(coll, arrayOf(MediaStore.MediaColumns._ID, MediaStore.MediaColumns.DISPLAY_NAME),
                "${MediaStore.MediaColumns.RELATIVE_PATH}=?", arrayOf("Pictures/照样/"), null)?.use { c ->
                while (c.moveToNext()) {
                    val uri = ContentUris.withAppendedId(coll, c.getLong(0))
                    out[c.getString(1)] = target.contentResolver.openInputStream(uri)!!.use { it.readBytes() }
                }
            }
        }
        return out
    }

    fun deleteSaved() {
        for (coll in listOf(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, MediaStore.Video.Media.EXTERNAL_CONTENT_URI)) {
            target.contentResolver.delete(coll, "${MediaStore.MediaColumns.RELATIVE_PATH}=?", arrayOf("Pictures/照样/"))
        }
    }
}
