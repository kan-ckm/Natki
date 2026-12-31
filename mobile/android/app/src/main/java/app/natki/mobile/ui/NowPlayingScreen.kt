package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.QueueMusic
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.outlined.Bedtime
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.material.icons.outlined.KeyboardArrowDown
import androidx.compose.material.icons.outlined.Lyrics
import androidx.compose.material.icons.outlined.Repeat
import androidx.compose.material.icons.outlined.RepeatOne
import androidx.compose.material.icons.outlined.Shuffle
import androidx.compose.material.icons.outlined.SkipNext
import androidx.compose.material.icons.outlined.SkipPrevious
import androidx.compose.material.icons.outlined.Timer
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import app.natki.mobile.core.CoverPalette
import app.natki.mobile.core.Track
import app.natki.mobile.playback.PlaybackUiState
import app.natki.mobile.playback.RepeatUiMode
import app.natki.mobile.playback.SleepTimerOption
import app.natki.mobile.ui.components.SeekWave
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import app.natki.mobile.ui.theme.coverColor
import app.natki.mobile.ui.theme.formatDurationMs
import app.natki.mobile.ui.theme.largeCover
import coil.compose.AsyncImage
import kotlinx.coroutines.launch

class PlayerActions(
    val close: () -> Unit,
    val togglePlayPause: () -> Unit,
    val seek: (Long) -> Unit,
    val previous: () -> Unit,
    val next: () -> Unit,
    val cycleRepeat: () -> Unit,
    val toggleShuffle: () -> Unit,
    val jumpTo: (Int) -> Unit,
    val moveInQueue: (Int, Int) -> Unit,
    val removeFromQueue: (Int) -> Unit,
    val clearUpcoming: () -> Unit,
    val saveQueue: (String, List<Track>) -> Unit,
    val openSleepTimer: () -> Unit,
    val openFocus: () -> Unit,
    val toggleLike: (Track) -> Unit,
)

private enum class PlayerPanel { COVER, LYRICS, QUEUE }

/** Below this there is no room for a big cover, as on a phone held sideways. */
private val SHORT_SCREEN = 520.dp
private val EDGE = 20.dp

