package app.natki.mobile.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.toSize
import app.natki.mobile.R
import app.natki.mobile.core.Track
import app.natki.mobile.playback.PlaybackUiState
import app.natki.mobile.ui.components.Backdrop
import app.natki.mobile.ui.components.DropletStyle
import app.natki.mobile.ui.components.IslandState
import app.natki.mobile.ui.components.LivelyGlyph
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.NatkiToastHost
import app.natki.mobile.ui.components.OpeningLap
import app.natki.mobile.ui.components.PlanetMark
import app.natki.mobile.ui.components.PlayGlyph
import app.natki.mobile.ui.components.SeekWave
import app.natki.mobile.ui.components.SkipButton
import app.natki.mobile.ui.components.Swap
import app.natki.mobile.ui.components.ToastEvent
import app.natki.mobile.ui.components.islandBar
import app.natki.mobile.ui.components.islandBarCover
import app.natki.mobile.ui.components.islandDrag
import app.natki.mobile.ui.components.rememberPress
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import app.natki.mobile.ui.theme.formatDurationMs

val DOCK_CORNER = 24.dp
val BAR_COVER_CORNER = 10.dp

/** In the order they stand, a page comes in from the side its tab is on. */
private val DOCK_TABS = listOf(AppTab.HOME, AppTab.SEARCH, AppTab.LIBRARY, AppTab.SETTINGS)

class DockActions(
    val selectTab: (AppTab) -> Unit,
    val togglePlayPause: () -> Unit,
    val next: () -> Unit,
    val seek: (Long) -> Unit,
    val toggleLike: (Track) -> Unit,
    val dismissToast: () -> Unit,
)

/** The one floating piece of glass: a message when there is one, the song that is playing, and the way around the app. */
@Composable
fun FloatingDock(
    island: IslandState,
    backdrop: Backdrop?,
    selectedTab: AppTab,
    playback: PlaybackUiState,
    isLiked: Boolean,
    toast: ToastEvent?,
    actions: DockActions,
    pickActions: PickActions,
) {
    val picks = LocalSongPicks.current
    val bump = dockBump(island, playback)
    GlassSurface(
        modifier = Modifier
            .fillMaxWidth()
            .islandBar(island)
            .graphicsLayer {
                val wider = bump.value.dp.toPx() / size.width
                scaleX = 1f + wider
                scaleY = 1f + wider * 0.6f
            },
        cornerRadius = DOCK_CORNER,
        elevated = true,
        backdrop = backdrop,
    ) {
        Column(modifier = Modifier.fillMaxWidth()) {
            NatkiToastHost(toast = toast, onDismiss = actions.dismissToast)
            val track = playback.currentTrack
            val editing = LocalDockPlace.current.editing
            val top: (@Composable (Modifier) -> Unit)? = when {
                editing != null -> ({ ChosenBar(editing.count, editing.tools, isEditing = true, it, editing.done) })
                picks.isOn -> ({ PickBar(picks, pickActions, it) })
                track != null -> ({ PlayBar(island, playback, track, isLiked, actions, it) })
                else -> null
            }
            if (top != null && LocalConfiguration.current.screenHeightDp < SHORT_SCREEN.value) {
                // Held sideways there is width to spare and hardly any height
                Row(verticalAlignment = Alignment.CenterVertically) {
                    top(Modifier.weight(1f))
                    DockTabs(selectedTab, actions.selectTab, Modifier.width(340.dp))
                }
            } else {
                if (top != null) {
                    top(Modifier)
                    DockLine()
                }
                DockTabs(selectedTab, actions.selectTab)
            }
        }
    }
}

/** Between what is on top in the dock and the tabs. */
@Composable
private fun DockLine() = Box(Modifier.padding(horizontal = 14.dp).fillMaxWidth().height(1.dp).background(NatkiTheme.colors.borderSubtle))

