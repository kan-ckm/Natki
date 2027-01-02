package app.natki.mobile.ui.components

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import androidx.core.graphics.drawable.toBitmap
import coil.compose.AsyncImage
import coil.imageLoader
import coil.request.ImageRequest
import coil.size.Precision
import coil.size.Size
import coil.transform.Transformation

/** Small enough to blur in no time, and drawn over the whole screen it is as soft as a live blur that never stops costing. */
private const val SOFT_PIXELS = 40

/** Blurs a tiny copy of the cover once, when it is read in. */
private object SoftenCover : Transformation {
    override val cacheKey = "soft-$SOFT_PIXELS"

    override suspend fun transform(input: Bitmap, size: Size): Bitmap {
        val width = input.width
        val height = input.height
        var pixels = IntArray(width * height).also { input.getPixels(it, 0, width, 0, 0, width, height) }
        // Three box blurs one after the other come out round
        repeat(3) { pixels = boxBlur(boxBlur(pixels, width, height), height, width) }
        val small = Bitmap.createBitmap(pixels, width, height, Bitmap.Config.ARGB_8888)
        // Smoothed once more in between, so the plainest way of drawing it large shows no steps
        val large = Bitmap.createScaledBitmap(small, width * 4, height * 4, true)
        pixels = IntArray(large.width * large.height).also { large.getPixels(it, 0, large.width, 0, 0, large.width, large.height) }
        pixels = boxBlur(boxBlur(pixels, large.width, large.height), large.height, large.width)
        return Bitmap.createBitmap(pixels, large.width, large.height, Bitmap.Config.ARGB_8888)
    }
}

/** Averages along the rows and hands the picture back turned on its side, so running it twice blurs both ways. */
internal fun boxBlur(from: IntArray, width: Int, height: Int, reach: Int = 4): IntArray {
    val to = IntArray(from.size)
    for (y in 0 until height) for (x in 0 until width) {
        var r = 0
        var g = 0
        var b = 0
        for (step in -reach..reach) {
            val pixel = from[y * width + (x + step).coerceIn(0, width - 1)]
            r += pixel shr 16 and 0xFF
            g += pixel shr 8 and 0xFF
            b += pixel and 0xFF
        }
        val count = reach * 2 + 1
        to[x * height + y] = (0xFF shl 24) or (r / count shl 16) or (g / count shl 8) or (b / count)
    }
    return to
}

/** A picture as it is, to be drawn by hand. Null without a network or when there is none. */
suspend fun loadPicture(context: Context, url: String): Bitmap? = load(ImageRequest.Builder(context).data(url))

/** The cover of [SoftCover], to be drawn by hand. */
suspend fun loadSoftCover(context: Context, url: String): Bitmap? = load(softRequest(context, url))

private suspend fun load(request: ImageRequest.Builder): Bitmap? =
    request.allowHardware(false).build().let { it.context.imageLoader.execute(it).drawable?.toBitmap() }

private fun softRequest(context: Context, url: String) =
    ImageRequest.Builder(context).data(url).size(SOFT_PIXELS).precision(Precision.EXACT).transformations(SoftenCover)

/** A cover as a wash of its own colours. */
@Composable
fun SoftCover(url: String, modifier: Modifier = Modifier, strength: Float) {
    if (url.isBlank()) return
    val context = LocalContext.current
    val calm = NatkiTheme.reduceMotion
    val request = remember(url, calm) {
        softRequest(context, url)
            .crossfade(if (calm) 0 else NatkiMotion.COVER_FADE_MS)
            .build()
    }
    Box(modifier = modifier.clipToBounds()) {
        AsyncImage(
            model = request,
            contentDescription = null,
            contentScale = ContentScale.Crop,
            alpha = strength,
            modifier = Modifier
                .fillMaxSize()
                .graphicsLayer {
                    // WARP_ZOOM in native/src/shell/player.rs
                    scaleX = 1.6f
                    scaleY = 1.6f
                },
        )
    }
}
