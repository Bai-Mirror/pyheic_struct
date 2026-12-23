package com.dmwf994.stillmoves.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.dmwf994.stillmoves.R

// Spacing of the system (tokens.json): 4 8 12 16 24 32. Radii: 6 12 20 pill.
val Radius = 12.dp
val RadiusLg = 20.dp
val RadiusSm = 6.dp
val Touch = 48.dp

@Composable
fun ZText(text: String, style: TextStyle, modifier: Modifier = Modifier, color: Color = Zy.c.ink, textAlign: TextAlign? = null) =
    Text(text, modifier, color = color, style = style, textAlign = textAlign)

@Composable
fun Ico(path: String, tint: Color, modifier: Modifier = Modifier, size: Dp = 20.dp, desc: String? = null, fill: Boolean = false) {
    Image(
        rememberIcon(path, tint, fill), contentDescription = desc,
        modifier = modifier.size(size).let { if (desc == null) it.clearAndSetSemantics { } else it },
    )
}

enum class BtnKind { Primary, Soft, Outline, Ghost }

@Composable
fun ZyButton(label: String, onClick: () -> Unit, modifier: Modifier = Modifier, kind: BtnKind = BtnKind.Soft, icon: String? = null, enabled: Boolean = true, block: Boolean = true) {
    val c = Zy.c
    val bg = when { !enabled -> c.sunken; kind == BtnKind.Primary -> c.accent; kind == BtnKind.Soft -> c.accentSoft; else -> Color.Transparent }
    val fg = when { !enabled -> c.inkMuted; kind == BtnKind.Primary -> c.accentOn; else -> c.ink }
    val shape = CircleShape
    Row(
        (if (block) modifier.fillMaxWidth() else modifier).heightIn(min = Touch).clip(shape).background(bg)
            .let { if (kind == BtnKind.Outline) it.border(1.dp, if (enabled) c.lineStrong else c.line, shape) else it }
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 24.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) Ico(icon, fg)
        ZText(label, ZyType.label, color = fg, textAlign = TextAlign.Center, modifier = Modifier.weight(1f, fill = false))
    }
}

@Composable
fun IconBtn(icon: String, desc: String, onClick: () -> Unit, modifier: Modifier = Modifier) {
    Box(modifier.size(Touch).clip(CircleShape).clickable(role = Role.Button, onClick = onClick), contentAlignment = Alignment.Center) {
        Ico(icon, Zy.c.ink, desc = desc, size = 24.dp)
    }
}

/** A screen: top bar (title at the left, back arrow), a scrolling body, and an optional bar of actions at the bottom. */
@Composable
fun Page(
    title: String, onBack: (() -> Unit)?, modifier: Modifier = Modifier,
    actions: @Composable RowScope.() -> Unit = {},
    bar: (@Composable ColumnScope.() -> Unit)? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    val c = Zy.c
    Box(modifier.fillMaxSize().background(c.surface)) {
        Column(Modifier.align(Alignment.TopCenter).fillMaxHeight().widthIn(max = 640.dp).fillMaxWidth().windowInsetsPadding(WindowInsets.safeDrawing)) {
            Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                if (onBack != null) IconBtn(Ic.arrowL, stringResource(R.string.back), onBack) else Spacer(Modifier.width(8.dp))
                ZText(title, ZyType.titleCompact, Modifier.weight(1f).padding(horizontal = 8.dp).semantics { heading() })
                actions()
            }
            Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) { content() }
            if (bar != null) {
                Column(
                    Modifier.fillMaxWidth().background(c.surface).drawBehind { drawLine(c.line, Offset(0f, 0f), Offset(size.width, 0f), 1.dp.toPx()) }
                        .padding(horizontal = 16.dp, vertical = 12.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) { bar() }
            }
        }
    }
}

@Composable
fun Card(modifier: Modifier = Modifier, padding: PaddingValues = PaddingValues(16.dp), content: @Composable ColumnScope.() -> Unit) {
    val c = Zy.c
    val shape = RoundedCornerShape(RadiusLg)
    Column(modifier.fillMaxWidth().clip(shape).background(c.raised).border(1.dp, c.line, shape).padding(padding), verticalArrangement = Arrangement.spacedBy(12.dp), content = content)
}

