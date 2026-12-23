package com.dmwf994.stillmoves.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

/** The colours of design/system/tokens.json, both faces. Only colours differ between day and night; sizes are shared. */
@Immutable
class ZyColors(
    val dark: Boolean,
    val surface: Color, val raised: Color, val sunken: Color,
    val ink: Color, val inkMuted: Color, val line: Color, val lineStrong: Color,
    val accent: Color, val accentOn: Color, val accentText: Color, val accentSoft: Color,
    val success: Color, val successSoft: Color, val successFill: Color,
    val warning: Color, val warningSoft: Color, val warningFill: Color,
    val danger: Color, val dangerSoft: Color, val dangerFill: Color,
    val data: Color, val track: Color,
)

val DayColors = ZyColors(
    dark = false,
    surface = Color(0xFFEDF1FF), raised = Color(0xFFFFFFFF), sunken = Color(0xFFD8E0FC),
    ink = Color(0xFF1E2356), inkMuted = Color(0xFF414A9C), line = Color(0xFFCFD9F8), lineStrong = Color(0xFF6272D6),
    accent = Color(0xFF4A3FC4), accentOn = Color(0xFFFFFFFF), accentText = Color(0xFF4236B8), accentSoft = Color(0xFFE6E4FB),
    success = Color(0xFF0B6F6A), successSoft = Color(0xFFDAF3EE), successFill = Color(0xFF0F8F86),
    warning = Color(0xFF8A4B00), warningSoft = Color(0xFFFDF1DA), warningFill = Color(0xFFB56A00),
    danger = Color(0xFFB3203A), dangerSoft = Color(0xFFFDE6EA), dangerFill = Color(0xFFC9283F),
    data = Color(0xFF5569D8), track = Color(0xFFDAE2FD),
)

val NightColors = ZyColors(
    dark = true,
    surface = Color(0xFF290610), raised = Color(0xFF4A0E20), sunken = Color(0xFF110207),
    ink = Color(0xFFF5F0E1), inkMuted = Color(0xFFE4C7BC), line = Color(0xFF7A243C), lineStrong = Color(0xFFD25F7F),
    accent = Color(0xFFD72440), accentOn = Color(0xFFFFF6EA), accentText = Color(0xFFFF7B71), accentSoft = Color(0xFF6D0E27),
    success = Color(0xFFB7D17B), successSoft = Color(0xFF0F3B2C), successFill = Color(0xFF9DBB5C),
    warning = Color(0xFFF0BF5E), warningSoft = Color(0xFF4A2A00), warningFill = Color(0xFFE3AC45),
    danger = Color(0xFFFFA3C2), dangerSoft = Color(0xFF5E1449), dangerFill = Color(0xFFFF7FAE),
    data = Color(0xFFC9B4F5), track = Color(0xFF7A1B34),
)

val LocalZy = staticCompositionLocalOf { DayColors }

object Zy {
    val c: ZyColors @Composable @ReadOnlyComposable get() = LocalZy.current
}

/** The type scale of tokens.json. Sizes are sp, so they follow the system font size. Titles are serif; numbers are monospace. */
object ZyType {
    private val sans = FontFamily.SansSerif
    private val serif = FontFamily.Serif
    val titleCompact = TextStyle(fontFamily = serif, fontSize = 22.sp, lineHeight = 30.sp, fontWeight = FontWeight.SemiBold, letterSpacing = 0.44.sp)
    val displayCompact = TextStyle(fontFamily = serif, fontSize = 36.sp, lineHeight = 44.sp, fontWeight = FontWeight.SemiBold, letterSpacing = 1.4.sp)
    val heading = TextStyle(fontFamily = sans, fontSize = 18.sp, lineHeight = 28.sp, fontWeight = FontWeight.Bold)
    val body = TextStyle(fontFamily = sans, fontSize = 16.sp, lineHeight = 28.sp, fontWeight = FontWeight.Normal)
    val label = TextStyle(fontFamily = sans, fontSize = 14.sp, lineHeight = 20.sp, fontWeight = FontWeight.Medium, letterSpacing = 0.28.sp)
    val caption = TextStyle(fontFamily = sans, fontSize = 13.sp, lineHeight = 20.sp, fontWeight = FontWeight.Normal)
    val figure = TextStyle(fontFamily = sans, fontSize = 28.sp, lineHeight = 36.sp, fontWeight = FontWeight.Bold)
    val numeric = TextStyle(fontFamily = FontFamily.Monospace, fontSize = 14.sp, lineHeight = 20.sp, fontWeight = FontWeight.Medium)
}

@Composable
fun StillMovesTheme(dark: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) {
    val c = if (dark) NightColors else DayColors
    val scheme = if (dark) darkColorScheme(primary = c.accent, onPrimary = c.accentOn, surface = c.surface, onSurface = c.ink, background = c.surface, onBackground = c.ink)
    else lightColorScheme(primary = c.accent, onPrimary = c.accentOn, surface = c.surface, onSurface = c.ink, background = c.surface, onBackground = c.ink)
    CompositionLocalProvider(LocalZy provides c) { MaterialTheme(colorScheme = scheme, content = content) }
}
