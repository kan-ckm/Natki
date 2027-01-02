package app.natki.mobile.playback

import android.content.Context
import android.os.Looper
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player
import androidx.media3.common.Timeline
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.PlayerMessage
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.DefaultAudioSink
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import app.natki.mobile.core.net.NatkiHttp
import app.natki.mobile.offline.OfflineCache

/** A player with everything that shapes its sound. There are two of them while one song runs into the next. */
@OptIn(UnstableApi::class)
class Deck(context: Context, offline: OfflineCache, beat: BeatMeter, sound: SoundControl) {
    // The way NatkiHttp goes, so it reaches a link over the same kind of address it was given to. Each deck has its own, the headers belong to the link
    private val http = OkHttpDataSource.Factory(NatkiHttp.client)
    private val fade = Fade()
    private val shaper = SoundShaper(sound, fade)
    private var sink: BeatSink? = null

    val player: ExoPlayer = ExoPlayer.Builder(
        context,
        object : DefaultRenderersFactory(context) {
            override fun buildAudioSink(context: Context, enableFloatOutput: Boolean, enableAudioTrackPlaybackParams: Boolean): AudioSink =
                BeatSink(
                    DefaultAudioSink.Builder(context)
                        .setAudioProcessors(arrayOf(shaper))
                        .setEnableFloatOutput(false)
                        .setEnableAudioTrackPlaybackParams(enableAudioTrackPlaybackParams)
                        .build(),
                    beat,
                    shaper,
                ).also { sink = it }
        },
    )
        .setMediaSourceFactory(DefaultMediaSourceFactory(DefaultDataSource.Factory(context, offline.playbackFactory(RangedDataSource.Factory(http)))).setLoadErrorHandlingPolicy(RefusedLinkPolicy))
        .setAudioAttributes(MUSIC, true)
        .setHandleAudioBecomingNoisy(true)
        .build()

    private val planned = ArrayList<PlayerMessage>()

    fun setHeaders(headers: Map<String, String>) {
        http.setDefaultRequestProperties(headers)
    }

    /** Gets everything there so that [comeUp] is heard at once. Its beginning is shaped by then, so it has to know how it comes in. */
    fun load(next: NextSong, seconds: Float) {
        sink?.isHeard = false
        setHeaders(next.headers)
        player.volume = next.volume
        player.playbackParameters = next.parameters
        fade.up(seconds * next.parameters.speed)
        player.setMediaItem(next.item)
        player.prepare()
    }

    fun comeUp() {
        sink?.isHeard = true
        player.play()
    }

    /** Goes on by itself until it can't be heard any more, or until [stopsWith] no longer plays. */
    fun goDown(seconds: Float, stopsWith: Player) {
        // The speaker belongs to the next song now. Asked for while this one still holds it, this one would be stopped
        player.setAudioAttributes(MUSIC, false)
        sink?.isHeard = false
        // What was handed over already is still heard as it was
        fade.down((seconds - HANDED_OVER_SECS).coerceAtLeast(0.5f) * player.playbackParameters.speed)
        cancelPlans()
        var isOver = false
        val end = object : Player.Listener {
            fun over() {
                if (isOver) return
                isOver = true
                player.release()
            }

            override fun onPlaybackStateChanged(playbackState: Int) {
                if (player.playbackState == Player.STATE_ENDED) over()
            }
        }
        player.addListener(end)
        stopsWith.addListener(
            object : Player.Listener {
                private fun leave() {
                    stopsWith.removeListener(this)
                    end.over()
                }

                override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
                    if (!playWhenReady) leave()
                }

                override fun onPlaybackSuppressionReasonChanged(reason: Int) {
                    if (reason != Player.PLAYBACK_SUPPRESSION_REASON_NONE) leave()
                }

                override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) = leave()

                override fun onPositionDiscontinuity(oldPosition: Player.PositionInfo, newPosition: Player.PositionInfo, reason: Int) {
                    if (reason == Player.DISCONTINUITY_REASON_SEEK) leave()
                }
            },
        )
    }

    /** Calls [soon] and then [now] before the song ends, however often someone moves about in it. Zero [seconds] plans nothing. */
    fun planEnd(seconds: () -> Int, soon: () -> Unit, now: () -> Unit, changed: () -> Unit) {
        var window = LongRange.EMPTY
        val plan = {
            cancelPlans()
            changed()
            window = LongRange.EMPTY
            val length = player.duration
            val before = (seconds() * 1_000L * player.playbackParameters.speed).toLong()
            // A song that is hardly longer than that plays to its end
            if (before > 0 && length != C.TIME_UNSET && length > before * 3) {
                window = (length - before - GET_READY_MS).coerceAtLeast(0L)..length - before
                at(window.first, soon)
                at(window.last, now)
            }
        }
        replan = plan
        player.addListener(
            object : Player.Listener {
                override fun onTimelineChanged(timeline: Timeline, reason: Int) = plan()

                override fun onPlaybackParametersChanged(playbackParameters: PlaybackParameters) = plan()

                override fun onPositionDiscontinuity(oldPosition: Player.PositionInfo, newPosition: Player.PositionInfo, reason: Int) {
                    // Moved right past the place where it would have been told
                    if (reason == Player.DISCONTINUITY_REASON_SEEK && newPosition.positionMs in window) soon()
                }
            },
        )
    }

    /** To be called when how long songs run together has changed. */
    var replan: () -> Unit = {}
        private set

    private fun at(positionMs: Long, act: () -> Unit) {
        planned += player.createMessage { _, _ -> act() }.setLooper(Looper.getMainLooper()).setPosition(positionMs).setDeleteAfterDelivery(false).send()
    }

    private fun cancelPlans() {
        planned.forEach { it.cancel() }
        planned.clear()
    }

    private companion object {
        const val GET_READY_MS = 12_000L
        const val HANDED_OVER_SECS = 0.5f
        val MUSIC: AudioAttributes = AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build()
    }
}
