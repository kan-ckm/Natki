package app.natki.mobile.ui

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader
import android.text.Layout
import android.text.StaticLayout
import android.text.TextPaint
import android.text.TextUtils
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import androidx.core.content.res.ResourcesCompat
import app.natki.mobile.R
import app.natki.mobile.core.Track
import app.natki.mobile.core.attempt
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.WaveShape
import app.natki.mobile.ui.components.loadPicture
import app.natki.mobile.ui.components.loadSoftCover
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.largeCover
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** A song as a picture that fills a story. What is shown is the very picture that is sent. */
@Composable
fun ShareSheet(track: Track, say: (String) -> Unit, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val words = NatkiTheme.strings.own
    val scope = rememberCoroutineScope()
    val card by produceState<Bitmap?>(null, track.id) { value = ShareCard.draw(context, track) }
    NatkiSheet(onDismiss, title = NatkiTheme.strings.share) { close ->
        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
            Box(Modifier.height(380.dp).aspectRatio(ShareCard.WIDTH / ShareCard.HEIGHT.toFloat()).clip(RoundedCornerShape(20.dp)).background(NatkiTheme.colors.surface)) {
                card?.let { Image(it.asImageBitmap(), "${track.title} · ${track.artist}", Modifier.fillMaxSize()) }
            }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally)) {
            NatkiPill({ close { context.shareText(ShareLinks.of(track)) } }, label = words.shareLink, icon = R.drawable.ic_link)
            NatkiPill(
                onClick = {
                    val picture = card ?: return@NatkiPill
                    // The sheet stays until the picture is written, what it waits for is its own
                    scope.launch {
                        attempt { ShareCard.send(context, track, picture) }.onFailure { say(words.shareFailed) }
                        close {}
                    }
                },
                label = words.sharePicture,
                icon = R.drawable.ic_image,
                tone = PillTone.MAIN,
                enabled = card != null,
            )
        }
    }
}

private object ShareCard {
    const val WIDTH = 1080
    const val HEIGHT = 1920
    private const val LEFT = 140f
    private const val SIDE = 800f

    /** Apps lay their own buttons over the top and the bottom of a story. */
    private const val TOP = 330f
    private const val BARS = 56
    private const val PLAYED = 0.38f
    private const val KEPT_MS = 24 * 60 * 60 * 1_000L

    suspend fun draw(context: Context, track: Track): Bitmap {
        val cover = loadPicture(context, largeCover(track.thumbnail)) ?: loadPicture(context, track.thumbnail)
        val soft = loadSoftCover(context, track.thumbnail)
        return withContext(Dispatchers.Default) {
            val card = Bitmap.createBitmap(WIDTH, HEIGHT, Bitmap.Config.ARGB_8888)
            val canvas = Canvas(card)
            canvas.drawColor(0xFF101012.toInt())
            val smooth = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
            soft?.let { canvas.drawCropped(it, RectF(0f, 0f, WIDTH.toFloat(), HEIGHT.toFloat()), smooth) }
            canvas.drawRect(
                0f, 0f, WIDTH.toFloat(), HEIGHT.toFloat(),
                Paint().apply { shader = LinearGradient(0f, 0f, 0f, HEIGHT.toFloat(), 0x59000000, 0xB8000000.toInt(), Shader.TileMode.CLAMP) },
            )

            val frame = RectF(LEFT, TOP, LEFT + SIDE, TOP + SIDE)
            canvas.drawRoundRect(frame, 56f, 56f, Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xFF18181B.toInt(); setShadowLayer(70f, 0f, 30f, 0x80000000.toInt()) })
            if (cover != null) {
                canvas.save()
                canvas.clipPath(Path().apply { addRoundRect(frame, 56f, 56f, Path.Direction.CW) })
                canvas.drawCropped(cover, frame, smooth)
                canvas.restore()
            }

            var y = frame.bottom + 64f
            y += canvas.write(context, track.title, R.font.inter_bold, 62f, Color.WHITE, y, lines = 2) + 14f
            y += canvas.write(context, track.artist, R.font.inter_semibold, 40f, 0xBFFFFFFF.toInt(), y, lines = 1) + 56f
            canvas.drawWave(track.id, y, 96f)

            val mark = BitmapFactory.decodeResource(context.resources, R.drawable.natki_logo, BitmapFactory.Options().apply { inScaled = false })
            val markTop = y + 96f + 54f
            canvas.drawBitmap(mark.apply { setHasMipMap(true) }, null, RectF(LEFT, markTop, LEFT + 64f, markTop + 64f), smooth)
            canvas.write(context, "Natki", R.font.inter_bold, 36f, 0xD9FFFFFF.toInt(), markTop + 9f, lines = 1, left = LEFT + 80f)
            card
        }
    }

    /** Fills [into] and leaves out what stands over. */
    private fun Canvas.drawCropped(picture: Bitmap, into: RectF, paint: Paint) {
        val scale = maxOf(into.width() / picture.width, into.height() / picture.height)
        val width = picture.width * scale
        val height = picture.height * scale
        drawBitmap(picture, null, RectF(into.centerX() - width / 2, into.centerY() - height / 2, into.centerX() + width / 2, into.centerY() + height / 2), paint)
    }

    /** Gives back how high the text came out. */
    private fun Canvas.write(context: Context, text: String, font: Int, size: Float, ink: Int, y: Float, lines: Int, left: Float = LEFT): Int {
        val paint = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
            typeface = ResourcesCompat.getFont(context, font)
            textSize = size
            color = ink
            letterSpacing = -0.02f
        }
        val layout = StaticLayout.Builder.obtain(text, 0, text.length, paint, SIDE.toInt())
            .setAlignment(Layout.Alignment.ALIGN_NORMAL)
            .setMaxLines(lines)
            .setEllipsize(TextUtils.TruncateAt.END)
            .setIncludePad(false)
            .build()
        save()
        translate(left, y)
        layout.draw(this)
        restore()
        return layout.height
    }

    private fun Canvas.drawWave(songId: String, top: Float, height: Float) {
        val step = SIDE / BARS
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        WaveShape.heights(songId, BARS).forEachIndexed { bar, share ->
            paint.color = if (bar < BARS * PLAYED) Color.WHITE else 0x52FFFFFF
            val high = (height * share).coerceAtLeast(8f)
            val x = LEFT + bar * step
            drawRoundRect(x, top + (height - high) / 2, x + step * 0.56f, top + (height + high) / 2, 5f, 5f, paint)
        }
    }

    suspend fun send(context: Context, track: Track, card: Bitmap) {
        val uri = withContext(Dispatchers.IO) {
            val folder = File(context.cacheDir, "shared").apply { mkdirs() }
            // Another app may still be reading the last one
            folder.listFiles()?.filter { it.lastModified() < System.currentTimeMillis() - KEPT_MS }?.forEach { it.delete() }
            val file = File(folder, "natki-${track.id}.png")
            file.outputStream().use { check(card.compress(Bitmap.CompressFormat.PNG, 100, it)) }
            FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
        }
        val intent = Intent(Intent.ACTION_SEND).setType("image/png")
            .putExtra(Intent.EXTRA_STREAM, uri)
            .putExtra(Intent.EXTRA_TEXT, ShareLinks.of(track))
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        // The system's sheet only shows the picture itself when it is handed over like this
        intent.clipData = android.content.ClipData.newRawUri(null, uri)
        context.startActivity(Intent.createChooser(intent, null))
    }
}
