package app.natki.mobile.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.PlaybackPrefs
import app.natki.mobile.core.PlayerLook
import app.natki.mobile.core.Track
import app.natki.mobile.ui.components.SoftCover
import app.natki.mobile.ui.theme.largeCover
import app.natki.mobile.ui.components.backdropSource
import app.natki.mobile.ui.components.rememberBackdrop
import app.natki.mobile.ui.components.rememberPress
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import coil.compose.AsyncImage
import kotlin.math.abs
import kotlin.math.sin

/** What the switches below it do, shown instead of told. The rows say it in words, so a screen reader passes over it. */
@Composable
fun SettingPicture(content: @Composable () -> Unit) {
    val colors = NatkiTheme.colors
    val shape = RoundedCornerShape(20.dp)
    Box(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.borderSubtle, shape)
            .then(if (NatkiTheme.reduceMotion) Modifier else Modifier.animateContentSize(NatkiMotion.close()))
            .clearAndSetSemantics {},
    ) { content() }
}

/** How loud each of the songs is by itself. */
private val LOUDNESS = listOf(1f, 0.42f, 0.74f)
private const val EVENED = 0.42f

/** Three songs in a row: as loud as each is or all the same, with or without the silence between, and what comes after the last. */
@Composable
fun PlaybackBars(prefs: PlaybackPrefs, modifier: Modifier, bars: Int = 11) {
    val colors = NatkiTheme.colors
    @Composable
    fun share(isOn: Boolean) = animateFloatAsState(if (isOn) 1f else 0f, if (NatkiTheme.reduceMotion) snap() else NatkiMotion.open(), label = "settingPicture")
    val even by share(prefs.evenVolume)
    val close by share(prefs.skipSilence)
    val more by share(prefs.autoplay)
    Canvas(modifier) {
        val step = size.width / (bars * 4 + 6.6f)
        val gap = step * (2.2f - 1.9f * close)
        var x = (size.width - step * (bars * (3 + more)) - gap * (2 + more)) / 2f
        repeat(4) { song ->
            val loudness = LOUDNESS.getOrElse(song) { 0.6f }
            val level = loudness + (minOf(loudness, EVENED) - loudness) * even
            val ink = if (song == 0) colors.accent else colors.textSecondary
            val alpha = if (song == 3) 0.5f * more.coerceIn(0f, 1f) else 1f
            repeat(bars) { bar ->
                val shape = 0.35f + 0.65f * abs(sin(bar * 1.9f + song * 2.3f))
                val high = (size.height * level * shape).coerceAtLeast(step * 0.5f)
                drawRoundRect(ink, Offset(x + step * 0.22f, (size.height - high) / 2f), Size(step * 0.56f, high), CornerRadius(step * 0.28f), alpha = alpha)
                x += step
            }
            x += gap
        }
    }
}