/** The song that is playing, over the whole screen. Lyrics and the queue take the cover's place and the controls make room. */
@Composable
fun NowPlayingScreen(
    playback: PlaybackUiState,
    isLiked: Boolean,
    coverPalette: CoverPalette?,
    lyrics: LyricsUi,
    actions: PlayerActions,
    lyricsActions: LyricsActions,
) {
    val track = playback.currentTrack ?: return
    val colors = NatkiTheme.colors
    val reduceMotion = NatkiTheme.reduceMotion
    var panel by remember { mutableStateOf(PlayerPanel.COVER) }
    BackHandler { if (panel == PlayerPanel.COVER) actions.close() else panel = PlayerPanel.COVER }

    val glow by animateColorAsState(
        targetValue = coverPalette?.let(::coverColor) ?: colors.canvas,
        animationSpec = tween(if (reduceMotion) 0 else NatkiMotion.COVER_FADE_MS),
        label = "playerGlow",
    )
    val scope = rememberCoroutineScope()
    val pull = remember { Animatable(0f) }
    val close by rememberUpdatedState(actions.close)

    BoxWithConstraints(
        modifier = Modifier
            .fillMaxSize()
            // The lists inside take their own drags first, the rest of the screen can be pulled down to close it
            .pointerInput(Unit) {
                detectVerticalDragGestures(
                    onDragEnd = {
                        if (pull.value > 110.dp.toPx()) close() else scope.launch { pull.animateTo(0f) }
                    },
                    onDragCancel = { scope.launch { pull.animateTo(0f) } },
                ) { change, amount ->
                    change.consume()
                    scope.launch { pull.snapTo((pull.value + amount).coerceAtLeast(0f)) }
                }
            }
            .graphicsLayer { translationY = pull.value }
            .background(colors.canvas)
            .background(
                Brush.verticalGradient(0f to glow.copy(alpha = 0.40f), 0.55f to glow.copy(alpha = 0.16f), 1f to glow.copy(alpha = 0f)),
            )
            .statusBarsPadding()
            .navigationBarsPadding(),
    ) {
        val short = maxHeight < SHORT_SCREEN
        val compact = short || panel != PlayerPanel.COVER
        Column(modifier = Modifier.fillMaxSize()) {
            AnimatedContent(
                targetState = panel,
                transitionSpec = {
                    val ms = if (reduceMotion) 0 else NatkiMotion.TOGGLE_MS
                    fadeIn(tween(ms)) togetherWith fadeOut(tween(ms))
                },
                label = "playerPanel",
                modifier = Modifier.weight(1f),
            ) { shown ->
                Column(modifier = Modifier.fillMaxSize()) {
                    if (shown == PlayerPanel.COVER && !short) {
                        CoverTop(playback.formatLabel, actions.close)
                        SwipeCover(track, actions, Modifier.weight(1f).fillMaxWidth().padding(horizontal = EDGE))
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(start = EDGE, end = 8.dp, top = 18.dp, bottom = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            SongNames(track, titleSize = 23f, titleLines = 2)
                            LikeButton(isLiked) { actions.toggleLike(track) }
                        }
                    } else {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            CloseButton(actions.close)
                            ArtworkBox(url = track.thumbnail, size = 44.dp, cornerRadius = 9.dp)
                            Spacer(Modifier.width(12.dp))
                            SongNames(track, titleSize = 15f, titleLines = 1)
                            LikeButton(isLiked) { actions.toggleLike(track) }
                        }
                        val room = Modifier.weight(1f).fillMaxWidth().padding(horizontal = EDGE)
                        when (shown) {
                            PlayerPanel.COVER -> Spacer(room)
                            PlayerPanel.LYRICS -> LyricsPanel(track, playback.positionMs, lyrics, lyricsActions, actions.seek, room)
                            PlayerPanel.QUEUE -> QueuePanel(playback, actions, room)
                        }
                    }
                }
            }
            SeekRow(playback, track, compact, actions.seek)
            Transport(playback, compact, actions)
            PanelBar(playback, panel, actions) { panel = if (panel == it) PlayerPanel.COVER else it }
        }
    }
}

@Composable
private fun CoverTop(formatLabel: String, onClose: () -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CloseButton(onClose)
        Box(modifier = Modifier.weight(1f), contentAlignment = Alignment.Center) {
            Text(text = formatLabel, style = NatkiTypography.mono(11f, NatkiTheme.colors.textSecondary))
        }
        Spacer(Modifier.size(48.dp))
    }
}

@Composable
private fun CloseButton(onClose: () -> Unit) {
    IconButton(onClick = onClose, modifier = Modifier.size(48.dp)) {
        Icon(
            imageVector = Icons.Outlined.KeyboardArrowDown,
            contentDescription = NatkiTheme.strings.close,
            tint = NatkiTheme.colors.textPrimary,
            modifier = Modifier.size(30.dp),
        )
    }
}

@Composable
private fun RowScope.SongNames(track: Track, titleSize: Float, titleLines: Int) {
    val colors = NatkiTheme.colors
    Column(modifier = Modifier.weight(1f)) {
        Text(
            text = track.title,
            style = NatkiTypography.display(titleSize, colors.textPrimary),
            maxLines = titleLines,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            text = track.artist.ifBlank { NatkiTheme.strings.unknownArtist },
            // Lighter than secondary text elsewhere, it can sit on the cover's colour
            color = colors.textPrimary.copy(alpha = 0.72f),
            fontSize = if (titleLines > 1) 15.sp else 12.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(top = 2.dp),
        )
    }
}

@Composable
private fun LikeButton(isLiked: Boolean, onToggle: () -> Unit) {
    val strings = NatkiTheme.strings
    TransportButton(
        icon = if (isLiked) Icons.Filled.Favorite else Icons.Outlined.FavoriteBorder,
        label = if (isLiked) strings.unlike else strings.like,
        tint = toggledColor(isLiked),
        onClick = onToggle,
    )
}

