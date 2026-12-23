package com.dmwf994.stillmoves.state

import com.dmwf994.stillmoves.model.Session
import com.dmwf994.stillmoves.model.sessionOf
import com.dmwf994.stillmoves.model.toJson
import java.io.File

/** The session on disk, so that a killed app comes back to where it was. Written whole, then renamed into place. */
class SessionStore(private val file: File) {
    /** Null if there is none or it cannot be read; [broken] tells the two apart. */
    fun load(): Session? = try { if (file.exists()) sessionOf(file.readText()) else null } catch (t: Throwable) { null }

    /** There is a session file, whether or not it can be read. */
    val exists get() = file.exists()

    fun save(s: Session) {
        try {
            val tmp = File(file.parentFile, file.name + ".tmp")
            tmp.writeText(s.toJson())
            if (!tmp.renameTo(file)) { file.delete(); tmp.renameTo(file) }
        } catch (e: Exception) { /* a full disk must not crash the screen; the next change writes again */ }
    }
}
