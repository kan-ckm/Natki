package app.natki.mobile.ui.components

import android.content.res.Resources
import androidx.annotation.DrawableRes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.painter.BitmapPainter
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.imageResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import app.natki.mobile.R
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.lang.ref.SoftReference
import kotlin.math.roundToInt

/** Natki's own mark, the same picture at every size. */
@Composable
fun PlanetMark(size: Dp, modifier: Modifier = Modifier) {
    val image = ImageBitmap.imageResource(R.drawable.natki_logo)
    val painter = remember(image) {
        // Small it would lose whole rows of its pixels, smaller copies of it keep them all
        image.asAndroidBitmap().setHasMipMap(true)
        BitmapPainter(image, filterQuality = FilterQuality.Medium)
    }
    Image(painter, contentDescription = null, modifier = modifier.size(size))
}

private const val FILM_FRAMES = 64
private const val FILM_ACROSS = 8

/**
 * The planet in motion, drawn beforehand by the desktop's planet.rs so both apps show the same one:
 * 64 pictures, eight to a row. docs/logo-brief/make_icons.py puts them together.
 */
object PlanetFilm {
    private val kept = HashMap<Int, SoftReference<ImageBitmap>>()

    @Synchronized
    fun load(resources: Resources, @DrawableRes film: Int): ImageBitmap =
        kept[film]?.get() ?: ImageBitmap.imageResource(resources, film).also { kept[film] = SoftReference(it) }

    /** Which picture is on at [at], from 0 to 1. */
    fun frame(at: Float): Int = (at * FILM_FRAMES).toInt().coerceIn(0, FILM_FRAMES - 1)

    fun DrawScope.drawPlanet(film: ImageBitmap, at: Float, into: Rect, alpha: Float = 1f) {
        val side = film.width / FILM_ACROSS
        val frame = frame(at)
        drawImage(
            image = film,
            srcOffset = IntOffset(frame % FILM_ACROSS * side, frame / FILM_ACROSS * side),
            srcSize = IntSize(side, side),
            dstOffset = IntOffset(into.left.roundToInt(), into.top.roundToInt()),
            dstSize = IntSize(into.width.roundToInt(), into.height.roundToInt()),
            alpha = alpha,
            filterQuality = if (into.width > side) FilterQuality.None else FilterQuality.Low,
        )
    }
}

/** The planet with its notes going round, [at] is how far along the lap they are and is only read while drawing. */
@Composable
fun RidingPlanet(size: Dp, modifier: Modifier = Modifier, at: () -> Float) {
    val resources = LocalContext.current.resources
    val film by produceState<ImageBitmap?>(null) { value = withContext(Dispatchers.IO) { PlanetFilm.load(resources, R.drawable.planet_ride) } }
    Canvas(modifier.size(size)) {
        val side = this.size.width
        film?.let { with(PlanetFilm) { drawPlanet(it, at(), Rect(0f, 0f, side, side)) } }
    }
}

/** The opening lap of this run of the app, and the place in the dock the planet goes to after it. */
object OpeningLap {
    var isDone by mutableStateOf(false)
    var home: Rect? = null

    /** Where the guide wants it first, if there is one. */
    var stop: Rect? = null
}
