package com.dmwf994.stillmoves

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.dmwf994.stillmoves.core.Note
import com.dmwf994.stillmoves.model.Dir
import com.dmwf994.stillmoves.model.ItemResult
import com.dmwf994.stillmoves.model.OutFile
import com.dmwf994.stillmoves.model.Phase
import com.dmwf994.stillmoves.model.Picked
import com.dmwf994.stillmoves.model.Role
import com.dmwf994.stillmoves.model.Session
import com.dmwf994.stillmoves.model.sessionOf
import com.dmwf994.stillmoves.model.toJson
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith

/** org.json on Android answers differently from the JVM library for JSON null (it says "null"), so this runs on the device. */
@RunWith(AndroidJUnit4::class)
class SessionJsonDeviceTest {
    @Test fun nulls_come_back_as_nulls() {
        val src = Picked("file:///a", "a.heic", -1, null)
        val ok = ItemResult("j-0", "a", listOf(src), true, outputs = listOf(OutFile("/f/a.HEIC", "a.HEIC", Role.Photo, 10, null)), dropped = listOf(Note("x", "", false)))
        val bad = ItemResult("j-1", "b", listOf(src), false, failCode = "damaged", failMessage = null)
        val s = Session(Dir.ToIphone, listOf(src), listOf(ok, bad), Phase.Idle, "j", 2)
        val back = sessionOf(s.toJson())!!
        assertEquals(s, back)
        assertNull(back.files[0].mime)
        assertNull(back.results[0].outputs[0].savedAs)
        assertFalse(back.results[0].saved)
        assertNull(back.results[1].failMessage)
    }
}
