package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationVector1D
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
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
import androidx.compose.foundation.layout.displayCutoutPadding
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.GraphicsLayerScope
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.input.pointer.util.addPointerInputChange
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.PlayerLook
import app.natki.mobile.core.Track
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.playback.PlaybackUiState
import app.natki.mobile.playback.RepeatUiMode
import app.natki.mobile.playback.SleepTimerOption
import app.natki.mobile.ui.components.IslandState
import app.natki.mobile.ui.components.PlayGlyph
import app.natki.mobile.ui.components.SeekWave
import app.natki.mobile.ui.components.SkipButton
import app.natki.mobile.ui.components.SoftCover
import app.natki.mobile.ui.components.glassButton
import app.natki.mobile.ui.components.islandCover
import app.natki.mobile.ui.components.rememberPress
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import app.natki.mobile.ui.theme.formatDurationMs
import app.natki.mobile.ui.theme.largeCover
import coil.compose.AsyncImage
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.sign
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch

class PlayerActions(
    val close: () -> Unit,
    val togglePlayPause: () -> Unit,
    val seek: (Long) -> Unit,
    val previous: () -> Unit,
    val next: () -> Unit,
    val cycleRepeat: () -> Unit,
    val toggleShuffle: () -> Unit,
    /** Twice as fast, for as long as it is on. */
    val hurry: (Boolean) -> Unit,
    val jumpTo: (Int) -> Unit,
    val moveInQueue: (Int, Int) -> Unit,
    val removeFromQueue: (Int) -> Unit,
    val clearUpcoming: () -> Unit,
    val saveQueue: (String, List<Track>) -> Unit,
    val openSleepTimer: () -> Unit,
    val openFocus: () -> Unit,
    val video: VideoSource,
    val toggleLike: (Track) -> Unit,
    val learn: (PlayerHint) -> Unit,
    /** For a song, and with what opens the queue unless that is open. */
    val openMenu: (Track, (() -> Unit)?) -> Unit,
    val openArtist: (Track) -> Unit,
)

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
    hint: PlayerHint?,
    onPanel: (PlayerPanel) -> Unit = {},
) {
    val track = playback.currentTrack ?: return
    val colors = NatkiTheme.colors
    val reduceMotion = NatkiTheme.reduceMotion
    val pages = rememberPlayerPages(actions.learn)
    val openMenu = { actions.openMenu(track, { pages.show(PlayerPanel.QUEUE) }.takeIf { pages.panel != PlayerPanel.QUEUE }) }
    val panel = pages.panel
    LaunchedEffect(panel) { onPanel(panel) }
    val isEdge = LocalPlayerLook.current == PlayerLook.EDGE
    val hintPlay = rememberHintPlay(hint, island.isFull && panel == PlayerPanel.COVER, playback, lyrics, lyricsActions.load)
    BackHandler(enabled = island.isOpen) { if (panel == PlayerPanel.COVER) actions.close() else pages.show(PlayerPanel.COVER) }

    BoxWithConstraints(
        modifier = Modifier
            .fillMaxSize()
            .background(colors.canvas),
    ) {
        SoftCover(track.shown().thumbnail, Modifier.fillMaxSize(), strength = if (isEdge) 0.8f else 0.55f)
        // WARP_SHADE and the controls' own shade, white text has to stand out on a white cover
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0f to colors.canvas.copy(alpha = 0.22f), 0.5f to colors.canvas.copy(alpha = 0.3f), 1f to colors.canvas.copy(alpha = 0.72f))))
        // A low window can still be a narrow one, side by side there is no room in it
        val short = maxHeight < SHORT_SCREEN && maxWidth > maxHeight
        val toCover = { pages.show(PlayerPanel.COVER) }
        SharedTransitionLayout(modifier = Modifier.fillMaxSize().turnsPages(pages, island).statusBarsPadding().navigationBarsPadding().displayCutoutPadding()) {
            if (short) {
                // Side by side: the controls keep their place, the cover makes room for lyrics and the queue
                Row(modifier = Modifier.fillMaxSize()) {
                    Column(modifier = Modifier.weight(0.46f).fillMaxHeight()) {
                        PlayerTop(actions.close, showsGrip = false) { openMenu() }
                        Spacer(Modifier.weight(1f))
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(start = EDGE, end = EDGE - DISC_AIR, bottom = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            AnimatedVisibility(
                                visible = panel != PlayerPanel.COVER,
                                enter = if (reduceMotion) EnterTransition.None else expandHorizontally(NatkiMotion.close()),
                                exit = if (reduceMotion) ExitTransition.None else shrinkHorizontally(NatkiMotion.close()),
                            ) { SmallCover(island, track, pages, flight(this, isSmall = true), Modifier.padding(end = 12.dp), toCover) }
                            SongNames(track, titleSize = 19f, titleLines = 1, actions.openArtist)
                            LikeButton(isLiked) { actions.toggleLike(track) }
                            DownloadButton(track) { openMenu() }
                        }
                        Controls(playback, track, compact = true, actions)
                    }
                    PanelSwitch(panel, Modifier.weight(0.54f).fillMaxHeight()) { shown ->
                        if (shown == PlayerPanel.COVER) {
                            val place = if (isEdge) Modifier.reachesEdges(bottom = true, right = true) else Modifier.padding(vertical = 8.dp).fillMaxSize().clipToBounds().padding(EDGE)
                            SwipeCover(island, playback, actions, pages, place, flight(this), hintPlay)
                        } else {
                            val room = Modifier.padding(vertical = 8.dp).fillMaxSize().passesSideways(pages, island).then(room(pages, shown)).padding(end = PAGE_EDGE)
                            if (shown == PlayerPanel.LYRICS) LyricsPanel(track, lyrics, lyricsActions, playback.isPlaying, actions.seek, room) else QueuePanel(playback, actions, room)
                        }
                    }
                }
            } else {
                Column(modifier = Modifier.fillMaxSize()) {
                    PanelSwitch(panel, Modifier.weight(1f).fillMaxWidth()) { shown ->
                        Column(modifier = Modifier.fillMaxSize()) {
                            if (shown == PlayerPanel.COVER) {
                                if (isEdge) {
                                    Box(Modifier.weight(1f).fillMaxWidth()) {
                                        SwipeCover(island, playback, actions, pages, Modifier.reachesEdges(), flight(this@PanelSwitch), hintPlay)
                                        // The cover flies over them, they come once it has landed
                                        val landed = animateFloatAsState(if (island.isFull && !isTransitionActive) 1f else 0f, tween(NatkiMotion.MICRO_MS), label = "playerTop")
                                        Box(Modifier.graphicsLayer { alpha = landed.value }) { PlayerTop(actions.close, showsGrip = true) { openMenu() } }
                                    }
                                } else {
                                    PlayerTop(actions.close, showsGrip = true) { openMenu() }
                                    SwipeCover(island, playback, actions, pages, Modifier.weight(1f).fillMaxWidth().padding(horizontal = EDGE), flight(this@PanelSwitch), hintPlay)
                                }
                                Badges(playback) { pages.show(PlayerPanel.QUEUE) }
                                Row(
                                    modifier = Modifier.fillMaxWidth().padding(start = EDGE, end = EDGE - DISC_AIR, top = 8.dp, bottom = 8.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    SongNames(track, titleSize = 23f, titleLines = 2, actions.openArtist)
                                    LikeButton(isLiked) { actions.toggleLike(track) }
                                    DownloadButton(track) { openMenu() }
                                }
                            } else {
                                Row(
                                    modifier = Modifier.fillMaxWidth().padding(horizontal = EDGE - DISC_AIR, vertical = 4.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    CloseButton(actions.close)
                                    SmallCover(island, track, pages, flight(this@PanelSwitch, isSmall = true), Modifier.padding(start = 6.dp, end = 12.dp), toCover)
                                    SongNames(track, titleSize = 15f, titleLines = 1, actions.openArtist)
                                    LikeButton(isLiked) { actions.toggleLike(track) }
                                    MenuButton { openMenu() }
                                }
                                val room = Modifier.weight(1f).fillMaxWidth().passesSideways(pages, island).then(this@PanelSwitch.room(pages, shown))
                                if (shown == PlayerPanel.LYRICS) {
                                    LyricsPanel(track, lyrics, lyricsActions, playback.isPlaying, actions.seek, room.padding(horizontal = EDGE))
                                } else {
                                    QueuePanel(playback, actions, room.padding(horizontal = PAGE_EDGE))
                                }
                            }
                        }
                    }
                    Controls(playback, track, compact = panel != PlayerPanel.COVER, actions)
                    Spacer(Modifier.height(animatedSize(if (isEdge && panel == PlayerPanel.COVER) EDGE_LIFT else 0.dp)))
                }
            }
        }
    }
}