/** A cover with the bar over it: how glass looks, which colour the button has, and how things move. */
@Composable
fun LookPicture(song: Track?) {
    val colors = NatkiTheme.colors
    val calm = NatkiTheme.reduceMotion
    val behind = rememberBackdrop()
    val rise = remember { Animatable(0f) }
    var wasCalm by remember { mutableStateOf(calm) }
    LaunchedEffect(calm) {
        if (wasCalm == calm) return@LaunchedEffect
        wasCalm = calm
        rise.snapTo(1f)
        if (calm) rise.snapTo(0f) else rise.animateTo(0f, NatkiMotion.open())
    }
    Box(Modifier.fillMaxWidth().height(168.dp)) {
        Box(Modifier.fillMaxSize().backdropSource(behind, colors.surface)) {
            AsyncImage(song?.let { largeCover(it.thumbnail) }, null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
        }
        GlassSurface(
            modifier = Modifier.align(Alignment.BottomCenter).padding(14.dp).graphicsLayer { translationY = rise.value * 90.dp.toPx() },
            cornerRadius = 22.dp,
            backdrop = behind,
        ) {
            Row(Modifier.padding(8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                ArtworkBox(song?.thumbnail.orEmpty(), 44.dp, 14.dp)
                Column(Modifier.weight(1f)) {
                    Text(song?.title.orEmpty(), color = colors.textPrimary, fontSize = 14.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(song?.artist.orEmpty(), color = colors.textSecondary, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                Box(Modifier.size(40.dp).clip(CircleShape).background(colors.accent), contentAlignment = Alignment.Center) {
                    Glyph(R.drawable.ic_play, null, colors.accentInk, 15.dp)
                }
            }
        }
    }
}

/** The two players in small, with the song's own cover. */
@Composable
fun PlayerLooks(song: Track?, chosen: PlayerLook, choose: (PlayerLook) -> Unit) {
    val colors = NatkiTheme.colors
    val words = NatkiTheme.strings.screens.settings
    Column(Modifier.showsItself(words.playerStyle).padding(14.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(words.playerStyle, color = colors.textPrimary, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        Row(Modifier.fillMaxWidth().selectableGroup(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            PlayerLook.entries.forEach { look ->
                val isChosen = look == chosen
                val lit by animateColorAsState(if (isChosen) colors.accent else colors.borderSubtle, label = "playerLook")
                val press = rememberPress(0.97f)
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .then(press.modifier)
                        .selectable(isChosen, press.source, indication = null, role = Role.RadioButton) { choose(look) },
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    SmallPlayer(song, look, Modifier.size(SMALL_PLAYER, SMALL_PLAYER * 1.7f).clip(SMALL_SHAPE).border(if (isChosen) 2.dp else 1.dp, lit, SMALL_SHAPE))
                    Text(
                        text = if (look == PlayerLook.SQUARE) words.playerSquare else words.playerEdge,
                        color = if (isChosen) colors.textPrimary else colors.textSecondary,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }
        }
    }
}

private val SMALL_PLAYER = 96.dp
private val SMALL_SHAPE = RoundedCornerShape(16.dp)

@Composable
private fun SmallPlayer(song: Track?, look: PlayerLook, modifier: Modifier) {
    val colors = NatkiTheme.colors
    val url = song?.thumbnail.orEmpty()
    Box(modifier.background(colors.canvas).clearAndSetSemantics {}) {
        SoftCover(url, Modifier.fillMaxSize(), strength = 0.55f)
        if (look == PlayerLook.EDGE) {
            val cover = Modifier.align(Alignment.TopCenter).wrapContentSize(Alignment.TopCenter, unbounded = true)
            Box(cover.meltsAway(isBeside = false, share = { 1f })) { ArtworkBox(url, SMALL_PLAYER * EDGE_COVER, 0.dp) }
        } else {
            Box(Modifier.padding(start = 10.dp, top = 20.dp)) { ArtworkBox(url, SMALL_PLAYER - 20.dp, 6.dp) }
        }
        Column(Modifier.align(Alignment.BottomCenter).padding(10.dp), Arrangement.spacedBy(6.dp), Alignment.CenterHorizontally) {
            Box(Modifier.fillMaxWidth().height(3.dp).clip(CircleShape).background(colors.textPrimary.copy(alpha = 0.35f)))
            Box(Modifier.size(16.dp).clip(CircleShape).background(colors.textPrimary))
        }
    }
}

private const val COVERS = 5

/** Home in small, with the covers that are on it: the banner, one's own music, and what is suggested. */
@Composable
fun HomePicture(state: NatkiUiState) {
    val colors = NatkiTheme.colors
    val calm = NatkiTheme.reduceMotion
    val own = remember(state.recentSongs, state.likedSongs) {
        (state.recentSongs + state.likedSongs).map { it.thumbnail }.filter { it.isNotBlank() }.distinct().take(COVERS)
    }
    val suggested = remember(state.homeSections) {
        state.homeSections.asSequence().flatMap { it.items }.map { if (it is HomeItem.Song) it.track.thumbnail else (it as HomeItem.Collection).thumbnail }
            .filter { it.isNotBlank() }.distinct().take(COVERS).toList()
    }
    Column {
        Box(Modifier.fillMaxWidth().height(76.dp)) {
            SoftCover(own.firstOrNull() ?: suggested.firstOrNull().orEmpty(), Modifier.fillMaxSize(), strength = 0.7f)
            Row(Modifier.align(Alignment.BottomEnd).padding(14.dp), horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                repeat(3) {
                    val wide by animateFloatAsState(if (it == 0 && state.bannerTurns) 20f else 6f, if (calm) snap() else NatkiMotion.open(), label = "settingDot")
                    Box(Modifier.size(wide.dp, 6.dp).clip(CircleShape).background(colors.textPrimary.copy(alpha = if (it == 0) 0.95f else 0.4f)))
                }
            }
        }
        Column(Modifier.padding(horizontal = 14.dp).padding(bottom = 14.dp, top = 10.dp)) {
            CoverStrip(own)
            AnimatedVisibility(
                visible = !state.homeZenMode,
                enter = if (calm) EnterTransition.None else fadeIn() + expandVertically(NatkiMotion.open()),
                exit = if (calm) ExitTransition.None else fadeOut() + shrinkVertically(NatkiMotion.close()),
            ) { CoverStrip(suggested, Modifier.padding(top = 8.dp)) }
        }
    }
}

@Composable
private fun CoverStrip(covers: List<String>, modifier: Modifier = Modifier) {
    Row(modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        repeat(COVERS) { ArtworkBox(covers.getOrNull(it).orEmpty(), 54.dp, 12.dp) }
    }
}
