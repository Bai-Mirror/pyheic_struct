package com.dmwf994.stillmoves

import android.graphics.Bitmap
import android.net.Uri
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.UiDevice
import com.dmwf994.stillmoves.model.Dir
import com.dmwf994.stillmoves.model.Phase
import com.dmwf994.stillmoves.state.MainViewModel
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** One test or more for each finding of the independent review (reports/apps/android/复核.md). */
@RunWith(AndroidJUnit4::class)
class ReviewTest {
    @get:Rule val rule = createAndroidComposeRule<MainActivity>()
    private val ctx get() = Fixtures.target
    private val vm: MainViewModel get() = ViewModelProvider(rule.activity)[MainViewModel::class.java]
    private val device get() = UiDevice.getInstance(InstrumentationRegistry.getInstrumentation())

    @Before fun setUp() {
        rule.runOnUiThread { vm.reset(); vm.setDir(Dir.ToIphone) }
        rule.waitForIdle()
        Fixtures.deleteSaved()
        Thread.sleep(300)   // the reset is written in the background
    }

    @After fun tearDown() {
        rule.runOnUiThread { vm.reset() }
        Fixtures.deleteSaved()
    }

    private fun convert(vararg files: File) {
        rule.runOnUiThread { vm.addFiles(files.map { Uri.fromFile(it) }) }
        rule.waitUntil(5_000) { vm.ui.value.session.files.size == files.size }
        rule.runOnUiThread { vm.convert() }
        rule.waitUntil(30_000) { vm.ui.value.session.results.size == files.size && vm.ui.value.session.phase == Phase.Idle }
    }

    private fun reborn() = ViewModelProvider(ViewModelStore(), ViewModelProvider.AndroidViewModelFactory(ctx.applicationContext as android.app.Application))[MainViewModel::class.java]

    // ---- contact ----

    @Test fun the_mail_carries_the_name_and_version_and_nothing_else() {
        val mail = com.dmwf994.stillmoves.ui.mailIntent("照样", "1.0.0")
        assertEquals("mailto:stillmoves@nymiro.moe?subject=" + Uri.encode("照样 1.0.0"), mail.dataString)
        assertTrue(mail.extras == null || mail.extras!!.isEmpty)
    }

    // ---- very long names ----

    @Test fun two_photos_whose_long_names_start_alike_are_both_converted() {
        val long = "L".repeat(104) + ".heic"
        val src = Fixtures.asset("samsung.heic")
        val a = File(ctx.cacheDir, "fixtures/a/$long").also { src.copyTo(it, true) }
        val b = File(ctx.cacheDir, "fixtures/b/$long").also { src.copyTo(it, true) }
        convert(a, b)
        val r = vm.ui.value.session.results
        assertTrue(r.map { it.failCode }.toString(), r.all { it.ok })
        assertEquals("two different names", 4, r.flatMap { it.outputs }.map { it.name.lowercase() }.toSet().size)
    }

    // ---- restoring ----

    private fun unfinished(resumes: Int): File {
        val done = File(ctx.filesDir, "work/j1-kept/0/out/kept.HEIC").also { it.parentFile!!.mkdirs(); it.writeText("converted before") }
        val pending = Fixtures.asset("samsung.heic", "pending.heic")
        fun picked(f: File) = JSONObject().put("uri", Uri.fromFile(f).toString()).put("name", f.name).put("size", f.length()).put("mime", JSONObject.NULL)
        val result = JSONObject().put("id", "j1-kept-0").put("stem", "kept").put("ok", true).put("sources", JSONArray())
            .put("outputs", JSONArray().put(JSONObject().put("path", done.path).put("name", done.name).put("role", "Photo").put("size", done.length())))
        val s = JSONObject().put("v", 1).put("dir", "to_iphone").put("phase", "Converting").put("job", "j2").put("total", 1).put("resumes", resumes)
            .put("files", JSONArray().put(picked(pending))).put("results", JSONArray().put(result))
        File(ctx.filesDir, "session.json").writeText(s.toString())
        return done
    }

    @Test fun a_run_that_already_failed_to_resume_is_not_started_again_and_nothing_converted_is_lost() {
        val done = unfinished(resumes = 1)
        lateinit var second: MainViewModel
        rule.runOnUiThread { second = reborn() }
        rule.waitUntil(10_000) { second.ui.value.session.phase == Phase.Idle }
        val s = second.ui.value.session
        assertEquals(listOf(true, false), s.results.map { it.ok })
        assertEquals("interrupted", s.results[1].failCode)
        assertTrue(done.exists())
    }

    @Test fun a_first_resume_still_goes_on() {
        unfinished(resumes = 0)
        lateinit var second: MainViewModel
        rule.runOnUiThread { second = reborn() }
        rule.waitUntil(20_000) { second.ui.value.session.phase == Phase.Idle }
        assertEquals(listOf(true, true), second.ui.value.session.results.map { it.ok })
    }

    @Test fun a_session_that_cannot_be_read_opens_the_home_screen_and_clears_nothing() {
        val done = unfinished(resumes = 0)
        File(ctx.filesDir, "session.json").writeText("{\"v\":1, cut off")
        lateinit var second: MainViewModel
        rule.runOnUiThread { second = reborn() }
        Thread.sleep(1500)      // tidying up happens in the background
        assertEquals(Phase.Idle, second.ui.value.session.phase)
        assertTrue(second.ui.value.session.results.isEmpty() && second.ui.value.session.files.isEmpty())
        assertTrue("converted files are kept", done.exists())
    }