@Composable
private fun PanelSwitch(panel: PlayerPanel, modifier: Modifier, content: @Composable AnimatedVisibilityScope.(PlayerPanel) -> Unit) {
    val reduceMotion = NatkiTheme.reduceMotion
    AnimatedContent(
        targetState = panel,
        transitionSpec = {
            val change = if (reduceMotion) EnterTransition.None togetherWith ExitTransition.None else NatkiMotion.textIn() togetherWith NatkiMotion.textOut()
            // Lyrics and the queue must not pass over the controls beside them, a cover may reach up to the screen's edges
            change using SizeTransform(clip = initialState != PlayerPanel.COVER && targetState != PlayerPanel.COVER)
        },
        label = "playerPanel",
        modifier = modifier,
    ) { content(it) }
}

/** Lyrics and the queue pass beside each other, and come up from below where the cover was. */
@Composable
private fun AnimatedVisibilityScope.room(pages: PlayerPages, shown: PlayerPanel): Modifier {
    if (NatkiTheme.reduceMotion) return Modifier
    val passes = pages.before != PlayerPanel.COVER && pages.panel != PlayerPanel.COVER
    val side = if (shown == PlayerPanel.LYRICS) -1 else 1
    val enter = if (passes) slideInHorizontally(NatkiMotion.close()) { it * side } else slideInVertically(NatkiMotion.close()) { it / 8 }
    val exit = if (passes) slideOutHorizontally(NatkiMotion.close()) { it * side } else slideOutVertically(NatkiMotion.close()) { it / 8 }
    return Modifier.animateEnterExit(enter, exit).graphicsLayer {
        translationX = pages.shift.x
        translationY = pages.shift.y
    }
}