@Composable
private fun SwipeCover(track: Track, actions: PlayerActions, modifier: Modifier) {
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val slide = remember(track.id) { Animatable(0f) }
    val current by rememberUpdatedState(actions)
    BoxWithConstraints(modifier = modifier, contentAlignment = Alignment.Center) {
        val side = min(maxWidth, maxHeight)
        Box(
            modifier = Modifier
                .pointerInput(track.id) {
                    detectHorizontalDragGestures(
                        onDragEnd = {
                            val far = 72.dp.toPx()
                            if (slide.value < -far || slide.value > far) {
                                haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                if (slide.value < 0f) current.next() else current.previous()
                            }
                            scope.launch { slide.animateTo(0f) }
                        },
                        onDragCancel = { scope.launch { slide.animateTo(0f) } },
                    ) { change, amount ->
                        change.consume()
                        scope.launch { slide.snapTo(slide.value + amount) }
                    }
                }
                .graphicsLayer { translationX = slide.value * 0.7f },
        ) {
            // The small cover is already here, the sharp one lands on top of it and is simply missing without a network
            ArtworkBox(url = track.thumbnail, size = side, cornerRadius = 22.dp)
            AsyncImage(
                model = largeCover(track.thumbnail),
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.size(side).clip(RoundedCornerShape(22.dp)),
            )
        }
    }
}

@Composable
private fun SeekRow(playback: PlaybackUiState, track: Track, compact: Boolean, onSeek: (Long) -> Unit) {
    val colors = NatkiTheme.colors
    val duration = playback.durationMs.coerceAtLeast(1L)
    var scrubbing by remember(track.id) { mutableStateOf<Float?>(null) }
    val progress = scrubbing ?: (playback.positionMs.toFloat() / duration).coerceIn(0f, 1f)
    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = EDGE)) {
        SeekWave(
            songId = track.id,
            progress = progress,
            label = NatkiTheme.strings.screens.seekBar,
            onScrub = { scrubbing = it },
            onSeek = { onSeek((it * duration).toLong()) },
            modifier = Modifier.fillMaxWidth().height(animatedSize(if (compact) 36.dp else 52.dp)),
        )
        Row(modifier = Modifier.fillMaxWidth().padding(top = 4.dp), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(formatDurationMs((progress * duration).toLong()), style = NatkiTypography.mono(11f, colors.textSecondary))
            Text(formatDurationMs(playback.durationMs), style = NatkiTypography.mono(11f, colors.textSecondary))
        }
    }
}

@Composable
private fun Transport(playback: PlaybackUiState, compact: Boolean, actions: PlayerActions) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val haptics = LocalHapticFeedback.current
    val playSize = animatedSize(if (compact) 52.dp else 68.dp)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp)
            .padding(top = animatedSize(if (compact) 0.dp else 8.dp), bottom = animatedSize(if (compact) 2.dp else 10.dp)),
        horizontalArrangement = Arrangement.SpaceEvenly,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TransportButton(Icons.Outlined.Shuffle, strings.shuffle, toggledColor(playback.shuffleEnabled), onClick = actions.toggleShuffle)
        TransportButton(Icons.Outlined.SkipPrevious, strings.previous, colors.textPrimary, iconSize = 34.dp, onClick = actions.previous)
        Box(
            modifier = Modifier
                .size(playSize)
                .clip(CircleShape)
                .background(colors.accent)
                .clickable {
                    haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    actions.togglePlayPause()
                },
            contentAlignment = Alignment.Center,
        ) {
            if (playback.isResolving || playback.isBuffering) {
                CircularProgressIndicator(color = colors.accentInk, strokeWidth = 2.5.dp, modifier = Modifier.size(playSize * 0.4f))
            } else {
                Icon(
                    imageVector = if (playback.isPlaying) Icons.Filled.Pause else Icons.Filled.PlayArrow,
                    contentDescription = if (playback.isPlaying) strings.pause else strings.play,
                    tint = colors.accentInk,
                    modifier = Modifier.size(playSize * 0.53f),
                )
            }
        }
        TransportButton(Icons.Outlined.SkipNext, strings.next, colors.textPrimary, iconSize = 34.dp, onClick = actions.next)
        TransportButton(
            icon = if (playback.repeatMode == RepeatUiMode.ONE) Icons.Outlined.RepeatOne else Icons.Outlined.Repeat,
            label = strings.repeat,
            tint = toggledColor(playback.repeatMode != RepeatUiMode.OFF),
            onClick = actions.cycleRepeat,
        )
    }
}

