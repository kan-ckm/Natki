package app.natki.mobile.playback

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import android.os.SystemClock
import android.view.TextureView
import androidx.annotation.OptIn
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import androidx.media3.database.DefaultDatabaseProvider
import androidx.media3.datasource.cache.Cache
import androidx.media3.datasource.cache.CacheDataSource
import androidx.media3.datasource.cache.LeastRecentlyUsedCacheEvictor
import androidx.media3.datasource.cache.SimpleCache
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.mediacodec.MediaCodecSelector
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.exoplayer.video.MediaCodecVideoRenderer
import app.natki.mobile.core.SongVideo
import app.natki.mobile.core.net.NatkiHttp
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The latest videos, so one that is repeated or comes back with the player isn't loaded again. Android may empty it at any time. */
@OptIn(UnstableApi::class)
object VideoCache {
    private const val MOST_BYTES = 96L * 1024L * 1024L
    private var cache: Cache? = null

    /** Reads files the first time. The database is its own: the one of the downloads is not for anything that gets thrown away. */
    suspend fun open(context: Context): Cache = withContext(Dispatchers.IO) {
        synchronized(this@VideoCache) {
            cache ?: SimpleCache(
                File(context.cacheDir, "videos"),
                LeastRecentlyUsedCacheEvictor(MOST_BYTES),
                DefaultDatabaseProvider(
                    object : SQLiteOpenHelper(context.applicationContext, "video_cache.db", null, 1) {
                        override fun onCreate(db: SQLiteDatabase) = Unit
                        override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) = Unit
                    },
                ),
            ).also { cache = it }
        }
    }
}

/**
 * Plays a song's video without a sound beside it, or its moving cover over and over. It has no part in the session, the
 * song's own player stays in charge.
 */
@Stable
@OptIn(UnstableApi::class)
class VideoPlayer(context: Context, private val video: SongVideo, cache: Cache, startMs: Long) {
    /** There is a picture to be seen, and the song has not gone on past the end of it. */
    var isShown by mutableStateOf(false)
        private set
    var isBroken by mutableStateOf(false)
        private set

    /** How wide it is for its height. */
    var shape by mutableFloatStateOf(if (video.height > 0) video.width.toFloat() / video.height else 16f / 9f)
        private set

    /** The song may be played faster or slower than it was sung. */
    var songSpeed = 1f

    private val sync = VideoSync(SystemClock::elapsedRealtime)
    private val player = ExoPlayer.Builder(context) { handler, listener, _, _, _ ->
        // Without anything for sound the track isn't even looked at, and nothing can take the speaker away from the song
        arrayOf(
            MediaCodecVideoRenderer(
                context,
                MediaCodecSelector.DEFAULT,
                DefaultRenderersFactory.DEFAULT_ALLOWED_VIDEO_JOINING_TIME_MS,
                handler,
                listener,
                DefaultRenderersFactory.MAX_DROPPED_VIDEO_FRAME_COUNT_TO_NOTIFY,
            ),
        )
    }
        // Songs are often skipped, so only a little is loaded ahead
        .setLoadControl(DefaultLoadControl.Builder().setBufferDurationsMs(10_000, 20_000, 500, 1_000).build())
        .setMediaSourceFactory(
            DefaultMediaSourceFactory(
                CacheDataSource.Factory()
                    .setCache(cache)
                    .setUpstreamDataSourceFactory(
                        RangedDataSource.Factory(OkHttpDataSource.Factory(NatkiHttp.videoClient).setDefaultRequestProperties(video.headers)),
                    )
                    .setFlags(CacheDataSource.FLAG_IGNORE_CACHE_ON_ERROR),
            ).setLoadErrorHandlingPolicy(RefusedLinkPolicy),
        )
        .build()

    init {
        player.addListener(
            object : Player.Listener {
                override fun onVideoSizeChanged(size: VideoSize) {
                    // Some covers only have a tall clip, which isn't known before
                    if (video.loops && size.height > 0) shape = size.width * size.pixelWidthHeightRatio / size.height
                }

                override fun onRenderedFirstFrame() {
                    isShown = true
                }

                override fun onPlayerError(error: PlaybackException) {
                    NatkiLog.warn(LogCategory.PLAYBACK, "Video stopped (${error.errorCodeName})", "video=${video.id}", error)
                    giveUp()
                }
            },
        )
        val item = MediaItem.Builder()
            .setUri(video.url)
            .apply {
                if (video.isHls) setMimeType(MimeTypes.APPLICATION_M3U8) else setCustomCacheKey("${video.id}-${video.height}")
            }
            .build()
        if (video.loops) {
            player.repeatMode = Player.REPEAT_MODE_ONE
            // One size from the start, a short clip would be over before it has worked its way up
            player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
                .setMaxVideoSize(video.width, video.height)
                .setMaxVideoBitrate(video.height * BITS_PER_LINE)
                .setForceHighestSupportedBitrate(true)
                .build()
            player.setMediaItem(item)
        } else {
            player.setMediaItem(item, startMs + VideoSync.LEAD_MS)
        }
        player.prepare()
    }

    fun showOn(view: TextureView) = player.setVideoTextureView(view)

    fun leave(view: TextureView) = player.clearVideoTextureView(view)

    fun setPlaying(isPlaying: Boolean) {
        player.playWhenReady = isPlaying
    }

    /** To be called every now and then while the song plays, and when it is moved. */
    fun follow(songMs: Long) {
        if (isBroken || video.loops) return
        val length = player.duration
        if (length != C.TIME_UNSET && songMs > length - END_MS) {
            isShown = false
            return
        }
        when (player.playbackState) {
            Player.STATE_READY -> Unit
            // The song was turned back or starts over
            Player.STATE_ENDED -> return player.seekTo(songMs)
            else -> return
        }
        if (player.videoSize.height > 0) isShown = true
        when (val move = sync.next(songMs, player.currentPosition)) {
            is VideoMove.Play -> (move.speed * songSpeed).let { if (player.playbackParameters.speed != it) player.setPlaybackSpeed(it) }
            is VideoMove.Jump -> player.seekTo(move.toMs)
            VideoMove.GiveUp -> {
                NatkiLog.info(LogCategory.PLAYBACK, "Video can't keep up", "video=${video.id}")
                giveUp()
            }
        }
    }

    fun release() {
        isShown = false
        player.release()
    }

    private fun giveUp() {
        isShown = false
        isBroken = true
        player.stop()
    }

    private companion object {
        const val END_MS = 300L

        /** 1080 lines come to 5 Mbit/s, above that only the download grows. */
        const val BITS_PER_LINE = 4_700
    }
}