/** The dock swells for a moment when the song changes, stops or starts, and when the player folds back into it. */
@Composable
private fun dockBump(island: IslandState, playback: PlaybackUiState): Animatable<Float, *> {
    val bump = remember { Animatable(0f) }
    val calm = NatkiTheme.reduceMotion
    val now = Triple(playback.currentTrack?.id, playback.isPlaying, island.isShown)
    var seen by remember { mutableStateOf(now) }
    LaunchedEffect(now) {
        if (seen == now) return@LaunchedEffect
        seen = now
        // IMPULSE_VEL in native/src/shell/island.rs
        if (!calm && !island.isShown) bump.animateTo(0f, spring(dampingRatio = 0.5f, stiffness = 340f), initialVelocity = 135f)
    }
    return bump
}

@Composable
private fun PlayBar(island: IslandState, playback: PlaybackUiState, track: Track, isLiked: Boolean, actions: DockActions, modifier: Modifier = Modifier) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val haptics = LocalHapticFeedback.current
    val press = rememberPress(0.985f)
    Column(
        modifier = modifier
            .fillMaxWidth()
            .islandDrag(island)
            .then(press.modifier)
            .clickable(interactionSource = press.source, indication = null, onClickLabel = strings.screens.openPlayer, onClick = island::open)
            .padding(top = 6.dp),
    ) {
        Row(modifier = Modifier.padding(start = 10.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.islandBarCover(island)) { ArtworkBox(url = track.shown().thumbnail, size = 44.dp, cornerRadius = BAR_COVER_CORNER) }
            Spacer(Modifier.width(10.dp))
            Swap(track, Modifier.weight(1f), key = { it.id }, align = Alignment.CenterStart) { own ->
                val song = own.shown()
                Column(modifier = Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(
                        text = song.title,
                        color = colors.textPrimary,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = song.artist.ifBlank { strings.unknownArtist },
                        color = colors.textSecondary,
                        fontSize = 12.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            GlyphButton(
                onClick = {
                    haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    actions.toggleLike(track)
                },
                modifier = Modifier.width(42.dp),
            ) {
                LivelyGlyph(
                    icon = if (isLiked) R.drawable.ic_heart_filled else R.drawable.ic_heart,
                    label = if (isLiked) strings.unlike else strings.like,
                    tint = if (isLiked) colors.accent else colors.textSecondary,
                    size = 17.dp,
                )
            }
            PlayDisc(playback) {
                haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                actions.togglePlayPause()
            }
            SkipButton(backwards = false, strings.next, size = 21.dp, modifier = Modifier.width(42.dp), onClick = actions.next)
        }
        BarSeek(playback, track, actions.seek)
    }
}

@Composable
private fun PlayDisc(playback: PlaybackUiState, onToggle: () -> Unit) {
    val colors = NatkiTheme.colors
    val press = rememberPress(0.88f)
    Box(
        modifier = Modifier.size(width = 44.dp, height = 48.dp).clickable(press.source, indication = null, role = Role.Button, onClick = onToggle),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = press.modifier.size(36.dp).clip(CircleShape).background(colors.accent),
            contentAlignment = Alignment.Center,
        ) { PlayGlyph(playback.isPlaying, playback.isResolving || playback.isBuffering, colors.accentInk, 15.dp) }
    }
}

/** How far in, the song's own wave, and how long it runs. Only a drag moves the song, a tap here opens the player like the rest of the bar. */
@Composable
private fun BarSeek(playback: PlaybackUiState, track: Track, onSeek: (Long) -> Unit) {
    val small = NatkiTypography.mono(10f, NatkiTheme.colors.textTertiary)
    val duration = playback.lengthMs(track)
    val clock = LocalSongClock.current
    var scrubbing by remember(track.id) { mutableStateOf<Float?>(null) }
    val progress = { scrubbing ?: songProgress(clock(), duration) }
    Row(
        modifier = Modifier.fillMaxWidth().padding(start = 12.dp, end = 14.dp, top = 1.dp, bottom = 3.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        ClockText({ (progress() * duration).toLong() }, small)
        SeekWave(
            songId = track.id,
            progress = progress,
            label = NatkiTheme.strings.screens.seekBar,
            onScrub = { scrubbing = it },
            onSeek = { onSeek((it * duration).toLong()) },
            modifier = Modifier.weight(1f).height(18.dp),
            tapSeeks = false,
        )
        Text(lengthLabel(duration), style = small)
    }
}

/** After a restart the player knows the length only once it has loaded the song, the list knew it all along. */
internal fun PlaybackUiState.lengthMs(track: Track): Long = durationMs.takeIf { it > 0L } ?: ((track.durationSecs ?: 0L) * 1000L)

/** Until the length is known it says so, zero would be a lie. */
internal fun lengthLabel(ms: Long): String = if (ms > 0L) formatDurationMs(ms) else "-:--"

internal fun songProgress(placeMs: Long, lengthMs: Long): Float =
    if (lengthMs > 0L) (placeMs.toFloat() / lengthMs).coerceIn(0f, 1f) else 0f

/** Where the song is. Read it while drawing or in the smallest piece that shows it, it changes four times a second. */
val LocalSongClock = staticCompositionLocalOf<() -> Long> { { 0L } }

/** How fast the song goes by, for whatever moves on between two looks at [LocalSongClock]. */
val LocalSongSpeed = compositionLocalOf { 1f }

/** Only this text changes with the clock, and only once a second. */
@Composable
internal fun ClockText(ms: () -> Long, style: TextStyle) {
    val now by rememberUpdatedState(ms)
    val text by remember { derivedStateOf { formatDurationMs(now()) } }
    Text(text, style = style)
}

@Composable
private fun DockTabs(selectedTab: AppTab, onSelect: (AppTab) -> Unit, modifier: Modifier = Modifier) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    NatkiDropletSegmentedBar(
        items = DOCK_TABS,
        selected = selectedTab,
        onSelect = onSelect,
        onReselect = { onSelect(selectedTab) },
        label = { it.name },
        style = DropletStyle.SUBTLE,
        containerHeight = 48.dp,
        cornerRadius = 20.dp,
        modifier = modifier.padding(horizontal = 4.dp),
        itemContent = { item, isSelected, contentColor ->
            val icon = when (item) {
                AppTab.HOME -> if (isSelected) R.drawable.ic_home_filled else R.drawable.ic_home
                AppTab.SEARCH -> if (isSelected) R.drawable.ic_search_filled else R.drawable.ic_search
                AppTab.LIBRARY -> if (isSelected) R.drawable.ic_library_filled else R.drawable.ic_library
                AppTab.SETTINGS -> null
            }
            val labelText = when (item) {
                AppTab.HOME -> strings.navHome
                AppTab.SEARCH -> strings.navSearch
                AppTab.LIBRARY -> strings.navLibrary
                AppTab.SETTINGS -> strings.navSettings
            }
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(1.dp),
            ) {
                if (icon != null) {
                    Glyph(icon, null, if (isSelected) colors.accent else contentColor, 19.dp)
                } else {
                    // The planet is wider than the icons, so it may reach past their line without pushing the words down
                    PlanetMark(
                        size = 27.dp,
                        modifier = Modifier
                            .height(19.dp)
                            .requiredSize(27.dp)
                            .onGloballyPositioned { if (!OpeningLap.isDone) OpeningLap.home = Rect(it.positionInRoot(), it.size.toSize()) }
                            // It is on its way here from the opening
                            .graphicsLayer { alpha = if (OpeningLap.isDone) 1f else 0f },
                    )
                }
                Text(
                    text = labelText,
                    color = if (isSelected) colors.textPrimary else contentColor,
                    fontSize = 10.sp,
                    fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        },
    )
}
