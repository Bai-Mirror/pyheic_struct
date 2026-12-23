package com.dmwf994.stillmoves

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** What the About page shows. Unit tests run in app/. */
class LicencesTest {
    private val text = File("src/main/assets/licenses.txt").readText()

    @Test fun the_full_apache_text_is_there() {
        assertTrue("TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION" in text)
        assertTrue("END OF TERMS AND CONDITIONS" in text)
    }

    @Test fun every_entry_has_a_text() {
        val entries = text.split(Regex("(?m)^==== ")).drop(1)
        assertTrue(entries.size > 20)
        for (e in entries) assertTrue("empty: ${e.lineSequence().first()}", e.substringAfter('\n').trim().length > 40)
        assertFalse("no licence file" in text)
        for (crate in listOf("cesu8", "jni ", "motion-core", "motion-ffi", "unicode-ident", "rust-std", "compiler-builtins")) assertTrue(crate, entries.any { it.startsWith(crate) })
        assertTrue("UNICODE LICENSE" in text)
    }

    @Test fun our_own_notice_is_the_repository_s() {
        assertTrue("Copyright (c) 2025-2026 Nymiro Yi" in text)
        val licence = File("../../../LICENSE")          // not copied to every build machine
        if (licence.exists()) assertTrue(licence.readText().trim() in text)
    }
}
