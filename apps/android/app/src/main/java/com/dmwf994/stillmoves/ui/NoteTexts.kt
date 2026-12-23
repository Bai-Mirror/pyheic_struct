package com.dmwf994.stillmoves.ui

import com.dmwf994.stillmoves.R

/** The words for the core's codes (stillmoves.h, "dropped" and "hints"). Null: a code this version does not know. */
fun droppedText(code: String): Int? = when (code) {
    "samsung_sound" -> R.string.d_samsung_sound
    "samsung_depth" -> R.string.d_samsung_depth
    "samsung_other" -> R.string.d_samsung_other
    "samsung_edit" -> R.string.d_samsung_edit
    "samsung_note" -> R.string.d_samsung_note
    "maker_note" -> R.string.d_maker_note
    "movie_location" -> R.string.d_movie_location
    "movie_time" -> R.string.d_movie_time
    "movie_device" -> R.string.d_movie_device
    "movie_lens" -> R.string.d_movie_lens
    "movie_layout" -> R.string.d_movie_layout
    "movie_tag" -> R.string.d_movie_tag
    "movie_track" -> R.string.d_movie_track
    "hdr_index" -> R.string.d_hdr_index
    else -> null
}

fun hintText(code: String): Int? = when (code) {
    "no_capture_time" -> R.string.h_no_capture_time
    "time_from_samsung_data" -> R.string.h_time_from_samsung
    "hdr_index_corrected" -> R.string.h_hdr_index
    "android_mark_unusual" -> R.string.h_android_mark_unusual
    else -> null
}
