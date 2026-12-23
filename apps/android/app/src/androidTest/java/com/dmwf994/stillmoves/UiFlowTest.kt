package com.dmwf994.stillmoves

import android.app.Activity
import android.app.Instrumentation
import android.content.ClipData
import android.content.Intent
import android.content.pm.ActivityInfo
import android.net.Uri
import android.os.StatFs
import android.os.Environment
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.AndroidComposeTestRule
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.espresso.intent.Intents.intending
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.UiDevice
import com.dmwf994.stillmoves.core.NativeCore
import com.dmwf994.stillmoves.model.Dir
import com.dmwf994.stillmoves.model.Phase
import com.dmwf994.stillmoves.state.MainViewModel
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/** The whole app, on a device, with the system's file picker answered by the test. */
@RunWith(AndroidJUnit4::class)
class UiFlowTest {
    @get:Rule val rule = createAndroidComposeRule<MainActivity>()
    private val ctx get() = Fixtures.target
    private fun s(id: Int) = ctx.getString(id)
    private fun q(id: Int, n: Int, vararg a: Any) = ctx.resources.getQuantityString(id, n, *a)
    private val vm: MainViewModel get() = ViewModelProvider(rule.activity)[MainViewModel::class.java]

    @Before fun setUp() {
        rule.runOnUiThread { vm.reset(); vm.setDir(Dir.ToIphone) }
        rule.waitForIdle()
        Fixtures.deleteSaved()
        Intents.init()
    }

    @After fun tearDown() {
        Intents.release()
        rule.runOnUiThread { vm.reset() }
        Fixtures.deleteSaved()
    }

