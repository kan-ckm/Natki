package app.natki.mobile.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.HomeSection
import app.natki.mobile.core.Track
import app.natki.mobile.i18n.ScreenStrings
import app.natki.mobile.ui.components.SoftCover
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import app.natki.mobile.ui.theme.largeCover
import coil.compose.AsyncImage
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.roundToInt

enum class BannerKind { RESUME, RANDOM, PICK }

/** One page of the banner: something to go on with, a throw of the dice, or a pick from a shelf further down. */
data class BannerCard(
    val id: String,
    val kind: BannerKind,
    val eyebrow: String,
    val title: String,
    val detail: String,
    val cover: String = "",
    val songs: List<Track> = emptyList(),
    val at: Int = 0,
    val collection: HomeItem.Collection? = null,
) {
    val song: Track? get() = songs.getOrNull(at)
}

private const val MOST_CARDS = 6
private const val REEL_COVERS = 8

/** The same cards in the same order as build_cards in native/src/pages/hero.rs, as far as the phone knows about them. */
fun bannerCards(
    words: ScreenStrings,
    hour: Int,
    resume: List<Track>,
    pool: List<Track>,
    shelves: List<HomeSection>,
    name: String = "",
): List<BannerCard> = buildList {
    val shown = HashSet<String>()
    resume.firstOrNull()?.let { song ->
        shown += song.id
        add(BannerCard("resume", BannerKind.RESUME, words.continueListening, listOf(greeting(words, hour), name).filter { it.isNotBlank() }.joinToString(), "${song.title} · ${song.artist}", song.thumbnail, resume))
    }
    if (pool.size >= 4) add(BannerCard("random", BannerKind.RANDOM, words.quickMix, words.randomPlays, ""))
    for (shelf in shelves) {
        if (size >= MOST_CARDS) break
        val songs = shelf.items.filterIsInstance<HomeItem.Song>().map { it.track }
        val at = songs.indexOfFirst { it.thumbnail.isNotBlank() && it.id !in shown }
        if (at >= 0) {
            val song = songs[at]
            shown += song.id
            add(BannerCard("song-${song.id}", BannerKind.PICK, shelf.title, song.title, song.artist, song.thumbnail, songs, at))
            continue
        }
        val album = shelf.items.filterIsInstance<HomeItem.Collection>().firstOrNull { it.thumbnail.isNotBlank() && it.id !in shown } ?: continue
        shown += album.id
        add(BannerCard(album.key, BannerKind.PICK, shelf.title, album.title, album.subtitle, album.thumbnail, collection = album))
    }
}

private fun greeting(words: ScreenStrings, hour: Int): String = when (hour) {
    in 5..11 -> words.goodMorning
    in 12..17 -> words.goodAfternoon
    in 18..22 -> words.goodEvening
    else -> words.lateNight
}

@Composable
fun HomeBanner(cards: List<BannerCard>, pool: List<Track>, listening: Listening, height: Dp, actions: HomeActions) {
    val canvas = NatkiTheme.colors.canvas
    val pager = rememberPagerState { cards.size }
    val dice = remember { Dice() }
    LaunchedEffect(pool) { dice.fill(pool) }
    TurnPages(pager, cards, paused = listening.isCovered || dice.isRolling)
    BoxWithConstraints(modifier = Modifier.fillMaxWidth().height(height)) {
        val wide = maxWidth > 600.dp
        cards.forEachIndexed { index, card ->
            // The pictures stay in place and melt into each other, only the words move with the finger
            if (abs(index - pager.currentPage) <= 1) {
                key(card.id) {
                    val cover = if (card.kind == BannerKind.RANDOM) dice.song?.thumbnail.orEmpty() else card.cover
                    BannerArt(cover, card.kind == BannerKind.RANDOM, wide) { 1f - abs(pager.currentPage - index + pager.currentPageOffsetFraction) }
                }
            }
        }
        // Dark enough under the words on a white cover too, and gone into the page at the bottom
        Box(
            Modifier.fillMaxSize().background(
                Brush.verticalGradient(
                    0f to canvas.copy(alpha = 0.72f),
                    0.22f to canvas.copy(alpha = 0.42f),
                    0.36f to canvas.copy(alpha = 0.06f),
                    0.46f to canvas.copy(alpha = 0.22f),
                    0.68f to canvas.copy(alpha = 0.78f),
                    1f to canvas,
                ),
            ),
        )
        HorizontalPager(state = pager, key = { cards.getOrNull(it)?.id ?: it }, modifier = Modifier.fillMaxSize()) { page ->
            val card = cards.getOrNull(page) ?: return@HorizontalPager
            Box(modifier = Modifier.fillMaxSize().padding(horizontal = TEXT_EDGE)) {
                if (card.kind == BannerKind.RANDOM) Reel(dice, Modifier.align(Alignment.BottomEnd).padding(bottom = 62.dp))
                CardWords(card, dice, pool, listening, actions, Modifier.align(Alignment.BottomStart))
            }
        }
        if (cards.size > 1) Dots(pager, cards.size, Modifier.align(Alignment.BottomEnd).padding(end = TEXT_EDGE, bottom = 21.dp))
    }
}