@Composable
private fun TransportButton(icon: ImageVector, label: String, tint: Color, iconSize: Dp = 24.dp, onClick: () -> Unit) {
    val haptics = LocalHapticFeedback.current
    IconButton(
        onClick = {
            haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
            onClick()
        },
        modifier = Modifier.size(48.dp),
    ) {
        Icon(imageVector = icon, contentDescription = label, tint = tint, modifier = Modifier.size(iconSize))
    }
}

/** Under the thumb: what takes the cover's place, and the two timers. */
@Composable
private fun PanelBar(playback: PlaybackUiState, panel: PlayerPanel, actions: PlayerActions, onToggle: (PlayerPanel) -> Unit) {
    val strings = NatkiTheme.strings
    Row(modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp).padding(bottom = 6.dp)) {
        PanelButton(Icons.Outlined.Lyrics, strings.lyrics, isOn = panel == PlayerPanel.LYRICS) { onToggle(PlayerPanel.LYRICS) }
        PanelButton(Icons.AutoMirrored.Outlined.QueueMusic, strings.queue, isOn = panel == PlayerPanel.QUEUE) { onToggle(PlayerPanel.QUEUE) }
        val sleepOn = playback.sleepTimerOption != SleepTimerOption.OFF
        PanelButton(
            icon = Icons.Outlined.Bedtime,
            label = strings.sleepTimer,
            isOn = sleepOn,
            countdown = playback.sleepRemainingMs?.takeIf { sleepOn && it > 0L },
            onClick = actions.openSleepTimer,
        )
        val focus = playback.focusTimer
        PanelButton(
            icon = Icons.Outlined.Timer,
            label = strings.focusMode,
            isOn = focus.isRunning,
            countdown = focus.remainingMs.takeIf { focus.isRunning },
            onClick = actions.openFocus,
        )
    }
}

@Composable
private fun RowScope.PanelButton(icon: ImageVector, label: String, isOn: Boolean, countdown: Long? = null, onClick: () -> Unit) {
    val colors = NatkiTheme.colors
    val haptics = LocalHapticFeedback.current
    val tint = toggledColor(isOn)
    val fill by animateColorAsState(
        targetValue = if (isOn) colors.pillActive else colors.pillActive.copy(alpha = 0f),
        animationSpec = tween(if (NatkiTheme.reduceMotion) 0 else NatkiMotion.TOGGLE_MS, easing = NatkiMotion.IosEasing),
        label = "panelButton",
    )
    Column(
        modifier = Modifier
            .weight(1f)
            .height(52.dp)
            .clip(RoundedCornerShape(16.dp))
            .background(fill)
            .clickable {
                haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                onClick()
            },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(3.dp, Alignment.CenterVertically),
    ) {
        Icon(imageVector = icon, contentDescription = null, tint = tint, modifier = Modifier.size(21.dp))
        if (countdown != null) {
            Text(formatDurationMs(countdown), style = NatkiTypography.mono(10f, tint), maxLines = 1)
        } else {
            Text(label, color = tint, fontSize = 10.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun toggledColor(isOn: Boolean): Color {
    val colors = NatkiTheme.colors
    val color by animateColorAsState(
        targetValue = if (isOn) colors.accent else colors.textSecondary,
        animationSpec = tween(if (NatkiTheme.reduceMotion) 0 else NatkiMotion.TOGGLE_MS, easing = NatkiMotion.IosEasing),
        label = "toggledColor",
    )
    return color
}

@Composable
private fun animatedSize(target: Dp): Dp {
    val size by animateDpAsState(
        targetValue = target,
        animationSpec = tween(if (NatkiTheme.reduceMotion) 0 else NatkiMotion.TOGGLE_MS, easing = NatkiMotion.IosEasing),
        label = "playerSize",
    )
    return size
}