    private fun answerPickerWith(vararg files: File) {
        val clip = ClipData.newRawUri("", Uri.fromFile(files[0])).also { c -> files.drop(1).forEach { c.addItem(ClipData.Item(Uri.fromFile(it))) } }
        intending(hasAction(Intent.ACTION_OPEN_DOCUMENT)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().apply { clipData = clip }))
    }

    private fun click(id: Int) { rule.onAllNodesWithText(s(id))[0].performClick() }
    private fun waitFor(text: String, ms: Long = 20_000) = rule.waitUntil(ms) { rule.onAllNodesWithText(text, substring = true).fetchSemanticsNodes().isNotEmpty() }
    /** Every converted file is in Pictures/照样 (the word "Saved" is also on each row, so the screen text alone says too little). */
    private fun waitSaved() { rule.waitUntil(20_000) { vm.ui.value.session.results.any { it.ok } && vm.ui.value.session.results.filter { it.ok }.all { it.saved } && !vm.ui.value.saving }; waitFor(R.string.saved_title) }
    private fun waitFor(id: Int, ms: Long = 20_000) = waitFor(s(id), ms)

    @Test fun toIphone_two_photos_multi_select_save_and_read_back() {
        val a = Fixtures.asset("samsung.heic", "20240817_193045.heic")
        val b = Fixtures.asset("samsung.heic", "20240817_193102.heic")
        val before = Fixtures.sha256(a)
        answerPickerWith(a, b)
        click(R.string.pick_photos)
        waitFor(q(R.plurals.title_chosen, 2, 2))
        rule.onNodeWithText(s(R.string.convert_iphone)).assertIsDisplayed()
        click(R.string.convert_iphone)
        waitFor(q(R.plurals.all_done, 2, 2))
        click(R.string.save)
        waitSaved()
        // four files, the movie of each next to its photo
        val saved = Fixtures.savedFiles()
        assertEquals(setOf("20240817_193045.HEIC", "20240817_193045.MOV", "20240817_193102.HEIC", "20240817_193102.MOV"), saved.keys)
        // what the core makes of the same file, made here without the app
        val ref = File(ctx.cacheDir, "ref").also { it.deleteRecursively(); it.mkdirs() }
        NativeCore.toIphone(a, File(ref, "r.HEIC"), File(ref, "r.MOV"))
        assertArrayEquals(File(ref, "r.HEIC").readBytes(), saved.getValue("20240817_193045.HEIC"))
        assertArrayEquals(File(ref, "r.MOV").readBytes(), saved.getValue("20240817_193045.MOV"))
        assertEquals("the original was not touched", before, Fixtures.sha256(a))
        assertEquals(before, Fixtures.sha256(File(ctx.cacheDir, "fixtures/20240817_193045.heic")))
    }

    @Test fun toIphone_saving_twice_never_overwrites_and_picks_another_name() {
        val a = Fixtures.asset("samsung.heic", "same.heic")
        repeat(2) {
            answerPickerWith(a)
            click(R.string.pick_photos)
            waitFor(R.string.convert_iphone)
            click(R.string.convert_iphone)
            waitFor(q(R.plurals.all_done, 1, 1))
            click(R.string.save)
            waitSaved()
            click(R.string.again)
            waitFor(R.string.pick_photos)
        }
        assertEquals(setOf("same.HEIC", "same.MOV", "same (2).HEIC", "same (2).MOV"), Fixtures.savedFiles().keys)
    }

    @Test fun toSamsung_two_pairs_and_the_result_matches_the_core() {
        val h1 = Fixtures.asset("apple.HEIC", "IMG_0001.HEIC"); val m1 = Fixtures.asset("apple.MOV", "IMG_0001.MOV")
        val h2 = Fixtures.asset("apple.HEIC", "IMG_0002.HEIC"); val m2 = Fixtures.asset("apple.MOV", "IMG_0002.MOV")
        rule.runOnUiThread { vm.setDir(Dir.ToSamsung) }
        answerPickerWith(m2, h1, m1, h2)   // any order
        click(R.string.pick_both)
        waitFor(q(R.plurals.title_paired, 2, 2))
        click(R.string.convert_samsung)
        waitFor(q(R.plurals.all_done, 2, 2))
        click(R.string.save)
        waitSaved()
        val saved = Fixtures.savedFiles()
        assertEquals(setOf("IMG_0001.heic", "IMG_0002.heic"), saved.keys)
        val ref = File(ctx.cacheDir, "ref-s").also { it.deleteRecursively(); it.mkdirs() }
        NativeCore.toSamsung(h1, m1, File(ref, "r.heic"))
        assertArrayEquals(File(ref, "r.heic").readBytes(), saved.getValue("IMG_0001.heic"))
    }

    @Test fun toSamsung_one_half_missing_is_named_and_the_paired_ones_still_convert() {
        val h1 = Fixtures.asset("apple.HEIC", "IMG_4821.HEIC"); val m1 = Fixtures.asset("apple.MOV", "IMG_4821.MOV")
        val lonePhoto = Fixtures.asset("apple.HEIC", "IMG_5007.HEIC"); val loneVideo = Fixtures.asset("apple.MOV", "IMG_5210.MOV")
        rule.runOnUiThread { vm.setDir(Dir.ToSamsung) }
        answerPickerWith(h1, m1, lonePhoto, loneVideo)
        click(R.string.pick_both)
        waitFor(q(R.plurals.title_missing, 2, 2))
        waitFor(ctx.getString(R.string.why_needs_video, "IMG_5007.MOV"))
        waitFor(ctx.getString(R.string.why_needs_photo, "IMG_5210.HEIC", "IMG_5210.JPG"))
        rule.onNodeWithText(s(R.string.add_missing)).assertIsDisplayed()
        click(R.string.drop_one)                                   // drop the first lonely file
        waitFor(q(R.plurals.title_missing, 1, 1))
        rule.onNodeWithText(q(R.plurals.convert_paired, 1, 1)).performClick()
        waitFor(q(R.plurals.all_done, 1, 1))
        assertEquals(1, vm.ui.value.session.results.size)
    }

    @Test fun broken_and_ordinary_files_fail_with_a_reason_and_leave_the_good_one() {
        val good = Fixtures.asset("samsung.heic", "good.heic")
        val broken = Fixtures.cutOff("samsung.heic", 3000, "broken.heic")
        val plain = Fixtures.plainJpeg()
        val hashes = listOf(good, broken, plain).map { Fixtures.sha256(it) }
        answerPickerWith(good, broken, plain)
        click(R.string.pick_photos)
        waitFor(R.string.convert_iphone)
        click(R.string.convert_iphone)
        waitFor(ctx.getString(R.string.part_title, 1, 2))
        val r = vm.ui.value.session.results.associateBy { it.stem }
        assertTrue(r.getValue("good").ok)
        assertEquals("not_motion_photo", r.getValue("ordinary").failCode)
        assertTrue("cut-off file: ${r.getValue("broken").failCode}", r.getValue("broken").failCode in setOf("truncated", "damaged"))
        waitFor(R.string.f_not_motion)
        assertEquals(hashes, listOf(good, broken, plain).map { Fixtures.sha256(it) })
        // the good one can still be saved
        click(R.string.save)
        waitSaved()
        assertEquals(setOf("good.HEIC", "good.MOV"), Fixtures.savedFiles().keys)
    }

    @Test fun every_file_failing_shows_the_empty_result_and_a_way_to_choose_again() {
        answerPickerWith(Fixtures.plainJpeg("p1.jpg"), Fixtures.plainJpeg("p2.jpg"))
        click(R.string.pick_photos); waitFor(R.string.convert_iphone); click(R.string.convert_iphone)
        waitFor(q(R.plurals.none_done, 2, 2))
        rule.onNodeWithText(s(R.string.choose_again)).assertIsDisplayed()
    }

    @Test fun a_pair_whose_numbers_differ_is_refused_by_the_core() {
        val h = Fixtures.asset("apple.HEIC", "IMG_0009.HEIC"); val m = Fixtures.asset("samsung_apple_compatible.MOV", "IMG_0009.MOV")
        rule.runOnUiThread { vm.setDir(Dir.ToSamsung) }
        answerPickerWith(h, m)
        click(R.string.pick_both); waitFor(R.string.convert_samsung); click(R.string.convert_samsung)
        waitFor(R.string.f_pair_mismatch)
        assertEquals("pair_mismatch", vm.ui.value.session.results.single().failCode)
    }

    @Test fun a_file_that_vanished_is_reported_as_unreadable() {
        val f = Fixtures.asset("samsung.heic", "gone.heic")
        answerPickerWith(f)
        click(R.string.pick_photos); waitFor(R.string.convert_iphone)
        f.delete()
        click(R.string.convert_iphone)
        waitFor(R.string.f_unreadable)
    }

    @Test fun stopping_reports_the_rest_as_interrupted_and_they_can_be_tried_again() {
        val files = (1..4).map { Fixtures.asset("samsung.heic", "s$it.heic") }
        rule.runOnUiThread { vm.debugDelayMs = 700 }
        answerPickerWith(*files.toTypedArray())
        click(R.string.pick_photos); waitFor(R.string.convert_iphone); click(R.string.convert_iphone)
        waitFor(s(R.string.stop))
        rule.waitUntil(10_000) { vm.ui.value.finished >= 1 }
        click(R.string.stop)
        rule.waitUntil(10_000) { vm.ui.value.session.phase == Phase.Idle }
        val good = vm.ui.value.session.results.count { it.ok }
        waitFor(q(R.plurals.title_part, good, good))
        val res = vm.ui.value.session.results
        assertEquals(4, res.size)
        assertTrue(res.any { it.ok } && res.any { it.failCode == "interrupted" })
        rule.runOnUiThread { vm.debugDelayMs = 0 }
        click(R.string.try_again)                  // puts that file back among the chosen ones
        rule.waitUntil(5_000) { vm.ui.value.session.files.size == 1 }
    }

    // The test framework has been seen to wait for ever after a rotation (the app itself idle): fail instead.
    @Test(timeout = 90_000) fun rotating_the_screen_keeps_everything() {
        val a = Fixtures.asset("samsung.heic", "rot.heic")
        answerPickerWith(a)
        click(R.string.pick_photos); waitFor(R.string.convert_iphone); click(R.string.convert_iphone)
        waitFor(q(R.plurals.all_done, 1, 1))
        rule.activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE
        rule.waitForIdle()
        rule.waitUntil(10_000) { rule.activity.resources.configuration.orientation == android.content.res.Configuration.ORIENTATION_LANDSCAPE }
        waitFor(q(R.plurals.all_done, 1, 1))
        click(R.string.save)
        rule.activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
        rule.waitUntil(10_000) { rule.activity.resources.configuration.orientation == android.content.res.Configuration.ORIENTATION_PORTRAIT }
        waitSaved()
        rule.activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    }

    @Test fun a_new_process_comes_back_to_where_the_old_one_was() {
        val a = Fixtures.asset("samsung.heic", "p1.heic"); val b = Fixtures.asset("samsung.heic", "p2.heic")
        answerPickerWith(a, b)
        click(R.string.pick_photos)
        waitFor(q(R.plurals.title_chosen, 2, 2))
        // a second ViewModel reads what the first one wrote to disk, as a restarted process would
        fun reborn() = ViewModelProvider(ViewModelStore(), ViewModelProvider.AndroidViewModelFactory(ctx.applicationContext as android.app.Application))[MainViewModel::class.java]
        rule.waitUntil(5_000) { reborn().ui.value.session.files.size == 2 }
        click(R.string.convert_iphone)
        waitFor(q(R.plurals.all_done, 2, 2))
        rule.waitUntil(5_000) { reborn().ui.value.session.results.size == 2 }
        val back = reborn().ui.value.session
        assertEquals(Phase.Idle, back.phase)
        assertTrue(back.results.all { it.ok && it.outputs.all { o -> File(o.path).exists() } })
    }

    @Test fun not_enough_space_is_said_with_the_shortfall_and_nothing_half_written_is_left() {
        val a = Fixtures.asset("samsung.heic", "space.heic")
        answerPickerWith(a)
        click(R.string.pick_photos); waitFor(R.string.convert_iphone); click(R.string.convert_iphone)
        waitFor(q(R.plurals.all_done, 1, 1))
        val dev = UiDevice.getInstance(InstrumentationRegistry.getInstrumentation())
        val st = StatFs(Environment.getExternalStorageDirectory().path)
        val fill = File("/data/local/tmp/fill.bin")
        try {
            val leave = 1L * 1024 * 1024
            val bytes = st.availableBytes - leave
            dev.executeShellCommand("fallocate -l $bytes ${fill.path}")
            click(R.string.save)
            waitFor(R.string.not_saved)
            val n = vm.ui.value.notice
            assertTrue("shortfall is named: $n", n is com.dmwf994.stillmoves.state.Notice.NoSpace && n.missing > 0)
        } catch (e: Throwable) { throw e } finally {
            dev.executeShellCommand("rm -f ${fill.path}")
        }
        assertTrue("nothing was written", Fixtures.savedFiles().isEmpty())
        rule.onNodeWithText(s(R.string.save_again)).assertIsDisplayed()
        // with the room back, the same button works
        rule.waitUntil(10_000) { StatFs(Environment.getExternalStorageDirectory().path).availableBytes > 8L * 1024 * 1024 }
        click(R.string.save_again)
        waitSaved()
        assertEquals(setOf("space.HEIC", "space.MOV"), Fixtures.savedFiles().keys)
    }

    @Test fun a_content_address_gives_the_original_bytes() {
        val src = Fixtures.asset("samsung.heic", "viaprovider.heic")
        val values = android.content.ContentValues().apply {
            put(android.provider.MediaStore.MediaColumns.DISPLAY_NAME, "stillmoves_test_provider.heic")
            put(android.provider.MediaStore.MediaColumns.MIME_TYPE, "image/heic")
            put(android.provider.MediaStore.MediaColumns.RELATIVE_PATH, "Download/stillmoves-test")
        }
        val uri = ctx.contentResolver.insert(android.provider.MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)!!
        try {
            ctx.contentResolver.openOutputStream(uri)!!.use { o -> src.inputStream().use { it.copyTo(o) } }
            rule.runOnUiThread { vm.addFiles(listOf(uri)) }
            rule.waitUntil(5_000) { vm.ui.value.session.files.size == 1 }
            assertEquals("stillmoves_test_provider.heic", vm.ui.value.session.files.single().name)
            rule.runOnUiThread { vm.convert() }
            waitFor(q(R.plurals.all_done, 1, 1))
            val r = vm.ui.value.session.results.single()
            val ref = File(ctx.cacheDir, "ref-c").also { it.deleteRecursively(); it.mkdirs() }
            NativeCore.toIphone(src, File(ref, "r.HEIC"), File(ref, "r.MOV"))
            assertArrayEquals(File(ref, "r.HEIC").readBytes(), File(r.outputs.first().path).readBytes())
        } finally { ctx.contentResolver.delete(uri, null, null) }
    }
}
