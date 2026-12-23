package com.dmwf994.stillmoves.ui

import android.text.format.Formatter
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.dmwf994.stillmoves.R
import com.dmwf994.stillmoves.core.Note
import com.dmwf994.stillmoves.model.Dir
import com.dmwf994.stillmoves.model.FileKind
import com.dmwf994.stillmoves.model.ItemResult
import com.dmwf994.stillmoves.model.Lonely
import com.dmwf994.stillmoves.model.Picked
import com.dmwf994.stillmoves.model.Plan
import com.dmwf994.stillmoves.model.Reason
import com.dmwf994.stillmoves.model.Role as OutRole
import com.dmwf994.stillmoves.model.extOf
import com.dmwf994.stillmoves.state.Notice
import com.dmwf994.stillmoves.work.Saver

@Composable
private fun size(bytes: Long): String = Formatter.formatShortFileSize(LocalContext.current, bytes)

// ---------------------------------------------------------------- home

@Composable
fun HomeScreen(dir: Dir, onDir: (Dir) -> Unit, onPick: () -> Unit, onAbout: () -> Unit) {
    val toSamsung = dir == Dir.ToSamsung
    Page(
        stringResource(R.string.app_name), null,
        actions = { IconBtn(Ic.info, stringResource(R.string.about), onAbout) },
        bar = {
            ZText(stringResource(if (toSamsung) R.string.home_note_b else R.string.home_note_a), ZyType.caption, color = Zy.c.inkMuted)
            ZyButton(stringResource(if (toSamsung) R.string.pick_both else R.string.pick_photos), onPick, kind = BtnKind.Primary, icon = Ic.image)
        },
    ) {
        Segmented(dir, onDir)
        Card {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                val seed = if (toSamsung) 11 else 3
                Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    FauxPhoto(seed, live = toSamsung)
                    ZText(stringResource(if (toSamsung) R.string.cap_iphone else R.string.cap_samsung), ZyType.caption, color = Zy.c.inkMuted, textAlign = TextAlign.Center)
                }
                Ico(Ic.arrowR, Zy.c.inkMuted)
                Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    FauxPhoto(seed, live = !toSamsung)
                    ZText(stringResource(if (toSamsung) R.string.cap_samsung else R.string.cap_iphone), ZyType.caption, color = Zy.c.inkMuted, textAlign = TextAlign.Center)
                }
            }
            ZText(stringResource(if (toSamsung) R.string.home_body_b else R.string.home_body_a), ZyType.body)
            ZText(stringResource(R.string.home_local), ZyType.caption, color = Zy.c.inkMuted)
        }
        if (toSamsung) Banner(Tone.Info, Ic.info, stringResource(R.string.gallery_title), stringResource(R.string.gallery_text))
        @OptIn(ExperimentalLayoutApi::class)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Tag(stringResource(R.string.brand_samsung), TagKind.Success, icon = Ic.ok)
            Tag(stringResource(R.string.brand_xiaomi), TagKind.Outline)
            Tag(stringResource(R.string.brand_huawei), TagKind.Outline)
        }
    }
}

@Composable
private fun Segmented(dir: Dir, onDir: (Dir) -> Unit) {
    val c = Zy.c
    Row(
        Modifier.fillMaxWidth().height(IntrinsicSize.Min).clip(CircleShape).background(c.sunken).border(1.dp, c.lineStrong, CircleShape).padding(4.dp).selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        listOf(Dir.ToIphone to R.string.dir_iphone, Dir.ToSamsung to R.string.dir_samsung).forEach { (d, label) ->
            val on = d == dir
            Box(
                Modifier.weight(1f).fillMaxHeight().heightIn(min = 44.dp).clip(CircleShape)
                    .background(if (on) c.raised else androidx.compose.ui.graphics.Color.Transparent)
                    .let { if (on) it.border(1.5.dp, c.ink, CircleShape) else it }
                    .selectable(selected = on, role = Role.RadioButton, onClick = { onDir(d) })
                    .padding(horizontal = 8.dp, vertical = 8.dp),
                contentAlignment = Alignment.Center,
            ) { ZText(stringResource(label), ZyType.label, textAlign = TextAlign.Center) }
        }
    }
}

