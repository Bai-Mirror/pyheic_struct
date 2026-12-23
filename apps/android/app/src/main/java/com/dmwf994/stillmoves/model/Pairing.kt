package com.dmwf994.stillmoves.model

/** One thing to convert: one photo (to iPhone) or one photo with its video (to Samsung). */
data class Piece(val stem: String, val sources: List<Picked>)

enum class Reason { NeedsVideo, NeedsPhoto, Duplicate, NotPhoto, NotMedia }

/** A chosen file that cannot be converted as chosen, and why. */
data class Lonely(val file: Picked, val reason: Reason, val missingName: String? = null)

data class Plan(val units: List<Piece>, val lonely: List<Lonely>)

/**
 * Sort the chosen files into things that can be converted and files that cannot, and say what is missing.
 * Pairing is by number in the name (IMG_4821.HEIC and IMG_4821.MOV, case ignored; IMG_E4821 is the edited IMG_4821).
 */
fun plan(dir: Dir, files: List<Picked>): Plan = when (dir) {
    Dir.ToIphone -> Plan(
        files.filter { it.kind == FileKind.Photo }.map { Piece(it.stem, listOf(it)) },
        files.filter { it.kind != FileKind.Photo }.map { Lonely(it, if (it.kind == FileKind.Video) Reason.NotPhoto else Reason.NotMedia) },
    )
    Dir.ToSamsung -> pairUp(files)
}

private fun pairUp(files: List<Picked>): Plan {
    val groups = LinkedHashMap<String, MutableList<Picked>>()
    val lonely = ArrayList<Lonely>()
    for (f in files) {
        if (f.kind == FileKind.Other) lonely += Lonely(f, Reason.NotMedia) else groups.getOrPut(pairKey(f.stem)) { ArrayList() } += f
    }
    val units = ArrayList<Piece>()
    for ((_, g) in groups) {
        val photos = g.filter { it.kind == FileKind.Photo }
        val videos = g.filter { it.kind == FileKind.Video }
        when {
            photos.isNotEmpty() && videos.isNotEmpty() -> {
                units += Piece(photos[0].stem, listOf(photos[0], videos[0]))
                (photos.drop(1) + videos.drop(1)).forEach { lonely += Lonely(it, Reason.Duplicate) }
            }
            photos.isNotEmpty() -> photos.forEachIndexed { i, p ->
                lonely += if (i == 0) Lonely(p, Reason.NeedsVideo, p.stem + ".MOV") else Lonely(p, Reason.Duplicate)
            }
            else -> videos.forEachIndexed { i, v ->
                lonely += if (i == 0) Lonely(v, Reason.NeedsPhoto, v.stem + ".HEIC") else Lonely(v, Reason.Duplicate)
            }
        }
    }
    return Plan(units, lonely)
}