/** The cover itself shrinks into the small place and grows back, like the player does into the bar. */
@OptIn(ExperimentalSharedTransitionApi::class)
@Composable
private fun SharedTransitionScope.flight(scope: AnimatedVisibilityScope, isSmall: Boolean = false): Modifier {
    if (NatkiTheme.reduceMotion) return Modifier
    // The small one lies on top. Without a card to turn into it has to clear the view of the one that melts away.
    val clears = isSmall && LocalPlayerLook.current == PlayerLook.EDGE
    return Modifier.sharedBounds(
        rememberSharedContentState("cover"),
        scope,
        enter = if (clears) fadeIn(tween(NatkiMotion.MICRO_MS)) else EnterTransition.None,
        exit = if (clears) fadeOut(tween(NatkiMotion.MICRO_MS)) else ExitTransition.None,
        boundsTransform = { before, after -> if (after.width > before.width) NatkiMotion.open() else NatkiMotion.close() },
        resizeMode = SharedTransitionScope.ResizeMode.ScaleToBounds(ContentScale.Crop),
    )
}

/**
 * The lower edge goes up with the finger. The upper one stays, past it the flight would cut it off. The big cover and the
 * small one lie on top of each other in flight, so both of them do it.
 */
private fun GraphicsLayerScope.shrinkUnderPull(pages: PlayerPages, more: Float = 0f) {
    transformOrigin = TransformOrigin(0.5f, 0f)
    scaleX = 1f - pulledUp(pages, more)
    scaleY = scaleX
}

private fun Density.pulledUp(pages: PlayerPages, more: Float): Float = (-pages.shift.y / 360.dp.toPx() + more).coerceIn(0f, 0.3f)

@Composable
private fun SmallCover(island: IslandState, track: Track, pages: PlayerPages, flight: Modifier, modifier: Modifier, onOpen: () -> Unit) {
    val press = Modifier.clickable(remember { MutableInteractionSource() }, indication = null, onClickLabel = NatkiTheme.strings.back, role = Role.Button, onClick = onOpen)
    val isEdge = LocalPlayerLook.current == PlayerLook.EDGE
    Box(modifier.then(flight).islandCover(island, 10.dp).graphicsLayer { if (!isEdge) shrinkUnderPull(pages) }.then(press)) { ArtworkBox(url = track.shown().thumbnail, size = 44.dp, cornerRadius = 10.dp) }
}