// ---------------------------------------------------------------- chosen files

@Composable
fun ChosenScreen(dir: Dir, plan: Plan, hasResults: Boolean, onRemove: (String) -> Unit, onConvert: () -> Unit, onAdd: () -> Unit, onBack: () -> Unit) {
    val toSamsung = dir == Dir.ToSamsung
    val n = plan.units.size
    val lonely = plan.lonely
    val allFiles = plan.units.sumOf { it.sources.size } + lonely.size
    val title = when {
        lonely.isNotEmpty() && toSamsung -> pluralStringResource(R.plurals.title_missing, lonely.size, lonely.size)
        lonely.isNotEmpty() -> pluralStringResource(R.plurals.title_chosen, allFiles, allFiles)
        toSamsung -> pluralStringResource(R.plurals.title_paired, n, n)
        else -> pluralStringResource(R.plurals.title_chosen, n, n)
    }
    Page(title, onBack, bar = {
        val convertLabel = stringResource(if (toSamsung) R.string.convert_samsung else R.string.convert_iphone)
        when {
            n == 0 -> ZyButton(stringResource(if (toSamsung) R.string.add_missing else R.string.add_more), onAdd, kind = BtnKind.Primary, icon = Ic.plus)
            lonely.isNotEmpty() && toSamsung -> {
                ZyButton(stringResource(R.string.add_missing), onAdd, kind = BtnKind.Primary, icon = Ic.plus)
                ZyButton(pluralStringResource(R.plurals.convert_paired, n, n), onConvert, kind = BtnKind.Soft)
            }
            lonely.isNotEmpty() -> {
                ZyButton(pluralStringResource(R.plurals.convert_only, n, n), onConvert, kind = BtnKind.Primary)
                ZyButton(stringResource(R.string.add_more), onAdd, kind = BtnKind.Ghost, icon = Ic.plus)
            }
            else -> {
                ZyButton(convertLabel, onConvert, kind = BtnKind.Primary)
                ZyButton(stringResource(R.string.add_more), onAdd, kind = BtnKind.Ghost, icon = Ic.plus)
            }
        }
    }) {
        if (hasResults) ZText(stringResource(R.string.others_kept), ZyType.caption, color = Zy.c.inkMuted)
        if (toSamsung && lonely.isEmpty()) {
            ZText(pluralStringResource(R.plurals.paired_caption, n, allFiles, n), ZyType.caption, color = Zy.c.inkMuted)
        }
        if (lonely.isNotEmpty()) {
            if (toSamsung) Banner(Tone.Warning, Ic.warn, pluralStringResource(R.plurals.miss_title, lonely.size, lonely.size),
                if (n > 0) pluralStringResource(R.plurals.miss_text, n, n) else stringResource(R.string.miss_text_none))
            else Banner(Tone.Warning, Ic.warn, pluralStringResource(R.plurals.skip_title, lonely.size, lonely.size), stringResource(R.string.skip_text))
            RowsCard {
                lonely.forEachIndexed { i, l ->
                    if (i > 0) RowsDivider()
                    LonelyRow(l, onAdd, onRemove)
                }
            }
        }
        if (n > 0) {
            if (lonely.isNotEmpty() && toSamsung) ZText(pluralStringResource(R.plurals.paired_heading, n, n), ZyType.heading)
            RowsCard {
                plan.units.forEachIndexed { i, u ->
                    if (i > 0) RowsDivider()
                    val photo = u.sources[0]
                    val video = u.sources.getOrNull(1)
                    if (toSamsung && video != null) ListRow(
                        lead = { Thumb(null, photo.uri, false) }, title = u.stem,
                        meta = stringResource(R.string.pair_meta, extOf(photo.name).uppercase(), extOf(video.name).uppercase()),
                        trail = { Tag(stringResource(R.string.paired), TagKind.Success, icon = Ic.ok) },
                    ) else ListRow(
                        lead = { Thumb(null, photo.uri, false) }, title = photo.name,
                        meta = listOfNotNull(extOf(photo.name).uppercase().ifEmpty { null }, photo.size.takeIf { it >= 0 }?.let { size(it) }).joinToString(" · "),
                        trail = { IconBtn(Ic.x, stringResource(R.string.remove_file, photo.name), { onRemove(photo.uri) }) },
                    )
                }
            }
        }
    }
}