/** Turns to the next page now and then, until someone takes it into their own hands. */
@Composable
private fun TurnPages(pager: PagerState, cards: List<BannerCard>, paused: Boolean) {
    val calm = NatkiTheme.reduceMotion
    val dragged by pager.interactionSource.collectIsDraggedAsState()
    var taken by remember { mutableStateOf(false) }
    if (dragged) taken = true
    LaunchedEffect(pager.settledPage, cards.size, paused, taken, calm) {
        // Covered in the middle of a turn it would be found again standing between two pages
        if (!dragged && pager.currentPageOffsetFraction != 0f) pager.scrollToPage(pager.currentPage)
        if (calm || paused || taken || cards.size < 2) return@LaunchedEffect
        delay(if (cards.getOrNull(pager.settledPage)?.kind == BannerKind.RANDOM) 11_000L else 7_000L)
        pager.animateScrollToPage((pager.settledPage + 1) % cards.size, animationSpec = tween(620, easing = NatkiMotion.IosEasing))
    }
}

@Composable
private fun BannerArt(cover: String, soft: Boolean, wide: Boolean, shown: () -> Float) {
    val canvas = NatkiTheme.colors.canvas
    // Each picture fades by itself, a whole layer of them would be drawn aside first
    val fade = Modifier.graphicsLayer {
        alpha = shown().coerceIn(0f, 1f)
        compositingStrategy = CompositingStrategy.ModulateAlpha
    }
    if (soft) return SoftCover(cover, Modifier.fillMaxSize().then(fade), strength = 0.5f)
    Box(modifier = Modifier.fillMaxSize()) {
        Box(modifier = if (wide) Modifier.align(Alignment.CenterEnd).fillMaxHeight().width(420.dp) else Modifier.fillMaxSize()) {
            AsyncImage(
                model = largeCover(cover),
                contentDescription = null,
                contentScale = ContentScale.Crop,
                // From the top, or a portrait loses its head
                alignment = Alignment.TopCenter,
                modifier = Modifier.fillMaxSize().then(fade),
            )
            if (wide) Box(Modifier.fillMaxSize().background(Brush.horizontalGradient(0f to canvas, 0.5f to canvas.copy(alpha = 0f))))
        }
    }
}