    // ---- other makers ----

    private fun le(size: Int) = ByteBuffer.allocate(size).order(ByteOrder.LITTLE_ENDIAN)

    /** A JPEG motion photo in Google's format, without Samsung's trailer; [maker] is what its EXIF says, if it has one. */
    private fun googlePhoto(name: String, maker: String?): File {
        val jpeg = Fixtures.plainJpeg("plain-for-$name").readBytes()
        val clip = Fixtures.asset("apple.MOV", "clip.mov").readBytes()
        fun app1(payload: ByteArray) = byteArrayOf(0xFF.toByte(), 0xE1.toByte(), ((payload.size + 2) shr 8).toByte(), (payload.size + 2).toByte()) + payload
        val exif = maker?.let {
            val text = (it + "\u0000").toByteArray()
            val tiff = le(26).put("II".toByteArray()).putShort(42).putInt(8).putShort(1).putShort(0x010F).putShort(2).putInt(text.size).putInt(26).putInt(0).array()
            app1("Exif\u0000\u0000".toByteArray() + tiff + text)
        } ?: ByteArray(0)
        val xmp = "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" " +
            "xmlns:GCamera=\"http://ns.google.com/photos/1.0/camera/\" xmlns:Container=\"http://ns.google.com/photos/1.0/container/\" " +
            "xmlns:Item=\"http://ns.google.com/photos/1.0/container/item/\" GCamera:MotionPhoto=\"1\" GCamera:MotionPhotoPresentationTimestampUs=\"5\">" +
            "<Container:Directory><rdf:Seq><rdf:li rdf:parseType=\"Resource\"><Container:Item Item:Mime=\"image/jpeg\" Item:Semantic=\"Primary\"/></rdf:li>" +
            "<rdf:li rdf:parseType=\"Resource\"><Container:Item Item:Mime=\"video/mp4\" Item:Semantic=\"MotionPhoto\" Item:Length=\"${clip.size}\"/></rdf:li>" +
            "</rdf:Seq></Container:Directory></rdf:Description></rdf:RDF></x:xmpmeta>"
        val out = ByteArrayOutputStream()
        out.write(jpeg, 0, 2)
        out.write(exif)
        out.write(app1("http://ns.adobe.com/xap/1.0/\u0000".toByteArray() + xmp.toByteArray()))
        out.write(jpeg, 2, jpeg.size - 2)
        out.write(clip)
        return File(ctx.cacheDir, "fixtures/$name").also { it.writeBytes(out.toByteArray()) }
    }

    @Test fun motion_photos_of_other_makers_wait_and_samsung_s_are_converted() {
        val nobody = googlePhoto("nobody.jpg", null)
        val xiaomi = googlePhoto("xiaomi.jpg", "Xiaomi")
        val google = googlePhoto("google.jpg", "Google")
        val samsungMake = googlePhoto("samsungmake.jpg", "samsung")
        // Samsung's trailer, but the EXIF does not say who made it
        val bytes = Fixtures.asset("samsung.heic", "noname.heic").readBytes()
        val word = "samsung\u0000".toByteArray()
        val at = (0..bytes.size - word.size).first { i -> word.indices.all { bytes[i + it] == word[it] } }
        for (i in 0 until word.size - 1) bytes[at + i] = ' '.code.toByte()
        val noName = File(ctx.cacheDir, "fixtures/noname.heic").also { it.writeBytes(bytes) }
        convert(nobody, xiaomi, google, samsungMake, noName)
        val by = vm.ui.value.session.results.associate { it.stem to (it.failCode ?: "ok") }
        assertEquals(mapOf("nobody" to "coming", "xiaomi" to "coming", "google" to "coming", "samsungmake" to "ok", "noname" to "ok"), by)
    }

    // ---- one name for the two files of a pair ----

    @Test fun a_pair_keeps_one_name_beside_a_file_of_another_app() {
        val theirs = "/sdcard/Pictures/照样/IMG_7000.HEIC"
        device.executeShellCommand("mkdir -p /sdcard/Pictures/照样")
        device.executeShellCommand("touch $theirs")
        try {
            assertTrue("the other app's file is there", device.executeShellCommand("ls /sdcard/Pictures/照样").contains("IMG_7000.HEIC"))
            convert(Fixtures.asset("samsung.heic", "IMG_7000.heic"))
            rule.runOnUiThread { vm.save() }
            rule.waitUntil(20_000) { !vm.ui.value.saving && (vm.ui.value.session.results.single().saved || vm.ui.value.notice != null) }
            assertEquals("saved without a complaint", null, vm.ui.value.notice)
            val names = vm.ui.value.session.results.single().outputs.map { it.savedAs!! }
            assertEquals("$names", 1, names.map { it.substringBeforeLast('.') }.toSet().size)
            assertEquals(names.toSet(), Fixtures.savedFiles().keys)
        } finally {
            device.executeShellCommand("rm -f $theirs")
        }
    }
}
