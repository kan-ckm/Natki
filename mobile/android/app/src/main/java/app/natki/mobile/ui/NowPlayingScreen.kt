package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.Track
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.playback.PlaybackUiState
import app.natki.mobile.playback.RepeatUiMode
import app.natki.mobile.playback.SleepTimerOption
import app.natki.mobile.ui.components.IslandState
import app.natki.mobile.ui.components.PlayGlyph
import app.natki.mobile.ui.components.SeekWave
import app.natki.mobile.ui.components.SoftCover
import app.natki.mobile.ui.components.islandCover
import app.natki.mobile.ui.components.rememberPress
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import app.natki.mobile.ui.theme.formatDurationMs
import app.natki.mobile.ui.theme.largeCover
import coil.compose.AsyncImage
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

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
    val openMenu: (Track) -> Unit,
)

private enum class PlayerPanel { COVER, LYRICS, QUEUE }

/** Below this there is no room for a big cover, as on a phone held sideways. */
internal val SHORT_SCREEN = 520.dp
private val EDGE = 20.dp

/** The song that is playing, over the whole screen. Lyrics and the queue take the cover's place and the controls make room. */
@OptIn(ExperimentalSharedTransitionApi::class)
@Composable
fun NowPlayingScreen(
    island: IslandState,
    playback: PlaybackUiState,
    isLiked: Boolean,
    lyrics: LyricsUi,
    actions: PlayerActions,
    lyricsActions: LyricsActions,
) {
    val track = playback.currentTrack ?: return
    val colors = NatkiTheme.colors
    val reduceMotion = NatkiTheme.reduceMotion
    var panel by rememberSaveable { mutableStateOf(PlayerPanel.COVER) }
    BackHandler(enabled = island.isOpen) { if (panel == PlayerPanel.COVER) actions.close() else panel = PlayerPanel.COVER }

    BoxWithConstraints(
        modifier = Modifier
            .fillMaxSize()
            .background(colors.canvas),
    ) {
        SoftCover(track.thumbnail, Modifier.fillMaxSize(), strength = 0.55f)
        // WARP_SHADE and the controls' own shade, white text has to stand out on a white cover
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0f to colors.canvas.copy(alpha = 0.22f), 0.5f to colors.canvas.copy(alpha = 0.3f), 1f to colors.canvas.copy(alpha = 0.72f))))
        val short = maxHeight < SHORT_SCREEN
        val compact = short || panel != PlayerPanel.COVER
        Column(modifier = Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
            SharedTransitionLayout(modifier = Modifier.weight(1f)) {
                AnimatedContent(
                    targetState = panel,
                    transitionSpec = {
                        val ms = if (reduceMotion) 0 else NatkiMotion.TOGGLE_MS
                        fadeIn(tween(ms)) togetherWith fadeOut(tween(ms))
                    },
                    label = "playerPanel",
                    modifier = Modifier.fillMaxSize(),
                ) { shown ->
                    // The cover itself shrinks into the corner and grows back, like the player does into the bar
                    val flight = if (reduceMotion) {
                        Modifier
                    } else {
                        Modifier.sharedBounds(
                            rememberSharedContentState("cover"),
                            this,
                            enter = EnterTransition.None,
                            exit = ExitTransition.None,
                            boundsTransform = { _, _ -> spring(0.86f, 380f) },
                            resizeMode = SharedTransitionScope.ResizeMode.ScaleToBounds(ContentScale.Crop),
                        )
                    }
                    Column(modifier = Modifier.fillMaxSize()) {
                        if (shown == PlayerPanel.COVER && !short) {
                            CoverTop(actions.close) { actions.openMenu(track) }
                            SwipeCover(island, track, actions, Modifier.weight(1f).fillMaxWidth().padding(horizontal = EDGE), flight)
                            Badges(playback) { panel = PlayerPanel.QUEUE }
                            Row(
                                modifier = Modifier.fillMaxWidth().padding(start = EDGE, end = EDGE - DISC_AIR, top = 8.dp, bottom = 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                SongNames(track, titleSize = 23f, titleLines = 2)
                                LikeButton(isLiked) { actions.toggleLike(track) }
                                DownloadButton(track) { actions.openMenu(track) }
                            }
                        } else {
                            Row(
                                modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                CloseButton(actions.close)
                                Box(flight.islandCover(island, 10.dp)) { ArtworkBox(url = track.thumbnail, size = 44.dp, cornerRadius = 10.dp) }
                                Spacer(Modifier.width(12.dp))
                                SongNames(track, titleSize = 15f, titleLines = 1)
                                LikeButton(isLiked) { actions.toggleLike(track) }
                                MenuButton { actions.openMenu(track) }
                            }
                            val room = Modifier.weight(1f).fillMaxWidth().padding(horizontal = EDGE)
                            when (shown) {
                                PlayerPanel.COVER -> Spacer(room)
                                PlayerPanel.LYRICS -> LyricsPanel(track, lyrics, lyricsActions, actions.seek, room)
                                PlayerPanel.QUEUE -> QueuePanel(playback, actions, Modifier.weight(1f).fillMaxWidth().padding(horizontal = PAGE_EDGE))
                            }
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
private fun CoverTop(onClose: () -> Unit, onMenu: () -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CloseButton(onClose)
        Box(modifier = Modifier.weight(1f), contentAlignment = Alignment.Center) {
            // Says it can be pulled down
            Box(Modifier.size(36.dp, 5.dp).clip(CircleShape).background(NatkiTheme.colors.textPrimary.copy(alpha = 0.28f)))
        }
        MenuButton(onMenu)
    }
}

/** What is being heard on the left, what comes after it on the right. */
@Composable
private fun Badges(playback: PlaybackUiState, onOpenQueue: () -> Unit) {
    val colors = NatkiTheme.colors
    val next = playback.queue.getOrNull(playback.currentIndex + 1)?.takeIf { playback.repeatMode != RepeatUiMode.ONE }
    if (next == null && playback.formatLabel.isBlank()) return Spacer(Modifier.height(14.dp))
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = EDGE).padding(top = 6.dp).height(48.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (playback.formatLabel.isNotBlank()) {
            Text(
                text = playback.formatLabel,
                style = NatkiTypography.mono(10.5f, colors.textPrimary.copy(alpha = 0.88f)),
                maxLines = 1,
                modifier = Modifier.badge(colors.textPrimary).padding(horizontal = 9.dp, vertical = 4.dp),
            )
        } else {
            Spacer(Modifier.width(1.dp))
        }
        if (next != null) {
            val label = "${NatkiTheme.strings.upNextSection}: ${next.title}"
            Box(
                modifier = Modifier
                    .padding(start = 12.dp)
                    .height(48.dp)
                    .widthIn(max = 200.dp)
                    .clickable(remember { MutableInteractionSource() }, indication = null, role = Role.Button, onClick = onOpenQueue)
                    .clearAndSetSemantics { contentDescription = label },
                contentAlignment = Alignment.CenterEnd,
            ) {
                Row(
                    modifier = Modifier.badge(colors.textPrimary).padding(horizontal = 9.dp, vertical = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(5.dp),
                ) {
                    Glyph(R.drawable.ic_queue_music, null, colors.accent, 11.dp)
                    Text(next.title, style = NatkiTypography.mono(10.5f, colors.textPrimary.copy(alpha = 0.88f)), maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}

private fun Modifier.badge(ink: Color): Modifier = clip(CircleShape).background(ink.copy(alpha = 0.10f)).border(1.dp, ink.copy(alpha = 0.16f), CircleShape)

@Composable
private fun CloseButton(onClose: () -> Unit) {
    GlyphButton(R.drawable.ic_chevron, NatkiTheme.strings.close, onClose, modifier = Modifier.rotate(90f), size = 24.dp)
}

@Composable
private fun MenuButton(onOpen: () -> Unit) {
    GlyphButton(R.drawable.ic_more, NatkiTheme.strings.moreOptions, onOpen)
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
            text = track.artist.ifBlank { NatkiTheme.strings.unknownArtist } + if (titleLines > 1 && track.album.isNotBlank()) " · ${track.album}" else "",
            // Lighter than secondary text elsewhere, it can sit on the cover's colour
            color = colors.textPrimary.copy(alpha = 0.72f),
            fontSize = if (titleLines > 1) 15.sp else 12.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(top = 2.dp),
        )
    }
}

private val DISC = 40.dp

/** What a disc's touch area has around the disc, taken off the page's edge so the discs still line up with it. */
private val DISC_AIR = 4.dp

/** A disc of its own, as next to the title on the desktop. [progress] runs around its rim. */
@Composable
private fun Disc(@DrawableRes icon: Int, label: String, isOn: Boolean = false, progress: Float? = null, onClick: () -> Unit) {
    val colors = NatkiTheme.colors
    val press = rememberPress(0.88f)
    Box(
        modifier = Modifier
            .size(DISC + DISC_AIR * 2)
            .clickable(press.source, indication = null, role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = press.modifier
                .size(DISC)
                .clip(CircleShape)
                .background(colors.textPrimary.copy(alpha = 0.09f))
                .border(1.dp, colors.borderGlass, CircleShape),
            contentAlignment = Alignment.Center,
        ) {
            if (progress != null) {
                CircularProgressIndicator(
                    progress = { progress },
                    color = colors.accent,
                    trackColor = Color.Transparent,
                    strokeWidth = 2.dp,
                    modifier = Modifier.fillMaxSize(),
                )
            }
            Glyph(icon, label, if (isOn) colors.accent else colors.textPrimary, 17.dp)
        }
    }
}

@Composable
private fun LikeButton(isLiked: Boolean, onToggle: () -> Unit) {
    val strings = NatkiTheme.strings
    val haptics = LocalHapticFeedback.current
    Disc(
        icon = if (isLiked) R.drawable.ic_heart_filled else R.drawable.ic_heart,
        label = if (isLiked) strings.unlike else strings.like,
        isOn = isLiked,
    ) {
        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
        onToggle()
    }
}

/** A song that is already here is only taken off the phone through the menu, not by a stray touch. */
@Composable
private fun DownloadButton(track: Track, onOpenMenu: () -> Unit) {
    val offline = LocalOfflineUi.current ?: return
    val strings = NatkiTheme.strings.downloads
    when (offline.songs[track.id]?.status) {
        OfflineStatus.READY -> Disc(R.drawable.ic_check, strings.statusDownloaded, isOn = true, onClick = onOpenMenu)
        OfflineStatus.QUEUED, OfflineStatus.DOWNLOADING ->
            Disc(R.drawable.ic_close, strings.cancelDownload, progress = offline.progress[track.id] ?: 0f) { offline.actions.onRemove(track.id) }
        else -> Disc(R.drawable.ic_download, strings.download) { offline.actions.onDownload(listOf(track)) }
    }
}

@Composable
private fun SwipeCover(island: IslandState, track: Track, actions: PlayerActions, modifier: Modifier, flight: Modifier) {
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val slide = remember(track.id) { Animatable(0f) }
    val current by rememberUpdatedState(actions)
    BoxWithConstraints(modifier = modifier, contentAlignment = Alignment.Center) {
        val side = min(maxWidth, maxHeight)
        Box(
            modifier = flight
                .islandCover(island, COVER_CORNER)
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
            SharpCover(track, side, COVER_CORNER)
        }
    }
}

private val COVER_CORNER = 22.dp

/** The small cover is already here, the sharp one lands on top of it and is simply missing without a network. */
@Composable
fun SharpCover(track: Track, side: Dp, corner: Dp) {
    Box {
        ArtworkBox(url = track.thumbnail, size = side, cornerRadius = corner)
        AsyncImage(
            model = largeCover(track.thumbnail),
            contentDescription = null,
            contentScale = ContentScale.Crop,
            modifier = Modifier.size(side).clip(RoundedCornerShape(corner)),
        )
    }
}

@Composable
private fun SeekRow(playback: PlaybackUiState, track: Track, compact: Boolean, onSeek: (Long) -> Unit) {
    val colors = NatkiTheme.colors
    val duration = playback.lengthMs(track)
    var scrubbing by remember(track.id) { mutableStateOf<Float?>(null) }
    val clock = LocalSongClock.current
    val progress = { scrubbing ?: songProgress(clock(), duration) }
    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = EDGE)) {
        scrubbing?.let { ScrubTime(formatDurationMs((it * duration).toLong()), it) }
        SeekWave(
            songId = track.id,
            progress = progress,
            label = NatkiTheme.strings.screens.seekBar,
            onScrub = { scrubbing = it },
            onSeek = { onSeek((it * duration).toLong()) },
            modifier = Modifier.fillMaxWidth().height(animatedSize(if (compact) 36.dp else 52.dp)),
        )
        Row(modifier = Modifier.fillMaxWidth().padding(top = 4.dp), horizontalArrangement = Arrangement.SpaceBetween) {
            ClockText({ (progress() * duration).toLong() }, NatkiTypography.mono(11f, colors.textSecondary))
            Text(lengthLabel(duration), style = NatkiTypography.mono(11f, colors.textSecondary))
        }
    }
}

/** The time under the finger, over the wave and out from under the finger itself. */
@Composable
private fun ScrubTime(time: String, at: Float) {
    val colors = NatkiTheme.colors
    Text(
        text = time,
        style = NatkiTypography.mono(12f, colors.textPrimary),
        modifier = Modifier
            .layout { measurable, constraints ->
                val label = measurable.measure(constraints.copy(minWidth = 0, minHeight = 0))
                val x = (constraints.maxWidth * at - label.width / 2f).roundToInt().coerceIn(0, (constraints.maxWidth - label.width).coerceAtLeast(0))
                // Takes no room, or the wave would jump away from under the finger
                layout(constraints.maxWidth, 0) { label.place(x, -label.height - 6.dp.roundToPx()) }
            }
            .clip(CircleShape)
            .background(colors.canvas.copy(alpha = 0.72f))
            .border(1.dp, colors.borderGlass, CircleShape)
            .padding(horizontal = 10.dp, vertical = 4.dp),
    )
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
        TransportButton(R.drawable.ic_shuffle, strings.shuffle, toggledColor(playback.shuffleEnabled), isOn = playback.shuffleEnabled, onClick = actions.toggleShuffle)
        TransportButton(R.drawable.ic_prev, strings.previous, colors.textPrimary, iconSize = 30.dp, onClick = actions.previous)
        val press = rememberPress(0.9f)
        Box(
            modifier = press.modifier
                .size(playSize)
                .clip(CircleShape)
                .background(colors.accent)
                .clickable(press.source, LocalIndication.current, role = Role.Button) {
                    haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    actions.togglePlayPause()
                },
            contentAlignment = Alignment.Center,
        ) { PlayGlyph(playback.isPlaying, playback.isResolving || playback.isBuffering, colors.accentInk, playSize * 0.36f) }
        TransportButton(R.drawable.ic_next, strings.next, colors.textPrimary, iconSize = 30.dp, onClick = actions.next)
        TransportButton(
            icon = if (playback.repeatMode == RepeatUiMode.ONE) R.drawable.ic_repeat_one else R.drawable.ic_repeat,
            label = strings.repeat,
            tint = toggledColor(playback.repeatMode != RepeatUiMode.OFF),
            isOn = playback.repeatMode != RepeatUiMode.OFF,
            onClick = actions.cycleRepeat,
        )
    }
}

@Composable
private fun TransportButton(@DrawableRes icon: Int, label: String, tint: Color, iconSize: Dp = 20.dp, isOn: Boolean = false, onClick: () -> Unit) {
    val haptics = LocalHapticFeedback.current
    Box(contentAlignment = Alignment.Center) {
        GlyphButton(
            icon = icon,
            label = label,
            onClick = {
                haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                onClick()
            },
            modifier = Modifier.semantics { selected = isOn },
            tint = tint,
            size = iconSize,
        )
        // The colours of on and off are close, the dot tells them apart
        if (isOn) Box(Modifier.align(Alignment.BottomCenter).padding(bottom = 5.dp).size(4.dp).clip(CircleShape).background(tint))
    }
}

/** Under the thumb: what takes the cover's place. A timer joins them only while it runs, otherwise it waits in the menu. */
@Composable
private fun PanelBar(playback: PlaybackUiState, panel: PlayerPanel, actions: PlayerActions, onToggle: (PlayerPanel) -> Unit) {
    val strings = NatkiTheme.strings
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = EDGE).padding(bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        PanelButton(R.drawable.ic_lyrics, strings.lyrics, isOn = panel == PlayerPanel.LYRICS) { onToggle(PlayerPanel.LYRICS) }
        PanelButton(R.drawable.ic_queue_music, strings.queue, isOn = panel == PlayerPanel.QUEUE) { onToggle(PlayerPanel.QUEUE) }
        if (playback.sleepTimerOption != SleepTimerOption.OFF) {
            val left = playback.sleepRemainingMs?.takeIf { it > 0L }
            PanelButton(R.drawable.ic_clock, strings.sleepTimer, isOn = true, countdown = left, onClick = actions.openSleepTimer)
        }
        val focus = playback.focusTimer
        if (focus.isRunning) {
            PanelButton(R.drawable.ic_graphic_eq, strings.focusMode, isOn = true, countdown = focus.remainingMs, onClick = actions.openFocus)
        }
    }
}

@Composable
private fun RowScope.PanelButton(@DrawableRes icon: Int, label: String, isOn: Boolean, countdown: Long? = null, onClick: () -> Unit) {
    val colors = NatkiTheme.colors
    val haptics = LocalHapticFeedback.current
    val tint = toggledColor(isOn)
    val fill by animateColorAsState(
        targetValue = colors.textPrimary.copy(alpha = if (isOn) 0.16f else 0.06f),
        animationSpec = tween(if (NatkiTheme.reduceMotion) 0 else NatkiMotion.TOGGLE_MS, easing = NatkiMotion.IosEasing),
        label = "panelButton",
    )
    val press = rememberPress(0.96f)
    Row(
        modifier = Modifier
            .weight(1f)
            .then(press.modifier)
            .height(48.dp)
            .clip(CircleShape)
            .background(fill)
            .clickable(press.source, LocalIndication.current, role = Role.Button) {
                haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                onClick()
            }
            .padding(horizontal = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
    ) {
        Glyph(icon, label.takeIf { countdown != null }, tint, 17.dp)
        if (countdown != null) {
            Text(formatDurationMs(countdown), style = NatkiTypography.mono(12f, tint), maxLines = 1)
        } else {
            Text(label, color = tint, fontSize = 13.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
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