/** A card that holds rows separated by lines. */
@Composable
fun RowsCard(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    val c = Zy.c
    val shape = RoundedCornerShape(RadiusLg)
    Column(modifier.fillMaxWidth().clip(shape).background(c.raised).border(1.dp, c.line, shape), content = content)
}

@Composable
fun RowsDivider() {
    Box(Modifier.fillMaxWidth().height(1.dp).background(Zy.c.line))
}

@Composable
fun ListRow(lead: (@Composable () -> Unit)?, title: String, meta: String?, modifier: Modifier = Modifier, trail: (@Composable () -> Unit)? = null, footer: (@Composable ColumnScope.() -> Unit)? = null) {
    Column(modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.Top) {
            lead?.invoke()
            Column(Modifier.weight(1f)) {
                ZText(title, ZyType.numeric)
                if (meta != null) ZText(meta, ZyType.caption, color = Zy.c.inkMuted)
            }
            trail?.invoke()
        }
        footer?.invoke(this)
    }
}

enum class Tone { Success, Warning, Danger, Info }

@Composable
fun Banner(tone: Tone, icon: String, title: String, text: String?, modifier: Modifier = Modifier, alert: Boolean = false, footer: (@Composable ColumnScope.() -> Unit)? = null) {
    val c = Zy.c
    val (bg, edge, fg) = when (tone) {
        Tone.Success -> Triple(c.successSoft, c.success, c.success)
        Tone.Warning -> Triple(c.warningSoft, c.warningFill, c.warning)
        Tone.Danger -> Triple(c.dangerSoft, c.danger, c.danger)
        Tone.Info -> Triple(c.surface, c.lineStrong, c.ink)
    }
    val shape = RoundedCornerShape(Radius)
    Row(
        modifier.fillMaxWidth().clip(shape).background(bg).border(1.dp, edge, shape).padding(12.dp)
            .semantics(mergeDescendants = true) { liveRegion = if (alert) LiveRegionMode.Assertive else LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Ico(icon, fg, Modifier.padding(top = 2.dp))
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            ZText(title, ZyType.label.copy(fontWeight = androidx.compose.ui.text.font.FontWeight.Bold, lineHeight = 22.sp))
            if (text != null) ZText(text, ZyType.label.copy(fontWeight = androidx.compose.ui.text.font.FontWeight.Normal, lineHeight = 22.sp))
            footer?.invoke(this)
        }
    }
}

enum class TagKind { Success, Outline }

@Composable
fun Tag(label: String, kind: TagKind, modifier: Modifier = Modifier, icon: String? = null) {
    val c = Zy.c
    val shape = CircleShape
    val bg = if (kind == TagKind.Success) c.successSoft else Color.Transparent
    val fg = if (kind == TagKind.Success) c.success else c.ink
    Row(
        modifier.clip(shape).background(bg).let { if (kind == TagKind.Outline) it.border(1.dp, c.lineStrong, shape) else it }.padding(horizontal = 12.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) Ico(icon, fg, size = 16.dp)
        ZText(label, ZyType.caption, color = fg)
    }
}

@Composable
fun Progress(pct: Float, desc: String, modifier: Modifier = Modifier) {
    val c = Zy.c
    Box(
        modifier.fillMaxWidth().height(8.dp).clip(CircleShape).background(c.track)
            .semantics { contentDescription = desc; progressBarRangeInfo = ProgressBarRangeInfo(pct.coerceIn(0f, 1f), 0f..1f) },
    ) {
        Box(Modifier.fillMaxHeight().fillMaxWidth(pct.coerceIn(0f, 1f)).background(c.data))
    }
}

/** A short list of facts, each with a small icon. */
@Composable
fun Facts(items: List<Pair<String, String>>, modifier: Modifier = Modifier) {
    val c = Zy.c
    Column(modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        items.forEach { (icon, text) ->
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.Top) {
                Ico(icon, if (icon == Ic.ok || icon == Ic.check) c.success else if (icon == Ic.warn) c.warning else c.inkMuted, Modifier.padding(top = 4.dp))
                ZText(text, ZyType.body)
            }
        }
    }
}
