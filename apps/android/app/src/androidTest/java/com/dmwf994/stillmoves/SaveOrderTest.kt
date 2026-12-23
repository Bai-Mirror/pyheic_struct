package com.dmwf994.stillmoves

import android.content.ContentValues
import android.net.Uri
import android.provider.MediaStore
import androidx.test.ext.junit.runners.AndroidJUnit4
import com.dmwf994.stillmoves.model.ItemResult
import com.dmwf994.stillmoves.model.OutFile
import com.dmwf994.stillmoves.model.Role
import com.dmwf994.stillmoves.work.Saver
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/** A photo that can be seen always has its movie, even if the app dies while saving. */
@RunWith(AndroidJUnit4::class)
class SaveOrderTest {
    @Before fun clean() = Fixtures.deleteSaved()
    @After fun done() = Fixtures.deleteSaved()

    private fun item(): ItemResult {
        val photo = Fixtures.asset("apple.HEIC", "order.HEIC")
        val movie = Fixtures.asset("apple.MOV", "order.MOV")
        return ItemResult("j-0", "order", emptyList(), true, outputs = listOf(
            OutFile(photo.path, photo.name, Role.Photo, photo.length()), OutFile(movie.path, movie.name, Role.Video, movie.length())))
    }

    @Test fun nothing_is_visible_before_both_are_written_and_the_movie_appears_first() {
        val seen = ArrayList<Set<String>>()
        val saver = Saver(Fixtures.target)
        saver.onPublished = { seen += Fixtures.savedFiles().keys.toSet() }
        saver.save(item())
        assertEquals(listOf(setOf("order.MOV"), setOf("order.MOV", "order.HEIC")), seen)
    }

    @Test fun a_save_that_stops_halfway_takes_everything_back() {
        val saver = Saver(Fixtures.target)
        saver.onPublished = { throw java.io.IOException("stop here") }
        runCatching { saver.save(item()) }
        assertEquals(emptySet<String>(), Fixtures.savedFiles().keys)
    }

    @Test fun what_a_killed_save_left_behind_is_removed_and_nothing_else() {
        val ctx = Fixtures.target
        val resolver = ctx.contentResolver
        fun insert(name: String, pending: Int) = resolver.insert(MediaStore.Video.Media.EXTERNAL_CONTENT_URI, ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, name)
            put(MediaStore.MediaColumns.MIME_TYPE, "video/quicktime")
            put(MediaStore.MediaColumns.RELATIVE_PATH, Saver.FOLDER)
            put(MediaStore.MediaColumns.IS_PENDING, pending)
        })!!.also { uri -> resolver.openOutputStream(uri)!!.use { it.write(ByteArray(2048)) } }
        fun exists(uri: Uri) = runCatching { resolver.openInputStream(uri)!!.close() }.isSuccess
        val half = insert("half.MOV", 1)
        val whole = insert("whole.MOV", 0)
        assertTrue(exists(half) && exists(whole))
        assertEquals(1, Saver(ctx).removeLeftovers())
        assertFalse(exists(half))
        assertTrue(exists(whole))
    }

    @Test fun a_movie_that_cannot_be_written_leaves_no_photo() {
        val it = item()
        File(it.outputs[1].path).delete()
        runCatching { Saver(Fixtures.target).save(it) }
        assertEquals(emptySet<String>(), Fixtures.savedFiles().keys)
    }
}
