package app.natki.mobile.widget

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Shader
import android.graphics.drawable.BitmapDrawable
import android.os.Build
import android.os.Bundle
import android.util.SizeF
import android.widget.RemoteViews
import androidx.core.graphics.scale
import app.natki.mobile.MainActivity
import app.natki.mobile.NatkiApplication
import app.natki.mobile.R
import app.natki.mobile.core.Track
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import app.natki.mobile.i18n.NatkiStrings
import app.natki.mobile.i18n.stringsFor
import app.natki.mobile.playback.PlaybackController
import app.natki.mobile.ui.theme.largeCover
import coil.imageLoader
import coil.request.ImageRequest
import coil.size.Scale
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

private const val ACTION = "app.natki.mobile.widget."

private enum class WidgetButton(val view: Int) { LIKE(R.id.widget_like), PREVIOUS(R.id.widget_previous), PLAY(R.id.widget_play), NEXT(R.id.widget_next) }

/** One that is asked by the system to draw itself, and hears its buttons. What is on it comes from [WidgetPainter]. */
class NowPlayingWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) = redraw(context)

    override fun onAppWidgetOptionsChanged(context: Context, manager: AppWidgetManager, id: Int, options: Bundle) = redraw(context)

    private fun redraw(context: Context) = afterwards { NatkiApplication.from(context).widgets.draw() }

    override fun onReceive(context: Context, intent: Intent) {
        val pressed = WidgetButton.entries.firstOrNull { intent.action == ACTION + it.name } ?: return super.onReceive(context, intent)
        val playback = NatkiApplication.from(context).playback
        afterwards {
            if (!playback.awaitReady()) return@afterwards
            when (pressed) {
                WidgetButton.LIKE -> playback.toggleLike()
                WidgetButton.PREVIOUS -> playback.skipPrevious()
                WidgetButton.NEXT -> playback.skipNext()
                WidgetButton.PLAY -> playback.togglePlayPause()
            }
            // Android lets a touched widget start music, but only for as long as the touch is being answered
            playback.state.first { !it.isResolving && !it.isBuffering }
        }
    }

    /** Android may end the app right after a broadcast, unless it is told that there is more to do. */
    private fun afterwards(work: suspend () -> Unit) {
        val answer: BroadcastReceiver.PendingResult? = goAsync()
        CoroutineScope(Dispatchers.Main).launch {
            try {
                withTimeoutOrNull(ANSWER_MS) { work() }
            } finally {
                answer?.finish()
            }
        }
    }

    private companion object {
        const val ANSWER_MS = 9_000L
    }
}

private data class WidgetSong(val track: Track?, val isPlaying: Boolean, val isLiked: Boolean)

/** Keeps the widgets on the home screen in step with what is playing. Without a widget there it does nothing. */
class WidgetPainter(private val app: NatkiApplication, private val scope: CoroutineScope) {
    private val manager = AppWidgetManager.getInstance(app)
    private val provider = ComponentName(app, NowPlayingWidget::class.java)
    private var covered: Pair<String, Pictures>? = null

    private class Pictures(val cover: Bitmap, val wash: Bitmap)

    private fun ids(): IntArray = manager?.getAppWidgetIds(provider) ?: IntArray(0)