@Composable
private fun LonelyRow(l: Lonely, onAdd: () -> Unit, onRemove: (String) -> Unit) {
    val f = l.file
    val why = when (l.reason) {
        Reason.NeedsVideo -> stringResource(R.string.why_needs_video, l.missingName.orEmpty())
        Reason.NeedsPhoto -> stringResource(R.string.why_needs_photo, l.missingName.orEmpty(), f.stem + ".JPG")
        Reason.Duplicate -> stringResource(R.string.why_duplicate)
        Reason.NotPhoto -> stringResource(R.string.why_not_photo)
        Reason.NotMedia -> stringResource(R.string.why_not_media)
    }
    val canAdd = l.reason == Reason.NeedsVideo || l.reason == Reason.NeedsPhoto
    ListRow(
        lead = { Thumb(null, f.uri, f.kind != FileKind.Photo) }, title = f.name, meta = null,
        footer = {
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                Ico(Ic.warn, Zy.c.danger, Modifier.padding(top = 2.dp), size = 16.dp)
                ZText(why, ZyType.caption)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (canAdd) ZyButton(stringResource(R.string.add_one), onAdd, kind = BtnKind.Outline, icon = Ic.plus, block = false)
                ZyButton(stringResource(R.string.drop_one), { onRemove(f.uri) }, kind = BtnKind.Ghost, block = false)
            }
        },
    )
}

// ---------------------------------------------------------------- converting

@Composable
fun ConvertingScreen(dir: Dir, finished: Int, total: Int, onStop: () -> Unit) {
    Page(stringResource(R.string.converting_title), null, bar = { ZyButton(stringResource(R.string.stop), onStop, kind = BtnKind.Outline) }) {
        Card {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                CircularProgressIndicator(Modifier.size(20.dp), color = Zy.c.accent, trackColor = Zy.c.track, strokeWidth = 2.dp)
                ZText(stringResource(if (dir == Dir.ToIphone) R.string.converting_iphone else R.string.converting_samsung), ZyType.label, color = Zy.c.inkMuted)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.Bottom) {
                ZText(stringResource(R.string.conv_pre), ZyType.label, color = Zy.c.inkMuted, modifier = Modifier.padding(bottom = 4.dp))
                ZText(finished.toString(), ZyType.figure)
                ZText(stringResource(R.string.conv_post, total), ZyType.label, color = Zy.c.inkMuted, modifier = Modifier.padding(bottom = 4.dp).weight(1f, fill = false))
            }
            Progress(if (total == 0) 0f else finished.toFloat() / total, "$finished / $total")
            ZText("$finished / $total", ZyType.caption, color = Zy.c.inkMuted)
            ZText(stringResource(R.string.converting_note), ZyType.caption, color = Zy.c.inkMuted)
        }
    }
}

// ---------------------------------------------------------------- results

