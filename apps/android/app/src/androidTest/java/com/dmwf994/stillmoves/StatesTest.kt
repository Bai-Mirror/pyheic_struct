package com.dmwf994.stillmoves

import android.graphics.Bitmap
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import com.dmwf994.stillmoves.core.Note
import com.dmwf994.stillmoves.model.Dir
import com.dmwf994.stillmoves.model.ItemResult
import com.dmwf994.stillmoves.model.OutFile
import com.dmwf994.stillmoves.model.Picked
import com.dmwf994.stillmoves.model.Role
import com.dmwf994.stillmoves.model.plan
import com.dmwf994.stillmoves.state.Notice
import com.dmwf994.stillmoves.ui.AboutScreen
import com.dmwf994.stillmoves.ui.ChosenScreen
import com.dmwf994.stillmoves.ui.ConvertingScreen
import com.dmwf994.stillmoves.ui.HomeScreen
import com.dmwf994.stillmoves.ui.ResultScreen
import com.dmwf994.stillmoves.ui.StillMovesTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.io.FileOutputStream

/** Each state of the prototype, built from the real screen code with made-up data, in both faces. */
@RunWith(AndroidJUnit4::class)
class StatesTest {
    @get:Rule val rule = createComposeRule()

    private class State(val id: String, val content: @androidx.compose.runtime.Composable () -> Unit)

    private fun names() = listOf("20240817_193045.jpg", "20240817_193102.jpg", "20240902_081530.jpg", "20241123_170911(0)_发给妈妈的那张_最终版.jpg", "20241123_171455.jpg")
    private fun samsungPicks() = names().map { n -> Fixtures.picked(Fixtures.asset("samsung.heic", n.replace(".jpg", ".heic")).let { f -> f.copyTo(File(f.parentFile, n), true) }) }
    private fun pair(stem: String, h: String = "HEIC") = listOf(Fixtures.picked(Fixtures.asset("apple.HEIC", "$stem.$h")), Fixtures.picked(Fixtures.asset("apple.MOV", "$stem.MOV")))

    private fun okResult(i: Int, stem: String, dir: Dir, saved: Boolean = false, dropped: List<Note> = emptyList(), keep: Boolean = false): ItemResult {
        val photo = Fixtures.asset("apple.HEIC", "$stem.${if (dir == Dir.ToIphone) "HEIC" else "heic"}")
        val outs = buildList {
            add(OutFile(photo.path, photo.name, Role.Photo, 4_400_000, if (saved) photo.name else null))
            if (dir == Dir.ToIphone) add(OutFile(Fixtures.asset("apple.MOV", "$stem.MOV").path, "$stem.MOV", Role.Video, 171_559, if (saved) "$stem.MOV" else null))
        }
        return ItemResult("j-$i", stem, emptyList(), true, outputs = outs, keepOriginal = keep, dropped = dropped)
    }

    private fun states(): List<State> {
        val none = {}
        val one: (String) -> Unit = {}
        val samsung = samsungPicks()
        val results = listOf("20240817_193045", "20240817_193102", "20240902_081530", "20241123_170911(0)_发给妈妈的那张_最终版", "20241123_171455")
        fun done(saved: Boolean) = results.mapIndexed { i, s -> okResult(i, s, Dir.ToIphone, saved) }
        val bad = ItemResult("j-9", "20241123_170911(0)_发给妈妈的那张_最终版", listOf(samsung[3]), false, failCode = "not_motion_photo")
        val pairs = pair("IMG_4821") + pair("IMG_4822") + pair("IMG_E5131_全家福_修过", "JPG")
        val miss = pairs + Fixtures.picked(Fixtures.asset("apple.HEIC", "IMG_5007.HEIC")) + Fixtures.picked(Fixtures.asset("apple.MOV", "IMG_5210.MOV"))
        val important = listOf(Note("samsung_sound", "3.2 s of sound (AAC)", true), Note("samsung_note", "watermark text", false))
        return listOf(
            State("a-home") { HomeScreen(Dir.ToIphone, {}, none, none) },
            State("a-home-b") { HomeScreen(Dir.ToSamsung, {}, none, none) },
            State("a-picked") { ChosenScreen(Dir.ToIphone, plan(Dir.ToIphone, samsung), false, one, none, none, none) },
            State("a-picked-b") { ChosenScreen(Dir.ToSamsung, plan(Dir.ToSamsung, pairs), false, one, none, none, none) },
            State("a-pair-miss") { ChosenScreen(Dir.ToSamsung, plan(Dir.ToSamsung, miss), false, one, none, none, none) },
            State("a-conv") { ConvertingScreen(Dir.ToIphone, 3, 5, none) },
            State("a-done") { ResultScreen(Dir.ToIphone, done(false), false, null, none, none, none, none, one, one, none) },
            State("a-done-keep") { ResultScreen(Dir.ToIphone, listOf(okResult(0, "IMG_0001", Dir.ToIphone, dropped = important, keep = true)), false, null, none, none, none, none, one, one, none) },
            State("a-saved") { ResultScreen(Dir.ToIphone, done(true), false, null, none, none, none, none, one, one, none) },
            State("a-part") { ResultScreen(Dir.ToIphone, done(false).take(4) + bad, false, null, none, none, none, none, one, one, none) },
            State("a-fail") { ResultScreen(Dir.ToIphone, listOf(bad, bad.copy(id = "j-8", failCode = "damaged")), false, null, none, none, none, none, one, one, none) },
            State("a-nospace") { ResultScreen(Dir.ToIphone, done(false), false, Notice.NoSpace(9_400_000, 10), none, none, none, none, one, one, none) },
            State("a-done-b") { ResultScreen(Dir.ToSamsung, listOf("IMG_4821", "IMG_4822").mapIndexed { i, s -> okResult(i, s, Dir.ToSamsung) }, false, null, none, none, none, none, one, one, none) },
            State("a-about") { AboutScreen {} },
        )
    }

