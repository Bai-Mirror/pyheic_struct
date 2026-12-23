package com.dmwf994.stillmoves

import com.dmwf994.stillmoves.model.Dir
import com.dmwf994.stillmoves.model.Picked
import com.dmwf994.stillmoves.model.Reason
import com.dmwf994.stillmoves.model.plan
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class PairingTest {
    private fun f(name: String, mime: String? = null) = Picked("content://x/$name", name, 1000, mime)

    @Test fun toIphone_every_photo_is_a_unit_and_a_video_is_refused() {
        val p = plan(Dir.ToIphone, listOf(f("a.jpg"), f("b.HEIC"), f("c.MOV"), f("notes.txt", "text/plain")))
        assertEquals(listOf("a", "b"), p.units.map { it.stem })
        assertEquals(listOf(Reason.NotPhoto, Reason.NotMedia), p.lonely.map { it.reason })
    }

    @Test fun toSamsung_pairs_by_number_ignoring_case_and_order() {
        val p = plan(Dir.ToSamsung, listOf(f("img_4821.mov"), f("IMG_4822.HEIC"), f("IMG_4821.HEIC"), f("IMG_4822.MOV")))
        assertEquals(listOf("img_4821".let { "IMG_4821" }, "IMG_4822"), p.units.map { it.stem })
        assertTrue(p.lonely.isEmpty())
        assertEquals("IMG_4821.HEIC", p.units[0].sources[0].name)
        assertEquals("img_4821.mov", p.units[0].sources[1].name)
    }

    @Test fun toSamsung_edited_photo_pairs_with_the_original_number() {
        val p = plan(Dir.ToSamsung, listOf(f("IMG_E5131.JPG"), f("IMG_5131.MOV")))
        assertEquals(1, p.units.size)
        assertEquals("IMG_E5131", p.units[0].stem)
    }

    @Test fun toSamsung_names_what_is_missing() {
        val p = plan(Dir.ToSamsung, listOf(f("IMG_5007.HEIC"), f("IMG_5210.MOV"), f("IMG_4821.HEIC"), f("IMG_4821.MOV")))
        assertEquals(1, p.units.size)
        val byName = p.lonely.associateBy { it.file.name }
        assertEquals(Reason.NeedsVideo, byName.getValue("IMG_5007.HEIC").reason)
        assertEquals("IMG_5007.MOV", byName.getValue("IMG_5007.HEIC").missingName)
        assertEquals(Reason.NeedsPhoto, byName.getValue("IMG_5210.MOV").reason)
        assertEquals("IMG_5210.HEIC", byName.getValue("IMG_5210.MOV").missingName)
    }

    @Test fun toSamsung_a_second_file_with_the_same_number_is_a_duplicate() {
        val p = plan(Dir.ToSamsung, listOf(f("A.HEIC"), f("A.JPG"), f("A.MOV"), f("A.MP4")))
        assertEquals(1, p.units.size)
        assertEquals(listOf(Reason.Duplicate, Reason.Duplicate), p.lonely.map { it.reason })
    }

    @Test fun toSamsung_other_files_are_not_media() {
        val p = plan(Dir.ToSamsung, listOf(f("readme.txt", "text/plain"), f("A.HEIC"), f("A.MOV")))
        assertEquals(Reason.NotMedia, p.lonely.single().reason)
        assertEquals(1, p.units.size)
    }

    @Test fun mime_is_used_when_the_name_has_no_known_extension() {
        val p = plan(Dir.ToIphone, listOf(f("IMG_0001", "image/heic")))
        assertEquals(1, p.units.size)
    }

    @Test fun empty_choice_gives_an_empty_plan() {
        assertTrue(plan(Dir.ToSamsung, emptyList()).units.isEmpty())
    }
}
