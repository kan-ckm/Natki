package app.natki.mobile.ui.components

import android.content.Context
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Dp
import androidx.core.graphics.ColorUtils
import androidx.core.graphics.drawable.toBitmap
import app.natki.mobile.R
import app.natki.mobile.core.Track
import app.natki.mobile.ui.Glyph
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import coil.imageLoader
import coil.request.ImageRequest
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.abs
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

// After native/src/pages/artwork.rs, the same songs give the same colours there

/** Before anything is liked, and while the covers are still being read. */
private val DEFAULT = listOf(Color(0xFF6E3F73), Color(0xFF9B6A80), Color(0xFF8C3B3E), Color(0xFF6B7438))

/** Where each colour glows from, just inside its corner so the four run into each other. */
private val CORNERS = listOf(Offset(0.1f, 0.08f), Offset(0.94f, 0.14f), Offset(0.06f, 0.9f), Offset(0.92f, 0.94f))

private const val READ_PIXELS = 24

private val read = ConcurrentHashMap<String, Int>()

/** The songs one likes have no cover of their own: a heart on the colours of the newest four. */
@Composable
fun LikedCover(songs: List<Track>, size: Dp, cornerRadius: Dp) {
    val context = LocalContext.current
    val covers = songs.take(CORNERS.size).map { it.thumbnail }.filter { it.isNotBlank() }
    var colors by remember { mutableStateOf(likedColors(covers.mapNotNull { read[it] })) }
    LaunchedEffect(covers) { colors = likedColors(covers.mapNotNull { colorOf(context, it) }) }
    val ms = if (NatkiTheme.reduceMotion) 0 else NatkiMotion.COVER_FADE_MS
    val shown = colors.map { animateColorAsState(it, tween(ms), label = "likedColor") }
    Box(
        modifier = Modifier
            .isCover()
            .size(size)
            .clip(RoundedCornerShape(cornerRadius))
            .drawWithCache {
                val four = shown.map { it.value }
                val reach = this.size.maxDimension * 0.9f
                val glows = four.zip(CORNERS) { color, at ->
                    // Eased by hand, a plain fade to nothing shows its edge
                    val fade = (0..4).map { it / 4f to color.copy(alpha = (1f - it / 4f).let { t -> t * t * (3f - 2f * t) }) }
                    Brush.radialGradient(*fade.toTypedArray(), center = Offset(this.size.width * at.x, this.size.height * at.y), radius = reach)
                }
                val rim = Brush.radialGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.22f)), radius = this.size.maxDimension * 0.78f)
                val under = Color(four.sumOf { it.red.toDouble() }.toFloat() / 4f, four.sumOf { it.green.toDouble() }.toFloat() / 4f, four.sumOf { it.blue.toDouble() }.toFloat() / 4f)
                onDrawBehind {
                    drawRect(under)
                    glows.forEach { drawRect(it) }
                    drawRect(rim)
                }
            },
        contentAlignment = Alignment.Center,
    ) { Glyph(R.drawable.ic_heart_filled, null, Color.White, size * 0.38f) }
}

private suspend fun colorOf(context: Context, url: String): Int? = read[url] ?: withContext(Dispatchers.Default) {
    val request = ImageRequest.Builder(context).data(url).size(READ_PIXELS).allowHardware(false).build()
    val picture = context.imageLoader.execute(request).drawable?.toBitmap(READ_PIXELS, READ_PIXELS) ?: return@withContext null
    val pixels = IntArray(READ_PIXELS * READ_PIXELS).also { picture.getPixels(it, 0, READ_PIXELS, 0, 0, READ_PIXELS, READ_PIXELS) }
    mostTelling(pixels, READ_PIXELS).also { read[url] = it }
}

/** Of the picture in four by four, the field that leans most to real colour and away from black and white. */
internal fun mostTelling(pixels: IntArray, side: Int): Int {
    val field = side / 4
    return (0 until 16).map { at ->
        var (r, g, b) = Triple(0, 0, 0)
        for (y in 0 until field) for (x in 0 until field) {
            val pixel = pixels[(at / 4 * field + y) * side + at % 4 * field + x]
            r += pixel shr 16 and 0xFF
            g += pixel shr 8 and 0xFF
            b += pixel and 0xFF
        }
        val count = field * field
        (r / count shl 16) or (g / count shl 8) or (b / count)
    }.maxBy {
        val (_, s, l) = hsl(it)
        (0.35f + s) * (1.15f - abs(l - 0.45f) * 1.6f).coerceAtLeast(0.1f)
    }
}

private fun hsl(rgb: Int) = FloatArray(3).also { ColorUtils.RGBToHSL(rgb shr 16 and 0xFF, rgb shr 8 and 0xFF, rgb and 0xFF, it) }

/** Evened out so no cover shouts over the others, with shades of them filling in when there are fewer than four. */
internal fun likedColors(found: List<Int>): List<Color> {
    if (found.isEmpty()) return DEFAULT
    return List(CORNERS.size) { i ->
        val (h, s, l) = hsl(found[i % found.size])
        // A grey cover stays grey instead of turning red
        val calmS = if (s >= 0.08f) s.coerceIn(0.2f, 0.58f) else s
        val calmL = l.coerceIn(0.28f, 0.5f)
        val shade = if (i < found.size) calmL else (calmL + if (i % 2 == 0) -0.08f else 0.07f).coerceIn(0.2f, 0.58f)
        Color.hsl(h.coerceIn(0f, 360f), calmS, shade)
    }
}