@Composable
private fun CardWords(card: BannerCard, dice: Dice, pool: List<Track>, listening: Listening, actions: HomeActions, modifier: Modifier) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val words = strings.screens
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val calm = NatkiTheme.reduceMotion
    val openMenu = LocalSongRows.current.openMenu
    val won = dice.won.takeIf { card.kind == BannerKind.RANDOM }
    val song = won ?: card.song
    val isPlaying = song != null && listening.isPlaying && listening.song?.id == song.id
    Column(
        // Beside the reel the words keep to their half
        modifier = modifier.fillMaxWidth(if (card.kind == BannerKind.RANDOM) 0.56f else 1f).padding(bottom = 10.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(
            text = if (isPlaying) words.nowPlaying else if (won != null) words.youGot else card.eyebrow,
            color = colors.textPrimary.copy(alpha = 0.78f),
            fontSize = 13.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            text = won?.title ?: card.title,
            style = NatkiTypography.display(28f, colors.textPrimary),
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        val detail = won?.artist ?: card.detail
        if (detail.isNotBlank()) {
            Text(detail, color = colors.textPrimary.copy(alpha = 0.72f), fontSize = 13.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Row(modifier = Modifier.padding(top = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            val album = card.collection
            when {
                card.kind == BannerKind.RANDOM -> NatkiPill(
                    onClick = {
                        scope.launch {
                            dice.roll(pool, calm) { haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove) }?.let { first ->
                                actions.playQueue(listOf(first) + (pool - first).shuffled().take(49), 0)
                            }
                        }
                    },
                    label = if (dice.isRolling) words.rolling else words.roll,
                    icon = R.drawable.ic_shuffle,
                    tone = PillTone.MAIN,
                    enabled = !dice.isRolling,
                )
                album != null -> NatkiPill(
                    onClick = { actions.openCollection(album.id, album.kind, album.title, album.thumbnail) },
                    label = words.view,
                    tone = PillTone.MAIN,
                )
                song != null -> {
                    NatkiPill(
                        onClick = { if (listening.song?.id == song.id) actions.togglePlay() else actions.playQueue(card.songs, card.at) },
                        label = if (isPlaying) strings.pause else strings.play,
                        icon = if (isPlaying) R.drawable.ic_pause else R.drawable.ic_play,
                        tone = PillTone.MAIN,
                    )
                    NatkiPill(onClick = { openMenu(SongMenu(song)) }, icon = R.drawable.ic_more, iconLabel = strings.moreOptions)
                }
            }
        }
    }
}

@Composable
private fun Dots(pager: PagerState, count: Int, modifier: Modifier) {
    val colors = NatkiTheme.colors
    val ms = if (NatkiTheme.reduceMotion) 0 else 300
    Row(modifier = modifier, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        repeat(count) { index ->
            val here = index == pager.targetPage
            val width by animateDpAsState(if (here) 18.dp else 6.dp, tween(ms, easing = NatkiMotion.IosEasing), label = "dot")
            Box(Modifier.size(width, 6.dp).clip(CircleShape).background(colors.textPrimary.copy(alpha = if (here) 0.92f else 0.32f)))
        }
    }
}

/** A handful of covers on a wheel and the one it stopped at. */
@Stable
private class Dice {
    val covers = mutableStateListOf<Track>()
    val wheel = Animatable(0f)
    var isRolling by mutableStateOf(false)
        private set
    var won by mutableStateOf<Track?>(null)
        private set
    val song: Track? get() = won ?: covers.firstOrNull()

    /** The library may come in after the page. Covers already on the wheel stay. */
    fun fill(pool: List<Track>) {
        if (covers.size < REEL_COVERS && !isRolling) covers += (pool - covers.toSet()).shuffled().take(REEL_COVERS - covers.size)
    }

    suspend fun roll(pool: List<Track>, calm: Boolean, tick: () -> Unit): Track? {
        if (isRolling || covers.isEmpty()) return null
        isRolling = true
        try {
            val from = wheel.value.roundToInt()
            // New songs come in on the far side, those in sight stay
            covers.indices.filter { reelDistance(it, from.toFloat(), covers.size).let(::abs) > 1f }.forEach { covers[it] = pool.random() }
            val stop = from + covers.size * 2 + (0 until covers.size).random()
            if (calm) {
                wheel.snapTo(stop.toFloat())
            } else {
                coroutineScope {
                    val ticks = launch { snapshotFlow { wheel.value.roundToInt() }.collect { tick() } }
                    wheel.animateTo(stop.toFloat(), tween(1_900, easing = CubicBezierEasing(0.12f, 0.7f, 0.1f, 1f)))
                    ticks.cancel()
                }
            }
            return covers[stop.mod(covers.size)].also { won = it }
        } finally {
            isRolling = false
        }
    }
}

/** How far a cover is from the middle of the wheel, the short way round. */
fun reelDistance(index: Int, wheel: Float, count: Int): Float {
    val away = (index - wheel).mod(count.toFloat())
    return if (away > count / 2f) away - count else away
}

@Composable
private fun Reel(dice: Dice, modifier: Modifier) {
    val colors = NatkiTheme.colors
    val shape = RoundedCornerShape(18.dp)
    Box(
        modifier = modifier
            .size(132.dp, 168.dp)
            .clip(shape)
            .background(colors.panel.copy(alpha = 0.7f))
            .border(1.dp, colors.borderSubtle, shape),
        contentAlignment = Alignment.Center,
    ) {
        dice.covers.forEachIndexed { index, song ->
            Box(
                modifier = Modifier.graphicsLayer {
                    val away = reelDistance(index, dice.wheel.value, dice.covers.size)
                    val near = abs(away).coerceAtMost(1f)
                    translationY = away * 106.dp.toPx()
                    scaleX = 1f - 0.16f * near
                    scaleY = scaleX
                    alpha = if (abs(away) > 1.6f) 0f else 1f - 0.5f * near
                },
            ) { ArtworkBox(url = song.thumbnail, size = 100.dp, cornerRadius = 12.dp) }
        }
    }
}
