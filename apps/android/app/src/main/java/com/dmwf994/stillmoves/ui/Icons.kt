package com.dmwf994.stillmoves.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/** The line icons of the prototype (24 x 24, 1.75 stroke, round ends), drawn from path text. */
object Ic {
    private fun circle(cx: Double, cy: Double, r: Double) = "M${cx - r} $cy a$r $r 0 1 0 ${2 * r} 0 a$r $r 0 1 0 ${-2 * r} 0z"

    val check = "M5 12.5l4.5 4.5L19 7.5"
    val ok = circle(12.0, 12.0, 9.0) + "M8 12.5l2.8 2.8L16 9.5"
    val warn = "M12 4.5l8.5 14.5h-17zM12 10v4M12 16.5h.01"
    val err = circle(12.0, 12.0, 9.0) + "M9 9l6 6M15 9l-6 6"
    val info = circle(12.0, 12.0, 9.0) + "M12 11v5M12 8h.01"
    val arrowL = "M19 12H5M11 6l-6 6 6 6"
    val arrowR = "M5 12h14M13 6l6 6-6 6"
    val plus = "M12 5v14M5 12h14"
    val x = "M6 6l12 12M18 6L6 18"
    val image = "M6 5h12a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z" + "M4 16l4.5-4.5 3.5 3.5 2.5-2.5L20 17" + circle(9.0, 9.5, 1.2)
    val save = "M12 4v11M8 11.5l4 4 4-4M5 19.5h14"
    val share = circle(17.0, 6.0, 2.2) + circle(7.0, 12.0, 2.2) + circle(17.0, 18.0, 2.2) + "M9 11l6-3.8M9 13l6 3.8"
    val play = "M8 5.5v13l10-6.5z"
    val live = circle(12.0, 12.0, 2.5) + circle(12.0, 12.0, 6.0) + circle(12.0, 12.0, 9.5)
    val cloud = "M7 18a4 4 0 0 1-.6-7.95A5.5 5.5 0 0 1 17 9.5a4.25 4.25 0 0 1 .5 8.5z"
    val mail = "M6 6h12a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2z" + "M4.5 7.5L12 13l7.5-5.5"
    val cable = "M9 3.5v4M15 3.5v4M7 7.5h10v3a5 5 0 0 1-10 0zM12 15.5v5"
    val chat = "M5 6h14a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1h-7l-4 3v-3H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1z"
    val shield = "M12 3.5l7 2.5v5.5c0 4.2-2.9 7.3-7 9-4.1-1.7-7-4.8-7-9V6zM9 12l2.2 2.2L15 10.5"
}

/** An icon from path text, in the colour it is asked for. [fill] for solid shapes such as the play triangle. */
@Composable
fun rememberIcon(path: String, color: Color, fill: Boolean = false): ImageVector = remember(path, color, fill) {
    ImageVector.Builder(defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f).apply {
        addPath(
            pathData = addPathNodes(path),
            fill = if (fill) SolidColor(color) else null,
            stroke = SolidColor(color), strokeLineWidth = 1.75f, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round,
        )
    }.build()
}
