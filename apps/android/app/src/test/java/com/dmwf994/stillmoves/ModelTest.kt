package com.dmwf994.stillmoves

import com.dmwf994.stillmoves.core.CoreException
import com.dmwf994.stillmoves.core.Note
import com.dmwf994.stillmoves.core.answer
import com.dmwf994.stillmoves.core.parseConversion
import com.dmwf994.stillmoves.model.Dir
import com.dmwf994.stillmoves.model.ItemResult
import com.dmwf994.stillmoves.model.OutFile
import com.dmwf994.stillmoves.model.Phase
import com.dmwf994.stillmoves.model.Picked
import com.dmwf994.stillmoves.model.Role
import com.dmwf994.stillmoves.model.Session
import com.dmwf994.stillmoves.model.pairKey
import com.dmwf994.stillmoves.model.safeStem
import com.dmwf994.stillmoves.model.sessionOf
import com.dmwf994.stillmoves.model.stemOf
import com.dmwf994.stillmoves.model.toJson
import com.dmwf994.stillmoves.model.uniqueStem
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class ModelTest {
    @Test fun stems_and_keys() {
        assertEquals("IMG_4821", stemOf("IMG_4821.HEIC"))
        assertEquals("a.b", stemOf("a.b.c"))
        assertEquals("noext", stemOf("noext"))
        assertEquals("img_5131", pairKey("IMG_E5131"))
        assertEquals("img_5131", pairKey("img_5131"))
        assertEquals("20240817_193045", pairKey("20240817_193045"))
    }

    @Test fun safe_stem_removes_what_a_path_cannot_hold() {
        assertEquals("a_b_c", safeStem("a/b:c"))
        assertEquals("photo", safeStem("..."))
        assertEquals("发给妈妈的那张", safeStem("发给妈妈的那张"))
        assertEquals(100, safeStem("x".repeat(300)).length)
    }

    @Test fun a_taken_name_gets_a_number_even_when_it_is_too_long_for_one() {
        val long = "L".repeat(104)
        val first = uniqueStem(long, emptyList())
        val second = uniqueStem(long, listOf(first))
        val third = uniqueStem(long, listOf(first, second))
        assertEquals(3, listOf(first, second, third).map { safeStem(it).lowercase() }.toSet().size)
        assertTrue(safeStem(second).endsWith("_2") && safeStem(third).endsWith("_3"))
        assertEquals("a_2", uniqueStem("a", listOf("A")))
    }

    @Test fun names_stay_within_what_a_file_system_holds() {
        for (s in listOf("长".repeat(120), "😀".repeat(80), "x".repeat(300))) {
            val t = safeStem(s)
            assertTrue(t.toByteArray().size <= 200 && t.length <= 100)
            assertFalse(t.last().isHighSurrogate())
        }
    }

    @Test fun one_broken_result_does_not_take_the_others_with_it() {
        val back = sessionOf("""{"v":1,"results":[{"stem":"no id"},{"id":"j-0","stem":"a","ok":false,"sources":[]}]}""")!!
        assertEquals(listOf("j-0"), back.results.map { it.id })
    }

    @Test fun the_core_envelope_is_unpacked() {
        val ok = answer("""{"n":0,"r":{"kind":"ordinary"}}""")
        assertEquals("ordinary", ok.getString("kind"))
        try { answer("""{"n":4,"r":{"code":"not_motion_photo","message":"no clip"}}"""); fail() } catch (e: CoreException) {
            assertEquals("not_motion_photo", e.failure.code); assertEquals("no clip", e.failure.message)
        }
        try { answer("garbage"); fail() } catch (e: CoreException) { assertEquals("internal", e.failure.code) }
        try { answer("""{"n":13,"r":null}""" ); fail() } catch (e: CoreException) { assertEquals("internal", e.failure.code) }
    }

    @Test fun a_conversion_keeps_dropped_and_keep_original_as_the_core_said() {
        val c = parseConversion(answer("""{"n":0,"r":{"result":"written","content_id":null,"still_time_us":1,"keep_original":true,
            "dropped":[{"code":"samsung_sound","detail":"3 s of sound","important":true},{"code":"samsung_note","detail":"","important":false}],
            "hints":[{"code":"no_capture_time","detail":"","important":false}]}}"""))
        assertTrue(c.keepOriginal)
        assertEquals(listOf(Note("samsung_sound", "3 s of sound", true), Note("samsung_note", "", false)), c.dropped)
        assertEquals("no_capture_time", c.hints.single().code)
    }

    @Test fun the_session_survives_a_round_trip_through_json() {
        val src = Picked("content://x/1", "IMG_1.HEIC", 123, "image/heic")
        val r = ItemResult("j1-0", "IMG_1", listOf(src), true, outputs = listOf(OutFile("/f/a.HEIC", "a.HEIC", Role.Photo, 10, "a.HEIC"), OutFile("/f/a.MOV", "a.MOV", Role.Video, 20)),
            keepOriginal = true, dropped = listOf(Note("samsung_sound", "d", true)))
        val bad = ItemResult("j1-1", "IMG_2", listOf(src), false, failCode = "damaged", failMessage = "m")
        val s = Session(Dir.ToSamsung, listOf(src), listOf(r, bad), Phase.Converting, "j1", 3)
        val back = sessionOf(s.toJson())!!
        assertEquals(s, back)
        assertFalse(back.results[0].saved)          // one of its two files is not saved
        assertTrue(back.results[0].copy(outputs = back.results[0].outputs.map { it.copy(savedAs = it.name) }).saved)
    }

    @Test fun text_that_is_not_a_session_is_ignored() {
        assertNull(sessionOf("nonsense"))
        assertNull(sessionOf("""{"v":2}"""))
    }
}
