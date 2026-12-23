package com.dmwf994.stillmoves

import com.dmwf994.stillmoves.ui.droppedText
import com.dmwf994.stillmoves.ui.hintText
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * Every code the core can report has words, in both languages. The codes are read from the core's sources (../../../core
 * from app/), so that a new one fails here instead of showing up on a screen as a code.
 */
class NoteTextsTest {
    private val sources = File("../../../core/crates/motion-core/src").walkTopDown().filter { it.extension == "rs" }
        .joinToString("\n") { it.readText().substringBefore("#[cfg(test)]") }

    /** The first argument of report.drop / report.hint, and the codes chosen by a match before the call. */
    private val used = Regex("\"((?:samsung|movie|maker|hdr|android|time|no)_[a-z_]+)\"").findAll(sources).map { it.groupValues[1] }.filterNot { it.endsWith("_heic") || it.endsWith("_jpeg") }.toSet()   // not the kinds of photo

    private val header = File("../../../core/crates/motion-ffi/include/stillmoves.h").readText()

    private fun hasWords(res: Int?) = res != null && listOf("values", "values-zh").all { dir ->
        val name = R.string::class.java.fields.first { it.getInt(null) == res }.name
        "name=\"$name\"" in File("src/main/res/$dir/strings.xml").readText()
    }

    @Test fun every_code_of_the_core_has_words() {
        assertTrue("codes found: $used", used.size >= 18)
        for (code in used) assertTrue(code, hasWords(droppedText(code)) || hasWords(hintText(code)))
    }

    @Test fun every_hint_the_header_names_has_words() {
        val hints = header.substringAfter("Hints:").substringBefore('.').split(',').map { it.trim().trim('*').trim() }.filter { it.isNotEmpty() }
        assertTrue("$hints", "android_mark_unusual" in hints)
        for (h in hints) assertTrue(h, hasWords(hintText(h)))
    }

    @Test fun an_unknown_code_has_no_words_of_its_own_and_is_shown_as_other() {
        assertNull(droppedText("something_new"))
        assertNull(hintText("something_new"))
        assertEquals(true, "name=\"note_other\">其他<" in File("src/main/res/values-zh/strings.xml").readText())
    }
}
