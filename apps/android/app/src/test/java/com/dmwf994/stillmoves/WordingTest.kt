package com.dmwf994.stillmoves

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** The screens promise only what was checked. Unit tests run in app/. */
class WordingTest {
    private val zh = File("src/main/res/values-zh/strings.xml").readText()
    private val en = File("src/main/res/values/strings.xml").readText()

    @Test fun no_claim_of_checks_that_did_not_happen() {
        for (claim in listOf("正在用真机", "已经保证", "照样会动", "真机上验证过")) assertFalse(claim, claim in zh)
        for (claim in listOf("We are checking", "guaranteed", "still move", "being tested")) assertFalse(claim, claim in en)
    }

    @Test fun texts_about_the_iphone_files_do_not_fix_the_format_or_speak_of_android() {
        for (s in listOf(zh, en)) {
            val all = s.lines().filter { "name=\"home_body_a\"" in it || "name=\"tip_two_files\"" in it }
            assertTrue(all.size == 2 && all.all { "JPG" in it && "HEIC" in it })
            val import = s.lines().first { "name=\"tip_iphone_import\"" in it }
            assertFalse(import, "安卓" in import || "Android" in import)
        }
    }

    @Test fun what_was_not_tried_on_a_real_phone_is_said() {
        assertTrue("还没在真手机上试过" in zh)
        assertTrue("have not been tried on real phones" in en)
    }
}
