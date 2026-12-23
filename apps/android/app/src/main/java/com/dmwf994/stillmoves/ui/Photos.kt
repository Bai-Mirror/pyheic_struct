package com.dmwf994.stillmoves.ui

import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.net.Uri
import android.util.LruCache
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

private val cache = object : LruCache<String, Bitmap>(24 * 1024 * 1024) {
    override fun sizeOf(key: String, value: Bitmap) = value.byteCount
}

/** A small picture of a chosen or converted file, or a plain stand-in (a play mark for video, or while the picture loads or cannot be read). */
@Composable
fun Thumb(path: String?, uri: String?, video: Boolean, modifier: Modifier = Modifier, size: Dp = 44.dp) {
    val ctx = LocalContext.current
    val c = Zy.c
    val density = LocalDensity.current
    val px = with(density) { size.roundToPx() * 2 }
    val key = path ?: uri ?: ""
    val bmp by produceState<ImageBitmap?>(null, key, video) {
        value = if (video || key.isEmpty()) null else withContext(Dispatchers.IO) {
            cache.get(key)?.asImageBitmap() ?: try {
                val src = if (path != null) ImageDecoder.createSource(File(path)) else ImageDecoder.createSource(ctx.contentResolver, Uri.parse(uri))
                ImageDecoder.decodeBitmap(src) { dec, info, _ ->
                    dec.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                    dec.setTargetSampleSize(max(1, min(info.size.width, info.size.height) / px))
                }.also { cache.put(key, it) }.asImageBitmap()
            } catch (t: Throwable) { null }
        }
    }
    Box(modifier.size(size).clip(RoundedCornerShape(RadiusSm)).background(c.sunken).clearAndSetSemantics { }, contentAlignment = Alignment.Center) {
        val b = bmp
        if (b != null) Image(b, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        else Ico(if (video) Ic.play else Ic.image, c.inkMuted, fill = video)
    }
}

private val palette = listOf(
    listOf(0xFF58C3FF, 0xFFD9F4FF, 0xFFFFD84A, 0xFF63D29A, 0xFF1F9F72, 0xFFFF5D73),
    listOf(0xFFFF8F6B, 0xFFFFE3A6, 0xFFFFF6CF, 0xFFC47BD0, 0xFF6B3FB0, 0xFFFFFFFF),
    listOf(0xFF4F83FF, 0xFFBFD9FF, 0xFFFFFFFF, 0xFF3FC4CF, 0xFF167F9C, 0xFFFFB703),
    listOf(0xFFFF9ECB, 0xFFFFF1C7, 0xFFFF6F9F, 0xFF7FD3AE, 0xFF2F9C86, 0xFF3F5BF0),
    listOf(0xFF7FE3BB, 0xFFEDFFF5, 0xFFFFE45C, 0xFF5FA8F0, 0xFF3566D6, 0xFFFF6464),
    listOf(0xFF7D9BFF, 0xFFFFD0E6, 0xFFFFFFFF, 0xFFFF9D7A, 0xFFE3563F, 0xFF2A2F7A),
)

/** The drawn sample picture of the prototype (sun, two hills, something floating). Colours are fixed: both faces show the same. */
@Composable
fun FauxPhoto(seed: Int, modifier: Modifier = Modifier, live: Boolean = false) {
    val p = palette[seed % palette.size].map { Color(it) }
    fun r(k: Int): Float { val v = sin(seed * 12.9898 + k * 78.233) * 43758.5453; return (v - Math.floor(v)).toFloat() }
    val flip = r(1) > 0.5f
    val sx = (if (flip) 82 else 28) + r(7) * 10
    val sy = 14 + r(2) * 14
    val h1 = 52 + r(3) * 10
    val h2 = 66 + r(4) * 7
    val x = (if (flip) 30 else 62) + r(5) * 22
    val y = 24 + r(6) * 10
    Box(modifier.fillMaxWidth().aspectRatio(4f / 3f).clip(RoundedCornerShape(RadiusSm)).clearAndSetSemantics { }) {
        Canvas(Modifier.fillMaxSize()) {
            val k = size.width / 120f
            fun pt(a: Float, b: Float) = Offset(a * k, b * k)
            drawRect(Brush.verticalGradient(listOf(p[0], p[1])), size = size)
            drawCircle(p[2], 8 * k, pt(sx, sy))
            fun hill(h: Float, qx: Float, qy: Float, ex: Float, ey: Float, tx: Float, ty: Float, color: Color) {
                // M0 h Q(qx,qy) (ex,ey) T(120,ty): the smooth quadratic's control point is the mirror of the first one
                val path = Path().apply {
                    moveTo(0f, h * k); quadraticTo(qx * k, qy * k, ex * k, ey * k)
                    quadraticTo((2 * ex - qx) * k, (2 * ey - qy) * k, tx * k, ty * k)
                    lineTo(size.width, size.height); lineTo(0f, size.height); close()
                }
                drawPath(path, color)
            }
            hill(h1, 30f, h1 - 18, 60f, h1 - 3, 120f, h1 - 8, p[3])
            hill(h2, 40f, h2 - 10, 72f, h2 + 4, 120f, h2 - 5, p[4])
            val o = pt(x, y)
            val s = Stroke(width = 1.6f * k, cap = StrokeCap.Round)
            when (seed % 3) {
                0 -> {
                    drawPath(Path().apply { moveTo(o.x, o.y - 9 * k); lineTo(o.x + 6 * k, o.y); lineTo(o.x, o.y + 11 * k); lineTo(o.x - 6 * k, o.y); close() }, p[5])
                    drawPath(Path().apply { moveTo(o.x, o.y + 11 * k); quadraticTo(o.x + 4 * k, o.y + 16 * k, o.x, o.y + 20 * k); quadraticTo(o.x - 4 * k, o.y + 24 * k, o.x, o.y + 28 * k) }, p[5], style = Stroke(1.2f * k))
                }
                1 -> {
                    drawOval(p[5], Offset(o.x - 8 * k, o.y - 12.5f * k), Size(16 * k, 19 * k))
                    drawPath(Path().apply { moveTo(o.x - 4 * k, o.y + 5.5f * k); lineTo(o.x + 4 * k, o.y + 5.5f * k); lineTo(o.x + 2.5f * k, o.y + 9.5f * k); lineTo(o.x - 2.5f * k, o.y + 9.5f * k); close() }, p[4])
                }
                else -> {
                    drawPath(Path().apply { moveTo(o.x - 9 * k, o.y); quadraticTo(o.x - 4.5f * k, o.y - 6 * k, o.x, o.y); quadraticTo(o.x + 4.5f * k, o.y - 6 * k, o.x + 9 * k, o.y) }, p[5], style = Stroke(2f * k, cap = StrokeCap.Round))
                    drawPath(Path().apply { moveTo(o.x + 3 * k, o.y + 9 * k); quadraticTo(o.x + 6.5f * k, o.y + 4.5f * k, o.x + 10 * k, o.y + 9 * k); quadraticTo(o.x + 13.5f * k, o.y + 4.5f * k, o.x + 17 * k, o.y + 9 * k) }, p[5], style = s)
                }
            }
        }
        if (live) Box(Modifier.align(Alignment.BottomStart).padding(6.dp).size(24.dp).clip(CircleShape).background(Zy.c.raised), contentAlignment = Alignment.Center) {
            Ico(Ic.live, Zy.c.ink, size = 16.dp)
        }
    }
}
