package app.natki.mobile.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.core.LyricLineUi
import app.natki.mobile.core.Track
import app.natki.mobile.playback.PlaybackUiState
import app.natki.mobile.ui.components.SoftCover
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** What the player shows no button for, and does by itself until it has been done once. */
enum class PlayerHint { LYRICS, QUEUE }

/** The part of the cover that makes way while the queue peeks out. */
internal const val PEEK_ROOM = 0.18f
private val PEEK_ROW = 50.dp
private val PEEK_GAP = 12.dp

/** The player doing for a moment what a finger would: the cover lifts off the queue, or gives under a tap and lets the lyrics through. */
@Stable
internal class HintPlay {
    private val lift = Animatable(0f)
    private val press = Animatable(0f)
    private val glimpse = Animatable(0f)

    val lifted: Float get() = lift.value
    val pressed: Float get() = press.value
    val lyricsSeen: Float get() = glimpse.value

    /** Words around the one being sung, taken once so they stay while they are read. */
    var lines by mutableStateOf<List<LyricLineUi>>(emptyList())
        private set
    var now by mutableStateOf<LyricLineUi?>(null)
        private set

    fun take(all: List<LyricLineUi>, positionMs: Long) {
        val sung = all.filter { it.text.isNotBlank() }
        val at = sung.indexOfLast { it.timeMs <= positionMs }.coerceAtLeast(0)
        now = sung.getOrNull(at)
        lines = sung.subList((at - 1).coerceAtLeast(0), (at + 2).coerceAtMost(sung.size))
    }

    suspend fun rest() {
        lift.snapTo(0f)
        press.snapTo(0f)
        glimpse.snapTo(0f)
    }

    suspend fun showQueue(calm: Boolean) {
        if (calm) lift.snapTo(1f) else lift.animateTo(1f, NatkiMotion.open())
        delay(if (calm) 2_000 else 550)
        if (calm) lift.snapTo(0f) else lift.animateTo(0f, NatkiMotion.open())
    }

    suspend fun showLyrics(calm: Boolean) = coroutineScope {
        if (!calm) {
            launch {
                press.animateTo(1f, tween(130, easing = NatkiMotion.IosEasing))
                press.animateTo(0f, NatkiMotion.open())
            }
            delay(110)
        }
        if (calm) glimpse.snapTo(1f) else glimpse.animateTo(1f, tween(320, easing = NatkiMotion.IosEasing))
        delay(if (calm) 2_000 else 1_000)
        if (calm) glimpse.snapTo(0f) else glimpse.animateTo(0f, tween(420, easing = NatkiMotion.IosEasing))
    }
}

/** Plays [hint] once each time the player [isOpen], and only when there is something to show: the next song, or lyrics. */
@Composable
internal fun rememberHintPlay(hint: PlayerHint?, isOpen: Boolean, playback: PlaybackUiState, lyrics: LyricsUi, loadLyrics: (Track) -> Unit): HintPlay {
    val play = remember { HintPlay() }
    val calm = NatkiTheme.reduceMotion
    val clock = LocalSongClock.current
    val track = playback.currentTrack
    var played by remember { mutableStateOf<PlayerHint?>(null) }
    LaunchedEffect(isOpen) { if (!isOpen) played = null }
    val wanted = hint.takeIf { isOpen && it != played }
    LaunchedEffect(wanted, track?.id) { if (wanted == PlayerHint.LYRICS && track != null) loadLyrics(track) }
    val lines = lyrics.lyrics?.lines.orEmpty()
    val isReady = when (wanted) {
        null -> false
        PlayerHint.LYRICS -> lines.any { it.text.isNotBlank() }
        PlayerHint.QUEUE -> playback.queue.size > playback.currentIndex + 1
    }
    LaunchedEffect(hint, isOpen, isReady) {
        // Done by hand meanwhile, or closed, and then nothing may stay halfway
        play.rest()
        if (!isReady) return@LaunchedEffect
        delay(900)
        when (hint) {
            PlayerHint.LYRICS -> {
                play.take(lines, clock())
                play.showLyrics(calm)
            }
            PlayerHint.QUEUE -> play.showQueue(calm)
            null -> Unit
        }
        played = hint
    }
    return play
}

/** The next songs, looking out from under the cover that has made way down to [coverEnd], in a room [height] high. */
@Composable
internal fun QueuePeek(play: HintPlay, playback: PlaybackUiState, coverEnd: Dp, height: Dp, modifier: Modifier) {
    val isSeen by remember(play) { derivedStateOf { play.lifted > 0.001f } }
    if (!isSeen) return
    val colors = NatkiTheme.colors
    val label = NatkiTheme.strings.screens.settings.swipeForQueue
    val top = coverEnd + PEEK_GAP
    val count = ((height - top) / PEEK_ROW).toInt().coerceIn(1, 2)
    Column(
        modifier = modifier
            .padding(top = top)
            .graphicsLayer {
                alpha = play.lifted.coerceIn(0f, 1f)
                translationY = (1f - play.lifted) * 56.dp.toPx()
            }
            .clearAndSetSemantics { contentDescription = label },
    ) {
        playback.queue.drop(playback.currentIndex + 1).take(count).forEachIndexed { nth, song ->
            Row(
                modifier = Modifier.fillMaxWidth().height(PEEK_ROW).graphicsLayer { alpha = if (nth == 0) 1f else 0.5f },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                ArtworkBox(url = song.thumbnail, size = 40.dp, cornerRadius = 8.dp)
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(song.title, color = colors.textPrimary, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(song.artist, color = colors.textSecondary, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}

/** The lyrics coming through the cover, as they will look once they are open. */
@Composable
internal fun LyricsGlimpse(play: HintPlay, track: Track, cornerRadius: Dp, modifier: Modifier) {
    val isSeen by remember(play) { derivedStateOf { play.lyricsSeen > 0.001f } }
    if (!isSeen) return
    val colors = NatkiTheme.colors
    val label = NatkiTheme.strings.screens.settings.tapForLyrics
    Box(
        modifier = modifier
            .fillMaxSize()
            .graphicsLayer { alpha = play.lyricsSeen }
            .clip(RoundedCornerShape(cornerRadius))
            .background(colors.canvas)
            .clearAndSetSemantics { contentDescription = label },
        contentAlignment = Alignment.CenterStart,
    ) {
        SoftCover(track.thumbnail, Modifier.fillMaxSize(), strength = 0.75f)
        Column(Modifier.padding(horizontal = 22.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            play.lines.forEach { line ->
                val isNow = line === play.now
                Text(
                    text = line.text,
                    color = colors.textPrimary.copy(alpha = if (isNow) 1f else 0.45f),
                    fontSize = if (isNow) 24.sp else 20.sp,
                    lineHeight = 30.sp,
                    fontWeight = FontWeight.Bold,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}