@Composable
private fun Controls(playback: PlaybackUiState, track: Track, compact: Boolean, actions: PlayerActions) {
    SeekRow(playback, track, compact, actions.seek)
    Transport(playback, compact, actions)
    TimerBar(playback, actions)
}

@Composable
private fun PlayerTop(onClose: () -> Unit, showsGrip: Boolean, onMenu: () -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = EDGE - DISC_AIR, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CloseButton(onClose)
        Box(modifier = Modifier.weight(1f), contentAlignment = Alignment.Center) {
            // Says it can be pulled down
            if (showsGrip) Box(Modifier.size(36.dp, 5.dp).clip(CircleShape).background(NatkiTheme.colors.textPrimary.copy(alpha = 0.28f)))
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
            val label = "${NatkiTheme.strings.upNextSection}: ${next.shown().title}"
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
                    Text(next.shown().title, style = NatkiTypography.mono(10.5f, colors.textPrimary.copy(alpha = 0.88f)), maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}

private fun Modifier.badge(ink: Color): Modifier = clip(CircleShape).background(ink.copy(alpha = 0.10f)).border(1.dp, ink.copy(alpha = 0.16f), CircleShape)

@Composable
private fun CloseButton(onClose: () -> Unit) {
    GlassDisc(R.drawable.ic_chevron, NatkiTheme.strings.close, onClose, size = 22.dp, turned = 90f)
}

@Composable
private fun MenuButton(onOpen: () -> Unit) {
    GlassDisc(R.drawable.ic_more, NatkiTheme.strings.moreOptions, onOpen)
}

@Composable
private fun RowScope.SongNames(track: Track, titleSize: Float, titleLines: Int, openArtist: (Track) -> Unit) {
    val colors = NatkiTheme.colors
    val press = Modifier.clickable(remember { MutableInteractionSource() }, indication = null, onClickLabel = NatkiTheme.strings.people.goToArtist) { openArtist(track) }
    val song = track.shown()
    Column(modifier = Modifier.weight(1f).then(press)) {
        Text(
            text = song.title,
            style = NatkiTypography.display(titleSize, colors.textPrimary),
            maxLines = titleLines,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            text = song.artist.ifBlank { NatkiTheme.strings.unknownArtist } + if (titleLines > 1 && track.album.isNotBlank()) " · ${track.album}" else "",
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
    val haptics = LocalHapticFeedback.current
    GlassDisc(
        icon = if (isLiked) R.drawable.ic_heart_filled else R.drawable.ic_heart,
        label = if (isLiked) strings.unlike else strings.like,
        onClick = {
            haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
            onToggle()
        },
        tint = if (isLiked) NatkiTheme.colors.accent else NatkiTheme.colors.textPrimary,
    )
}

/** A song that is already here is only taken off the phone through the menu, not by a stray touch. */
@Composable
private fun DownloadButton(track: Track, onOpenMenu: () -> Unit) {
    val offline = LocalOfflineUi.current ?: return
    val strings = NatkiTheme.strings.downloads
    when (offline.songs[track.id]?.status) {
        OfflineStatus.READY -> GlassDisc(R.drawable.ic_download_done, strings.statusDownloaded, onOpenMenu, tint = NatkiTheme.colors.accent)
        OfflineStatus.QUEUED, OfflineStatus.DOWNLOADING ->
            GlassDisc(R.drawable.ic_close, strings.cancelDownload, { offline.actions.onRemove(setOf(track.id)) }, progress = offline.progress.value[track.id] ?: 0f)
        else -> GlassDisc(R.drawable.ic_download, strings.download, { offline.actions.onDownload(listOf(track)) })
    }
}

/** The covers of the queue beside each other. The one in the middle is playing, a swipe goes one song on or back. */
@Composable
private fun SwipeCover(island: IslandState, playback: PlaybackUiState, actions: PlayerActions, pages: PlayerPages, modifier: Modifier, flight: Modifier, hint: HintPlay) {
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val reel = rememberCoverReel(playback)
    val video = rememberVideo(actions.video, playback, island, isOnCover = pages.panel == PlayerPanel.COVER)
    val reduceMotion = NatkiTheme.reduceMotion
    val now by rememberUpdatedState(playback)
    val current by rememberUpdatedState(actions)
    val density = LocalDensity.current
    val isEdge = LocalPlayerLook.current == PlayerLook.EDGE
    val corner = if (isEdge) 0.dp else COVER_CORNER
    BoxWithConstraints(modifier = modifier, contentAlignment = Alignment.Center) {
        // Beside the controls instead of above them
        val isBeside = maxWidth > maxHeight
        val side = min(if (isEdge) maxWidth * EDGE_COVER else maxWidth, maxHeight)
        // Far enough for the next one to wait right behind the edge
        val page = with(density) { (if (isEdge) side else maxWidth + EDGE).toPx() }
        val drag = Modifier.pointerInput(page) {
            val speed = VelocityTracker()
            var moved = 0f
            detectHorizontalDragGestures(
                onDragStart = {
                    speed.resetTracking()
                    moved = 0f
                },
                onDragEnd = {
                    val pagesPerSecond = -speed.calculateVelocity().x / page
                    val way = CoverReel.wayOf(pagesPerSecond, moved)
                    val target = now.besideCurrent(way).takeIf { way != 0 }
                    if (target == null) {
                        scope.launch { reel.lean.settle() }
                    } else {
                        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        reel.going = way
                        current.jumpTo(target)
                    }
                },
                onDragCancel = { scope.launch { reel.lean.settle() } },
            ) { change, amount ->
                change.consume()
                speed.addPointerInputChange(change)
                moved -= amount / page
                // Nothing waits there, it gives way a little and comes back
                val hold = if (now.besideCurrent(if (reel.lean.value + amount < 0f) 1 else -1) == null) 0.3f else 1f
                scope.launch(start = CoroutineStart.UNDISPATCHED) { reel.lean.snapTo((reel.lean.value + amount / page * hold).coerceIn(-1.9f, 1.9f)) }
            }
        }
        val press = Modifier.clickable(
            interactionSource = remember { MutableInteractionSource() },
            indication = null,
            onClickLabel = NatkiTheme.strings.lyrics,
            role = Role.Button,
        ) {
            actions.learn(PlayerHint.LYRICS)
            pages.show(PlayerPanel.LYRICS)
        }
        val coverEnd = if (isEdge) side else (maxHeight + side) / 2
        QueuePeek(hint, playback, coverEnd - side * PEEK_ROOM, maxHeight, Modifier.align(Alignment.TopCenter).width(if (isEdge) maxWidth - EDGE * 2 else side))
        // Each for itself: as a whole they would draw the next one in from the side
        val giving = if (isEdge) Modifier else Modifier.graphicsLayer {
            scaleX = 1f - 0.05f * hint.pressed
            scaleY = scaleX
        }
        // Up to the edges it can't get smaller, it melts away further instead
        val melting = if (isEdge) Modifier.meltsAway(isBeside, { 1f }) { density.pulledUp(pages, hint.lifted * PEEK_ROOM) } else Modifier
        val place = when {
            !isEdge -> Modifier
            isBeside -> Modifier.align(Alignment.CenterEnd)
            else -> Modifier.align(Alignment.TopCenter).wrapContentSize(Alignment.TopCenter, unbounded = true)
        }
        Box(modifier = place.then(flight).islandCover(island, corner).then(press).then(drag).then(melting).size(side)) {
            // Two away only comes into sight when one swipe catches another
            val isFar by remember(reel.lean) { derivedStateOf { abs(reel.lean.value) > 0.98f } }
            val reach = if (reduceMotion) 0 else if (isFar) 2 else 1
            for (step in -reach..reach) {
                // The playing song is shown even if the queue has lost it
                val index = if (step == 0) playback.currentIndex else playback.besideCurrent(step) ?: continue
                val song = (if (step == 0) playback.currentTrack else playback.queue[index]) ?: continue
                key(index) {
                    val beside = Modifier.graphicsLayer {
                        translationX = (step + reel.lean.value) * page
                        if (!isEdge) shrinkUnderPull(pages, hint.lifted * PEEK_ROOM)
                    }
                    Box(beside.then(giving)) { PlayingCover(song, side, corner, video.takeIf { step == 0 }) }
                }
            }
            playback.currentTrack?.let { LyricsGlimpse(hint, it, corner, giving.align(Alignment.Center).width(min(side, this@BoxWithConstraints.maxWidth))) }
        }
    }
}

/** Where in the queue the song [step] places from this one is, null when there is none. */
internal fun PlaybackUiState.besideCurrent(step: Int): Int? {
    val index = currentIndex + step
    return when {
        index in queue.indices -> index
        repeatMode == RepeatUiMode.ALL && queue.size > 1 -> index.mod(queue.size)
        else -> null
    }
}

/** How far the covers are from resting, in covers. [lean] starts anew with every song, right where the last one was seen. */
internal class CoverReel {
    var lean = Animatable(0f)
    var index = -1
    var songId: String? = null

    /** The way a swipe has just decided on, until the song changes. */
    var going = 0

    /** To be asked while the new song is being drawn for the first time, a frame later the covers would already have jumped. */
    fun next(playback: PlaybackUiState): Animatable<Float, AnimationVector1D> {
        val now = playback.currentTrack?.id
        // The same song at another place in the queue, as after a shuffle, stays where it is seen
        if (now != songId || (going != 0 && playback.currentIndex != index)) {
            val way = when {
                going != 0 -> going
                playback.besideCurrent(-1) == index && index >= 0 -> 1
                playback.besideCurrent(1) == index && index >= 0 -> -1
                else -> 0
            }
            lean = Animatable(if (way == 0) 0f else (lean.value + way).coerceIn(-1.9f, 1.9f))
        }
        going = 0
        index = playback.currentIndex
        songId = now
        return lean
    }

    companion object {
        /** 1 on to the next, -1 back, 0 stays. A flick has to go the way the finger came, turning back is a change of mind. */
        fun wayOf(pagesPerSecond: Float, moved: Float): Int =
            swipeDirection(pagesPerSecond, moved, moving = false).takeIf { abs(moved) > 0.05f && it == moved.sign.toInt() } ?: 0
    }
}

private suspend fun Animatable<Float, AnimationVector1D>.settle() {
    animateTo(0f, NatkiMotion.close(0.0005f))
}

@Composable
private fun rememberCoverReel(playback: PlaybackUiState): CoverReel {
    val reel = remember { CoverReel() }
    val lean = remember(playback.currentTrack?.id, playback.currentIndex) { reel.next(playback) }
    val reduceMotion = NatkiTheme.reduceMotion
    LaunchedEffect(lean) { if (reduceMotion) lean.snapTo(0f) else lean.settle() }
    return reel
}

private val COVER_CORNER = 22.dp

/** The small cover is already here, the sharp one lands on top of it and is simply missing without a network. */
@Composable
fun SharpCover(track: Track, side: Dp, corner: Dp) {
    val cover = track.shown().thumbnail
    Box {
        ArtworkBox(url = cover, size = side, cornerRadius = corner)
        AsyncImage(
            model = largeCover(cover),
            contentDescription = null,
            contentScale = ContentScale.Crop,
            modifier = Modifier.size(side).clip(RoundedCornerShape(corner)),
        )
    }
}

/** The cover on its way between the bar and the player, where it turns into the one [look] has. */
@Composable
internal fun FlyingCover(track: Track, side: Dp, island: IslandState, look: PlayerLook) {
    val isBeside = LocalConfiguration.current.screenHeightDp < SHORT_SCREEN.value
    Box(if (look == PlayerLook.EDGE) Modifier.meltsAway(isBeside, { island.progress }) else Modifier) { SharpCover(track, side, 0.dp) }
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
            beat = LocalBeat.current,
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
        SkipButton(backwards = true, strings.previous, size = 30.dp, onClick = actions.previous)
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
        var isHurrying by remember { mutableStateOf(false) }
        Box(contentAlignment = Alignment.TopCenter) {
            val hurry = { isOn: Boolean ->
                isHurrying = isOn
                actions.hurry(isOn)
            }
            SkipButton(backwards = false, strings.next, size = 30.dp, onHold = hurry, onClick = actions.next)
            HurryMark(isHurrying)
        }
        TransportButton(
            icon = if (playback.repeatMode == RepeatUiMode.ONE) R.drawable.ic_repeat_one else R.drawable.ic_repeat,
            label = strings.repeat,
            tint = toggledColor(playback.repeatMode != RepeatUiMode.OFF),
            isOn = playback.repeatMode != RepeatUiMode.OFF,
            onClick = actions.cycleRepeat,
        )
    }
}

/** Above the finger that holds the button down, and without taking room from anything. */
@Composable
private fun HurryMark(isOn: Boolean) {
    val colors = NatkiTheme.colors
    val calm = NatkiTheme.reduceMotion
    AnimatedVisibility(
        visible = isOn,
        modifier = Modifier.layout { measurable, _ ->
            val mark = measurable.measure(Constraints())
            layout(0, 0) { mark.place(-mark.width / 2, -mark.height - 4.dp.roundToPx()) }
        },
        enter = if (calm) EnterTransition.None else fadeIn() + scaleIn(NatkiMotion.makeRoom(), 0.7f),
        exit = if (calm) ExitTransition.None else fadeOut() + scaleOut(NatkiMotion.giveBackRoom(), 0.7f),
    ) {
        Text("2×", style = NatkiTypography.mono(13f, colors.textPrimary), modifier = Modifier.badge(colors.textPrimary).padding(horizontal = 10.dp, vertical = 4.dp))
    }
}

@Composable
private fun TransportButton(@DrawableRes icon: Int, label: String, tint: Color, isOn: Boolean = false, onClick: () -> Unit) {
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
        )
        // The colours of on and off are close, the dot tells them apart
        if (isOn) Box(Modifier.align(Alignment.BottomCenter).padding(bottom = 5.dp).size(4.dp).clip(CircleShape).background(tint))
    }
}

/**
 * The timers that run, each a tap away. Nothing otherwise: lyrics and the queue come with a tap and a swipe, and like the
 * timers themselves the queue is in the menu too.
 */
@Composable
private fun TimerBar(playback: PlaybackUiState, actions: PlayerActions) {
    val strings = NatkiTheme.strings
    val sleeps = playback.sleepTimerOption != SleepTimerOption.OFF
    val focus = playback.focusTimer
    val calm = NatkiTheme.reduceMotion
    AnimatedVisibility(
        visible = sleeps || focus.isRunning,
        enter = if (calm) EnterTransition.None else fadeIn() + expandVertically(NatkiMotion.makeRoom()),
        exit = if (calm) ExitTransition.None else fadeOut() + shrinkVertically(NatkiMotion.giveBackRoom()),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = EDGE),
            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        ) {
            TimerButton(sleeps, R.drawable.ic_moon, strings.sleepTimer, playback.sleepRemainingMs?.takeIf { it > 0L }, actions.openSleepTimer)
            TimerButton(focus.isRunning, R.drawable.ic_hourglass, strings.focusMode, focus.remainingMs, actions.openFocus)
        }
    }
    Spacer(Modifier.height(16.dp))
}