@Composable
fun ResultScreen(
    dir: Dir, results: List<ItemResult>, saving: Boolean, notice: Notice?,
    onSave: () -> Unit, onShare: () -> Unit, onAgain: () -> Unit, onPick: () -> Unit,
    onRetry: (String) -> Unit, onReplace: (String) -> Unit, onBack: () -> Unit,
) {
    val ok = results.filter { it.ok }
    val bad = results.filter { !it.ok }
    val allSaved = ok.isNotEmpty() && ok.all { it.saved }
    val title = when {
        ok.isEmpty() -> stringResource(R.string.title_failed)
        bad.isNotEmpty() -> pluralStringResource(R.plurals.title_part, ok.size, ok.size)
        else -> stringResource(R.string.title_done)
    }
    Page(title, onBack, bar = {
        when {
            ok.isEmpty() -> ZyButton(stringResource(R.string.choose_again), onPick, kind = BtnKind.Primary, icon = Ic.image)
            allSaved -> {
                ZyButton(stringResource(R.string.share), onShare, kind = BtnKind.Primary, icon = Ic.share)
                ZyButton(stringResource(R.string.again), onAgain, kind = BtnKind.Outline)
            }
            else -> {
                ZyButton(stringResource(if (saving) R.string.saving else if (notice != null) R.string.save_again else R.string.save), onSave, kind = BtnKind.Primary, icon = Ic.save, enabled = !saving)
                ZyButton(stringResource(if (notice != null) R.string.share_first else R.string.share), onShare, kind = BtnKind.Outline, icon = Ic.share)
            }
        }
    }) {
        // the headline
        val files = ok.sumOf { it.outputs.size }
        // a failed save is the news of this moment: it replaces the headline instead of sitting under a cheerful one
        if (notice == null || ok.isEmpty()) when {
            ok.isEmpty() -> Card {
                Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Ico(Ic.err, Zy.c.danger, size = 32.dp)
                    ZText(pluralStringResource(R.plurals.none_done, bad.size, bad.size), ZyType.heading, textAlign = TextAlign.Center)
                    ZText(stringResource(R.string.originals_untouched), ZyType.body, color = Zy.c.inkMuted, textAlign = TextAlign.Center)
                }
            }
            bad.isNotEmpty() -> Banner(Tone.Warning, Ic.warn, stringResource(R.string.part_title, ok.size, bad.size), stringResource(R.string.originals_untouched))
            allSaved -> Banner(Tone.Success, Ic.ok, stringResource(R.string.saved_title), pluralStringResource(R.plurals.saved_text, files, files, Saver.FOLDER))
            else -> Banner(Tone.Success, Ic.ok, pluralStringResource(R.plurals.all_done, ok.size, ok.size), stringResource(R.string.not_saved_yet))
        }
        if (bad.isNotEmpty() && allSaved) Banner(Tone.Success, Ic.ok, stringResource(R.string.saved_title), pluralStringResource(R.plurals.saved_text, files, files, Saver.FOLDER))
        when (notice) {
            is Notice.NoSpace -> Banner(Tone.Danger, Ic.err, stringResource(R.string.not_saved), if (notice.missing > 0)
                pluralStringResource(R.plurals.nospace_text, notice.files, notice.files, size(notice.missing)) else stringResource(R.string.nospace_unknown), alert = true)
            is Notice.Verify -> Banner(Tone.Danger, Ic.err, stringResource(R.string.not_saved), stringResource(R.string.verify_text, notice.name), alert = true)
            is Notice.SaveFailed -> Banner(Tone.Danger, Ic.err, stringResource(R.string.not_saved), stringResource(R.string.save_failed_text) + (notice.reason?.let { "\n$it" } ?: ""), alert = true)
            null -> {}
        }
        val keep = ok.count { it.keepOriginal }
        if (keep > 0) Banner(Tone.Warning, Ic.warn, pluralStringResource(R.plurals.keep_title, keep, keep), stringResource(R.string.keep_text))

        if (bad.isNotEmpty()) {
            if (ok.isNotEmpty()) ZText(pluralStringResource(R.plurals.failed_heading, bad.size, bad.size), ZyType.heading)
            RowsCard {
                bad.forEachIndexed { i, r ->
                    if (i > 0) RowsDivider()
                    FailedRow(r, onRetry, onReplace)
                }
            }
        }
        if (ok.isNotEmpty()) {
            if (bad.isNotEmpty()) ZText(pluralStringResource(R.plurals.done_heading, ok.size, ok.size), ZyType.heading)
            RowsCard {
                ok.forEachIndexed { i, r ->
                    if (i > 0) RowsDivider()
                    DoneRow(dir, r)
                }
            }
            SendTips(dir)
        }
    }
}

@Composable
private fun DoneRow(dir: Dir, r: ItemResult) {
    val photo = r.outputs.first { it.role == OutRole.Photo }
    val kind = stringResource(if (dir == Dir.ToIphone) R.string.kind_live else R.string.kind_motion)
    val parts = listOfNotNull(
        kind, if (dir == Dir.ToIphone) stringResource(R.string.photo_plus_video) else null, size(r.bytes),
    )
    ListRow(
        lead = { Thumb(photo.path, null, false) }, title = photo.savedAs ?: photo.name, meta = parts.joinToString(" · "),
        trail = if (r.saved) ({ Tag(stringResource(R.string.saved_tag), TagKind.Success, icon = Ic.ok) }) else null,
        footer = if (r.dropped.isEmpty() && r.hints.isEmpty() && !r.keepOriginal) null else ({ NotesBlock(r) }),
    )
}