    private class Stage {
        var width by mutableStateOf(402)
        var fontScale by mutableStateOf(1f)
        var dark by mutableStateOf(false)
        var zh by mutableStateOf(false)
        var state by mutableStateOf<State?>(null)
    }
    private val stage = Stage()

    private fun start() {
        rule.setContent {
            val d = LocalDensity.current
            val base = LocalContext.current
            val config = LocalConfiguration.current
            val ctx = remember(stage.zh, config) {
                if (!stage.zh) base else base.createConfigurationContext(android.content.res.Configuration(config).apply { setLocale(java.util.Locale.SIMPLIFIED_CHINESE) })
            }
            CompositionLocalProvider(
                LocalDensity provides Density(d.density, stage.fontScale),
                LocalContext provides ctx, LocalResources provides ctx.resources, LocalConfiguration provides ctx.resources.configuration,
            ) {
                StillMovesTheme(dark = stage.dark) {
                    Box(Modifier.requiredSize(stage.width.dp, 874.dp).testTag("shot")) { stage.state?.let { key(it.id) { it.content() } } }
                }
            }
        }
    }

    private fun show(width: Int, fontScale: Float, dark: Boolean, s: State, zh: Boolean = false) {
        stage.zh = zh; stage.width = width; stage.fontScale = fontScale; stage.dark = dark; stage.state = s
        rule.waitForIdle()
        Thread.sleep(400)   // thumbnails decode off the main thread
        rule.waitForIdle()
    }

    private fun boxes(n: SemanticsNode, out: MutableList<String> = ArrayList()): List<String> {
        val b = n.boundsInRoot
        out += "${n.config.getOrNull(SemanticsProperties.Role)}|${b.left.toInt()},${b.top.toInt()},${b.right.toInt()},${b.bottom.toInt()}"
        n.children.forEach { boxes(it, out) }
        return out
    }

    private fun texts(n: SemanticsNode, out: MutableList<SemanticsNode> = ArrayList()): List<SemanticsNode> {
        if (n.config.getOrNull(SemanticsProperties.Text) != null) out += n
        n.children.forEach { texts(it, out) }
        return out
    }

    @Test fun day_and_night_have_the_same_geometry_in_every_state() {
        start()
        for (st in states()) {
            show(402, 1f, false, st)
            val day = boxes(rule.onNodeWithTag("shot", useUnmergedTree = true).fetchSemanticsNode())
            show(402, 1f, true, st)
            val night = boxes(rule.onNodeWithTag("shot", useUnmergedTree = true).fetchSemanticsNode())
            assertEquals("geometry of ${st.id}", day, night)
        }
    }

    @Test fun nothing_is_cut_off_at_320dp_and_the_largest_font() {
        start()
        for (st in states()) for (scale in listOf(1f, 2f)) for (zh in listOf(false, true)) {
            show(320, scale, false, st, zh)
            val root = rule.onNodeWithTag("shot", useUnmergedTree = true).fetchSemanticsNode()
            val w = root.boundsInRoot.width
            for (t in texts(root)) {
                val b = t.boundsInRoot
                assertTrue("${st.id} x$scale zh=$zh: text outside the screen: ${t.config.getOrNull(SemanticsProperties.Text)}", b.left >= -1 && b.right <= w + 1)
                val results = ArrayList<androidx.compose.ui.text.TextLayoutResult>()
                t.config.getOrNull(SemanticsActions.GetTextLayoutResult)?.action?.invoke(results)
                results.forEach { r ->
                    // hasVisualOverflow is also true for centred text, so measure: no line wider than its box, no height cut
                    val widest = (0 until r.lineCount).maxOf { r.getLineRight(it) - r.getLineLeft(it) }
                    assertTrue("${st.id} x$scale zh=$zh: text clipped: ${r.layoutInput.text.text.take(30)} box=${r.size} widest=$widest", widest <= r.size.width + 1 && r.multiParagraph.height <= r.size.height + 1)
                }
            }
        }
    }

    @Test fun everything_that_can_be_pressed_has_a_name_for_talkback() {
        start()
        for (st in states()) {
            show(402, 1f, false, st)
            val nodes = rule.onAllNodes(hasClickAction(), useUnmergedTree = false).fetchSemanticsNodes()
            for (n in nodes) {
                val text = n.config.getOrNull(SemanticsProperties.Text)?.joinToString { it.text }.orEmpty()
                val desc = n.config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString().orEmpty()
                assertTrue("${st.id}: a pressable thing without a label at ${n.boundsInRoot}", text.isNotBlank() || desc.isNotBlank())
            }
        }
    }

    @Test fun screenshots() {
        start()
        val out = File(Fixtures.target.getExternalFilesDir(null), "shots").also { it.deleteRecursively(); it.mkdirs() }
        val sets = listOf(Triple(402, 1f, false), Triple(402, 1f, true), Triple(320, 1f, false), Triple(320, 2f, false), Triple(402, 2f, true))
        for (st in states()) for ((w, fs, dark) in sets) for (zh in listOf(false, true)) {
            show(w, fs, dark, st, zh)
            val img = rule.onNodeWithTag("shot", useUnmergedTree = true).captureToImage().asAndroidBitmap()
            val name = "android-${st.id}-$w-${if (dark) "night" else "day"}${if (fs > 1f) "-fs${fs.toInt()}" else ""}${if (zh) "-zh" else ""}.png"
            FileOutputStream(File(out, name)).use { img.compress(Bitmap.CompressFormat.PNG, 100, it) }
        }
    }
}