    fun follow(playback: PlaybackController) {
        scope.launch { songs(playback).collectLatest { if (ids().isNotEmpty()) paint(it) } }
        // The name and the cover someone gave a song
        scope.launch { app.personal.state.map { it.edits }.distinctUntilChanged().collectLatest { draw() } }
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    private fun songs(playback: PlaybackController): Flow<WidgetSong> {
        val song = playback.state.map { it.currentTrack }.distinctUntilChanged()
        // On its way to the next song it is still playing
        val isPlaying = playback.state.map { it.isPlaying || it.isResolving || it.isBuffering }.distinctUntilChanged()
        val isLiked = song.flatMapLatest { if (it == null) flowOf(false) else app.core.likes(it.id) }
        return combine(song, isPlaying, isLiked, ::WidgetSong).distinctUntilChanged()
    }

    /** What is on now, or what was on last as long as nobody has asked for music yet. */
    suspend fun draw() {
        if (ids().isEmpty()) return
        val playback = app.playbackIfUp
        paint(
            if (playback != null) {
                songs(playback).first()
            } else {
                val last = withContext(Dispatchers.IO) { runCatching { app.queueStore.load() }.getOrNull()?.let { it.queue.getOrNull(it.currentIndex) } }
                WidgetSong(last, isPlaying = false, isLiked = last != null && app.core.isLiked(last.id))
            },
        )
    }

    private suspend fun paint(song: WidgetSong) = withContext(Dispatchers.Default) {
        val words = stringsFor(app.prefsStore.load().language)
        val track = song.track?.let { app.personal.now().shown(it) }
        val pictures = track?.thumbnail?.takeIf { it.isNotBlank() }?.let { picturesOf(it) }
        runCatching {
            ids().forEach { id -> manager.updateAppWidget(id, views(id) { layout -> fill(layout, track, song, pictures, words) }) }
        }.onFailure { NatkiLog.warn(LogCategory.APP, "The widget could not be drawn", throwable = it) }
    }

    /** From Android 12 on the launcher picks the fitting layout itself, also while the widget is being resized. */
    private fun views(id: Int, fill: (Int) -> RemoteViews): RemoteViews {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            return RemoteViews(mapOf(SizeF(110f, 50f) to fill(R.layout.widget_slim), SizeF(110f, 110f) to fill(R.layout.widget_small), SizeF(WIDE_DP, 104f) to fill(R.layout.widget_wide)))
        }
        val options = manager.getAppWidgetOptions(id)
        val width = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH)
        val height = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT)
        return fill(if (height < 104) R.layout.widget_slim else if (width < WIDE_DP) R.layout.widget_small else R.layout.widget_wide)
    }

    private fun fill(layout: Int, track: Track?, song: WidgetSong, pictures: Pictures?, words: NatkiStrings) = RemoteViews(app.packageName, layout).apply {
        setTextViewText(R.id.widget_title, track?.title ?: app.getString(R.string.app_name))
        setTextViewText(R.id.widget_artist, if (track == null) words.emptyHistoryTitle else track.artist.ifBlank { words.unknownArtist })
        if (pictures != null) setImageViewBitmap(R.id.widget_cover, pictures.cover) else setImageViewResource(R.id.widget_cover, R.mipmap.ic_launcher)
        // Older launchers don't cut the picture to the round corners
        setImageViewBitmap(R.id.widget_wash, pictures?.wash?.takeIf { Build.VERSION.SDK_INT >= Build.VERSION_CODES.S })
        setOnClickPendingIntent(android.R.id.background, PendingIntent.getActivity(app, 0, Intent(app, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE))
        val has = when (layout) {
            R.layout.widget_wide -> WidgetButton.entries
            R.layout.widget_slim -> listOf(WidgetButton.PLAY, WidgetButton.NEXT)
            else -> listOf(WidgetButton.PLAY)
        }
        has.forEach { button ->
            val (icon, label) = when (button) {
                WidgetButton.LIKE -> if (song.isLiked) R.drawable.ic_heart_filled to words.unlike else R.drawable.ic_heart to words.like
                WidgetButton.PREVIOUS -> R.drawable.ic_prev to words.previous
                WidgetButton.NEXT -> R.drawable.ic_next to words.next
                WidgetButton.PLAY -> if (song.isPlaying) R.drawable.ic_pause to words.pause else R.drawable.ic_play to words.play
            }
            setImageViewResource(button.view, icon)
            setContentDescription(button.view, label)
            val press = Intent(app, NowPlayingWidget::class.java).setAction(ACTION + button.name)
            setOnClickPendingIntent(button.view, PendingIntent.getBroadcast(app, button.ordinal, press, PendingIntent.FLAG_IMMUTABLE))
        }
    }

    private suspend fun picturesOf(url: String): Pictures? {
        covered?.takeIf { it.first == url }?.let { return it.second }
        val cover = load(largeCover(url)) ?: load(url) ?: return null
        return Pictures(cover.rounded(), cover.scale(WASH_PIXELS, WASH_PIXELS).scale(WASH_SIDE, WASH_SIDE)).also { covered = url to it }
    }

    private suspend fun load(url: String): Bitmap? {
        val request = ImageRequest.Builder(app).data(url).size(COVER_PIXELS).scale(Scale.FILL).allowHardware(false).build()
        val loaded = (app.imageLoader.execute(request).drawable as? BitmapDrawable)?.bitmap ?: return null
        val side = minOf(loaded.width, loaded.height)
        return Bitmap.createBitmap(loaded, (loaded.width - side) / 2, (loaded.height - side) / 2, side, side).scale(COVER_PIXELS, COVER_PIXELS)
    }

    private fun Bitmap.rounded(): Bitmap {
        val round = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { shader = BitmapShader(this@rounded, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP) }
        val corner = width * 0.14f
        Canvas(round).drawRoundRect(0f, 0f, width.toFloat(), height.toFloat(), corner, corner, paint)
        return round
    }

    private companion object {
        const val WIDE_DP = 230f
        const val COVER_PIXELS = 320
        const val WASH_PIXELS = 5
        const val WASH_SIDE = 64
    }
}
