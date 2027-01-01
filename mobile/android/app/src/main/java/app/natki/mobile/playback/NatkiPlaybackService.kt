package app.natki.mobile.playback

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.HttpDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.exoplayer.upstream.DefaultLoadErrorHandlingPolicy
import androidx.media3.exoplayer.upstream.LoadErrorHandlingPolicy
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionResult
import app.natki.mobile.MainActivity
import app.natki.mobile.NatkiApplication
import app.natki.mobile.core.net.NatkiHttp
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture

/** A refused link stays refused, so whoever plays it asks for a new one right away instead of after several silent tries. */
@OptIn(UnstableApi::class)
internal object RefusedLinkPolicy : DefaultLoadErrorHandlingPolicy() {
    override fun getRetryDelayMsFor(loadErrorInfo: LoadErrorHandlingPolicy.LoadErrorInfo): Long {
        val refused = (loadErrorInfo.exception as? HttpDataSource.InvalidResponseCodeException)?.responseCode == 403
        return if (refused) C.TIME_UNSET else super.getRetryDelayMsFor(loadErrorInfo)
    }
}

@OptIn(UnstableApi::class)
class NatkiPlaybackService : MediaSessionService() {

    companion object {
        const val ACTION_SET_HEADERS = "app.natki.mobile.SET_HEADERS"
        const val EXTRA_HEADERS = "headers"
        const val ACTION_SKIP_SILENCE = "app.natki.mobile.SKIP_SILENCE"
        const val EXTRA_ON = "on"
    }

    private var mediaSession: MediaSession? = null
    private lateinit var okHttpDataSourceFactory: OkHttpDataSource.Factory

    override fun onCreate() {
        super.onCreate()
        // Share NatkiHttp.client so ExoPlayer reaches a link over the same kind of address it was given to
        okHttpDataSourceFactory = OkHttpDataSource.Factory(NatkiHttp.client)

        val audioAttributes = AudioAttributes.Builder()
            .setUsage(C.USAGE_MEDIA)
            .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
            .build()

        val beat = NatkiApplication.from(this).playback.beat
        val renderers = object : DefaultRenderersFactory(this) {
            override fun buildAudioSink(context: Context, enableFloatOutput: Boolean, enableAudioTrackPlaybackParams: Boolean): AudioSink? =
                super.buildAudioSink(context, enableFloatOutput, enableAudioTrackPlaybackParams)?.let { BeatSink(it, beat) }
        }
        val player = ExoPlayer.Builder(this, renderers)
            .setMediaSourceFactory(
                DefaultMediaSourceFactory(
                    NatkiApplication.from(this).offline.cache.playbackFactory(
                        RangedDataSource.Factory(okHttpDataSourceFactory),
                    ),
                ).setLoadErrorHandlingPolicy(RefusedLinkPolicy),
            )
            .setAudioAttributes(audioAttributes, true)
            .setHandleAudioBecomingNoisy(true)
            .build()

        val launchIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP
        }
        val sessionActivity = PendingIntent.getActivity(
            this,
            0,
            launchIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        val callback = object : MediaSession.Callback {
            override fun onConnect(
                session: MediaSession,
                controller: MediaSession.ControllerInfo,
            ): MediaSession.ConnectionResult {
                val base = super.onConnect(session, controller)
                val commands = base.availableSessionCommands.buildUpon()
                    .add(SessionCommand(ACTION_SET_HEADERS, Bundle.EMPTY))
                    .add(SessionCommand(ACTION_SKIP_SILENCE, Bundle.EMPTY))
                    .build()
                return MediaSession.ConnectionResult.AcceptedResultBuilder(session)
                    .setAvailableSessionCommands(commands)
                    .setAvailablePlayerCommands(base.availablePlayerCommands)
                    .build()
            }

            override fun onCustomCommand(
                session: MediaSession,
                controller: MediaSession.ControllerInfo,
                customCommand: SessionCommand,
                args: Bundle,
            ): ListenableFuture<SessionResult> {
                if (customCommand.customAction == ACTION_SET_HEADERS) {
                    val headerBundle = args.getBundle(EXTRA_HEADERS)
                    val headers = mutableMapOf<String, String>()
                    headerBundle?.keySet()?.forEach { key ->
                        headerBundle.getString(key)?.let { value ->
                            headers[key] = value
                        }
                    }
                    okHttpDataSourceFactory.setDefaultRequestProperties(headers)
                    return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
                }
                if (customCommand.customAction == ACTION_SKIP_SILENCE) {
                    player.skipSilenceEnabled = args.getBoolean(EXTRA_ON)
                    return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
                }
                return super.onCustomCommand(session, controller, customCommand, args)
            }
        }

        mediaSession = MediaSession.Builder(this, QueuePlayer(player) { NatkiApplication.from(this).playback })
            .setSessionActivity(sessionActivity)
            .setCallback(callback)
            .build()
        NatkiLog.info(LogCategory.PLAYBACK, "NatkiPlaybackService created (OkHttpDataSource)")
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? =
        mediaSession

    override fun onTaskRemoved(rootIntent: Intent?) {
        val player = mediaSession?.player
        if (player == null || !player.playWhenReady || player.mediaItemCount == 0) {
            stopSelf()
        }
    }

    override fun onDestroy() {
        NatkiLog.info(LogCategory.PLAYBACK, "NatkiPlaybackService destroyed")
        mediaSession?.run {
            player.release()
            release()
            mediaSession = null
        }
        super.onDestroy()
    }
}