@Composable
private fun RowScope.TimerButton(isRunning: Boolean, @DrawableRes icon: Int, label: String, countdown: Long?, onClick: () -> Unit) {
    val colors = NatkiTheme.colors
    val haptics = LocalHapticFeedback.current
    val calm = NatkiTheme.reduceMotion
    val press = rememberPress(0.96f)
    AnimatedVisibility(
        visible = isRunning,
        modifier = Modifier.weight(1f, fill = false).widthIn(max = 168.dp),
        enter = if (calm) EnterTransition.None else fadeIn() + scaleIn(NatkiMotion.makeRoom(), 0.8f),
        exit = if (calm) ExitTransition.None else fadeOut() + scaleOut(NatkiMotion.giveBackRoom(), 0.8f),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .then(press.modifier)
                .height(48.dp)
                .glassButton(CircleShape)
                .background(colors.accent)
                .clickable(press.source, LocalIndication.current, role = Role.Button) {
                    haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    onClick()
                }
                .padding(horizontal = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        ) {
            Glyph(icon, label.takeIf { countdown != null }, colors.accentInk, 17.dp)
            if (countdown != null) {
                Text(formatDurationMs(countdown), style = NatkiTypography.mono(12f, colors.accentInk), maxLines = 1)
            } else {
                Text(label, color = colors.accentInk, fontSize = 13.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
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
