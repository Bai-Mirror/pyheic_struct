package com.dmwf994.stillmoves.work

import android.content.Context
import android.net.Uri
import androidx.core.net.toUri
import android.system.ErrnoException
import android.system.OsConstants
import com.dmwf994.stillmoves.core.CoreApi
import com.dmwf994.stillmoves.core.CoreException
import com.dmwf994.stillmoves.model.Dir
import com.dmwf994.stillmoves.model.ItemResult
import com.dmwf994.stillmoves.model.OutFile
import com.dmwf994.stillmoves.model.Picked
import com.dmwf994.stillmoves.model.Role
import com.dmwf994.stillmoves.model.safeStem
import java.io.File
import java.io.IOException

/** The chosen file could not be read (moved, permission gone, provider error). */
class UnreadableException(cause: Throwable?) : IOException("cannot read the chosen file", cause)

/** Our own storage is full. */
class NoSpaceException(val missingBytes: Long = 0) : IOException("no space left")

fun isNoSpace(e: Throwable): Boolean {
    var t: Throwable? = e
    while (t != null) {
        if (t is NoSpaceException || (t is ErrnoException && t.errno == OsConstants.ENOSPC)) return true
        if (t.message?.contains("ENOSPC") == true || t.message?.contains("No space left") == true) return true
        t = t.cause
    }
    return false
}

/**
 * Turns the chosen files into converted files in our own folder. The chosen originals are only read: each is
 * copied into a work folder first, because the core works on paths, and the copy is deleted afterwards.
 */
class Converter(private val ctx: Context, private val core: CoreApi, val root: File) {

    fun itemDir(job: String, index: Int) = File(root, "$job/$index")

    /** Blocking. [stem] is already unique among the results. */
    fun convert(job: String, index: Int, dir: Dir, stem: String, sources: List<Picked>): ItemResult {
        val id = "$job-$index"
        val work = itemDir(job, index)
        work.deleteRecursively()
        fun failed(code: String, message: String?) = ItemResult(id, stem, sources, false, failCode = code, failMessage = message)
        val inDir = File(work, "in")
        val outDir = File(work, "out")
        return try {
            inDir.mkdirs(); outDir.mkdirs()
            val copies = sources.mapIndexed { i, s -> File(inDir, "$i.${s.name.substringAfterLast('.', "bin").take(8)}").also { copyIn(s.uri.toUri(), it) } }
            val safe = safeStem(stem)
            val (outs, c) = when (dir) {
                Dir.ToIphone -> {
                    val info = core.inspect(copies[0])
                    if (info.otherMaker) {
                        work.deleteRecursively()
                        return failed("coming", null)
                    }
                    val still = File(outDir, "$safe.${if (info.container == "jpeg") "JPG" else "HEIC"}")
                    val video = File(outDir, "$safe.MOV")
                    val c = core.toIphone(copies[0], still, video)
                    listOf(still to Role.Photo, video to Role.Video) to c
                }
                Dir.ToSamsung -> {
                    val info = core.inspect(copies[0])
                    val out = File(outDir, "$safe.${if (info.container == "jpeg") "jpg" else "heic"}")
                    val c = core.toSamsung(copies[0], copies[1], out)
                    listOf(out to Role.Photo) to c
                }
            }
            ItemResult(
                id, stem, sources, true,
                outputs = outs.map { (f, r) -> OutFile(f.path, f.name, r, f.length()) },
                keepOriginal = c.keepOriginal, dropped = c.dropped, hints = c.hints,
            )
        } catch (e: CoreException) {
            work.deleteRecursively()
            failed(e.failure.code, e.failure.message)
        } catch (e: UnreadableException) {
            work.deleteRecursively()
            failed("unreadable", e.cause?.message)
        } catch (e: IOException) {
            work.deleteRecursively()
            if (isNoSpace(e)) failed("no_space", null) else failed("io", e.message)
        } catch (e: RuntimeException) {
            work.deleteRecursively()
            failed("internal", e.message)
        } finally {
            inDir.deleteRecursively()
        }
    }

    private fun copyIn(uri: Uri, to: File) {
        val input = try { ctx.contentResolver.openInputStream(uri) } catch (e: Exception) { throw UnreadableException(e) }
            ?: throw UnreadableException(null)
        input.use { i ->
            to.outputStream().use { o ->
                val buf = ByteArray(64 * 1024)
                while (true) {
                    val n = try { i.read(buf) } catch (e: IOException) { throw UnreadableException(e) }
                    if (n < 0) break
                    o.write(buf, 0, n)
                }
            }
        }
    }

    /** Delete work folders and leftovers that no result refers to. [keep] are job folder names to keep. */
    fun purge(keep: Set<String>) {
        root.listFiles()?.forEach { if (it.name !in keep) it.deleteRecursively() }
    }
}