@Composable
private fun NotesBlock(r: ItemResult) {
    val c = Zy.c
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        if (r.keepOriginal) Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Ico(Ic.warn, c.warning, Modifier.padding(top = 2.dp), size = 16.dp)
            ZText(stringResource(R.string.keep_original_row), ZyType.caption)
        }
        r.dropped.forEach { n ->
            ZText(stringResource(if (n.important) R.string.dropped_important else R.string.dropped_plain, droppedLabel(n)) + detailOf(n, droppedText(n.code) != null), ZyType.caption, color = c.inkMuted)
        }
        r.hints.forEach { n -> ZText(hintLabel(n), ZyType.caption, color = c.inkMuted) }
    }
}

/** The core's own words under the label; for a code we do not know, at least the code. */
private fun detailOf(n: Note, known: Boolean) = when {
    n.detail.isNotBlank() -> "\n${n.detail}"
    known -> ""
    else -> "\n${n.code}"
}

@Composable
private fun droppedLabel(n: Note): String = stringResource(droppedText(n.code) ?: R.string.note_other)

/** A hint in words; one this version does not know is "other", followed by what the core said. */
@Composable
private fun hintLabel(n: Note): String = hintText(n.code)?.let { stringResource(it) }
    ?: (stringResource(R.string.note_other) + " · " + n.detail.ifBlank { n.code })

@Composable
private fun FailedRow(r: ItemResult, onRetry: (String) -> Unit, onReplace: (String) -> Unit) {
    val first = r.sources.first()
    ListRow(
        lead = { Thumb(null, first.uri, first.kind != FileKind.Photo) },
        title = if (r.sources.size > 1) r.stem else first.name, meta = null,
        footer = {
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                Ico(Ic.err, Zy.c.danger, Modifier.padding(top = 2.dp), size = 16.dp)
                ZText(failText(r), ZyType.caption)
            }
            if (r.failCode == "interrupted") ZyButton(stringResource(R.string.try_again), { onRetry(r.id) }, kind = BtnKind.Outline, block = false)
            else ZyButton(stringResource(R.string.replace_one), { onReplace(r.id) }, kind = BtnKind.Outline, icon = Ic.plus, block = false)
        },
    )
}

@Composable
fun failText(r: ItemResult): String {
    val base = when (r.failCode) {
        "not_motion_photo" -> R.string.f_not_motion
        "coming" -> R.string.f_coming
        "truncated" -> R.string.f_truncated
        "damaged" -> R.string.f_damaged
        "unknown_format" -> R.string.f_unknown_format
        "video_missing" -> R.string.f_video_missing
        "already_motion_photo" -> R.string.f_already
        "pair_mismatch" -> R.string.f_pair_mismatch
        "pair_id_missing" -> R.string.f_pair_id_missing
        "invalid_content_id" -> R.string.f_invalid_id
        "unsupported" -> R.string.f_unsupported
        "too_large" -> R.string.f_too_large
        "output_exists" -> R.string.f_output_exists
        "io" -> R.string.f_io
        "self_check" -> R.string.f_self_check
        "unreadable" -> R.string.f_unreadable
        "no_space" -> R.string.f_no_space
        "interrupted" -> R.string.f_interrupted
        else -> R.string.f_internal
    }
    val more = if (r.failCode in setOf("unsupported", "io", "unreadable") && !r.failMessage.isNullOrBlank()) "\n" + r.failMessage else ""
    return stringResource(base) + more
}

@Composable
private fun SendTips(dir: Dir) {
    Card {
        ZText(stringResource(R.string.tips_title), ZyType.heading)
        val items = buildList {
            if (dir == Dir.ToIphone) add(Ic.ok to stringResource(R.string.tip_two_files))
            add(Ic.ok to stringResource(R.string.tip_original))
            add(Ic.warn to stringResource(R.string.tip_chat))
            add(Ic.info to stringResource(if (dir == Dir.ToIphone) R.string.tip_iphone_import else R.string.gallery_text))
        }
        Facts(items)
    }
}
