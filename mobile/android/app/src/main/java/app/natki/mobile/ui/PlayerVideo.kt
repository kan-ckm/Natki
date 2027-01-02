package app.natki.mobile.ui

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.PowerManager
import android.view.TextureView
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.currentStateAsState
import app.natki.mobile.core.SongVideo
import app.natki.mobile.core.Track
import app.natki.mobile.core.VideoUse
import app.natki.mobile.playback.PlaybackUiState
import app.natki.mobile.playback.VideoCache
import app.natki.mobile.playback.VideoPlayer
import app.natki.mobile.ui.components.IslandState
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first

class VideoSource(
    val use: VideoUse,
    val coverUse: VideoUse,
    val find: suspend (track: Track, sharp: Boolean) -> SongVideo?,
    val findCover: suspend (track: Track, sharp: Boolean) -> SongVideo?,
    val forget: suspend (SongVideo) -> Unit,
    val songPlace: () -> Long,
)

/** What the phone is connected to. */
internal enum class Connection { NONE, METERED, FREE }

/** Whether a video may load, and if so whether it may be a sharp one. Null when not. */
internal fun sharpVideo(use: VideoUse, connection: Connection): Boolean? = when {
    connection == Connection.NONE || use == VideoUse.OFF -> null
    connection == Connection.FREE -> true
    else -> false.takeIf { use == VideoUse.ALWAYS }
}

private fun connections(context: Context): Flow<Connection> = callbackFlow {
    val manager = context.getSystemService(ConnectivityManager::class.java)
    val callback = object : ConnectivityManager.NetworkCallback() {
        override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
            trySend(if (capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)) Connection.FREE else Connection.METERED)
        }

        override fun onLost(network: Network) {
            trySend(Connection.NONE)
        }
    }
    manager.registerDefaultNetworkCallback(callback)
    awaitClose { manager.unregisterNetworkCallback(callback) }
}.distinctUntilChanged()

internal fun batterySaver(context: Context): Flow<Boolean> = callbackFlow {
    val power = context.getSystemService(PowerManager::class.java)
    val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            trySend(power.isPowerSaveMode)
        }
    }
    ContextCompat.registerReceiver(context, receiver, IntentFilter(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED), ContextCompat.RECEIVER_NOT_EXPORTED)
    trySend(power.isPowerSaveMode)
    awaitClose { context.unregisterReceiver(receiver) }
}.distinctUntilChanged()

/** A song that is only skipped past has no need of a video. */
private const val SETTLE_MS = 700L
private const val FOLLOW_EVERY_MS = 400L

/** The video of the playing song while it can be seen, or else its moving cover. Null for everything that keeps the still one there. */
@Composable
internal fun rememberVideo(source: VideoSource, playback: PlaybackUiState, island: IslandState, isOnCover: Boolean): VideoPlayer? {
    val track = playback.currentTrack
    val isAwake = LocalLifecycleOwner.current.lifecycle.currentStateAsState().value.isAtLeast(Lifecycle.State.STARTED)
    if ((source.use == VideoUse.OFF && source.coverUse == VideoUse.OFF) || NatkiTheme.reduceMotion || track == null) return null
    val context = LocalContext.current
    val connection by remember(context) { connections(context) }.collectAsState(Connection.NONE)
    val savesBattery by remember(context) { batterySaver(context) }.collectAsState(true)
    val isSeen = isAwake && island.isOpen && isOnCover && !savesBattery
    val sharp = sharpVideo(source.use, connection).takeIf { isSeen }
    val sharpCover = sharpVideo(source.coverUse, connection).takeIf { isSeen }
    val isPlaying by rememberUpdatedState(playback.isPlaying && !playback.isResolving)
    val clock = LocalSongClock.current
    var video by remember { mutableStateOf<VideoPlayer?>(null) }

    LaunchedEffect(track.id, sharp, sharpCover, source) {
        if (sharp == null && sharpCover == null) return@LaunchedEffect
        snapshotFlow { island.isFull && isPlaying }.first { it }
        delay(SETTLE_MS)
        val cache = VideoCache.open(context)
        suspend fun playUntilBroken(found: SongVideo) {
            val player = VideoPlayer(context, found, cache, source.songPlace())
            video = player
            try {
                snapshotFlow { player.isBroken }.first { it }
            } finally {
                video = null
                player.release()
            }
            source.forget(found)
        }
        // A link that has run out is worth asking for another one, once
        if (sharp != null) for (attempt in 1..2) playUntilBroken(source.find(track, sharp) ?: break)
        if (sharpCover != null) source.findCover(track, sharpCover)?.let { playUntilBroken(it) }
    }
    val speed = LocalSongSpeed.current
    LaunchedEffect(video, isPlaying, speed) {
        val player = video ?: return@LaunchedEffect
        player.songSpeed = speed
        player.setPlaying(isPlaying)
        if (!isPlaying) return@LaunchedEffect snapshotFlow { clock() }.collect { player.follow(it) }
        while (true) {
            player.follow(source.songPlace())
            delay(FOLLOW_EVERY_MS)
        }
    }
    return video
}

/** The [video] comes up over the cover and fills it the same way, its sides are cut off like the desktop does. */
@Composable
internal fun PlayingCover(track: Track, side: Dp, corner: Dp, video: VideoPlayer?) {
    val share = animateFloatAsState(
        targetValue = if (video?.isShown == true) 1f else 0f,
        animationSpec = if (video == null) snap() else tween(NatkiMotion.COVER_FADE_MS, easing = NatkiMotion.IosEasing),
        label = "videoShare",
    )
    Box(Modifier.size(side).clip(RoundedCornerShape(corner)), contentAlignment = Alignment.Center) {
        // Wholly covered it would still shine through along the round corners. Once the video is gone the share is a frame late.
        Box(Modifier.graphicsLayer { alpha = if (video != null && share.value == 1f) 0f else 1f }) { SharpCover(track, side, corner) }
        if (video != null) {
            AndroidView(
                factory = { TextureView(it) },
                modifier = Modifier
                    .requiredSize(side * video.shape.coerceAtLeast(1f), side / video.shape.coerceAtMost(1f))
                    .graphicsLayer { alpha = share.value },
                update = { video.showOn(it) },
                onRelease = { video.leave(it) },
            )
        }
    }
}
