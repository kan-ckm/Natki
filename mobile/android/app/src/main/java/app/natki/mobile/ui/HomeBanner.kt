package app.natki.mobile.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationState
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateTo
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.ScrollScope
import androidx.compose.foundation.gestures.TargetedFlingBehavior
import androidx.compose.foundation.interaction.DragInteraction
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
import androidx.compose.runtime.FloatState
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableFloatState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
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
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.HomeSection
import app.natki.mobile.core.Track
import app.natki.mobile.core.artistKey
import app.natki.mobile.core.artistNames
import app.natki.mobile.i18n.ScreenStrings
import app.natki.mobile.ui.components.SoftCover
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import app.natki.mobile.ui.theme.largeCover
import coil.compose.AsyncImage
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.roundToInt
import kotlin.math.sign
import kotlin.math.sqrt
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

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
    shown: (Track) -> Track = { it },
): List<BannerCard> = buildList {
    val taken = HashSet<String>()
    val artists = HashSet<String>()
    resume.firstOrNull()?.let(shown)?.let { song ->
        taken += song.id
        add(BannerCard("resume", BannerKind.RESUME, words.continueListening, listOf(greeting(words, hour), name).filter { it.isNotBlank() }.joinToString(), "${song.title} · ${song.artist}", song.thumbnail, resume))
    }
    if (pool.size >= 4) add(BannerCard("random", BannerKind.RANDOM, words.quickMix, words.randomPlays, ""))
    for (shelf in shelves) {
        if (size >= MOST_CARDS) break
        val songs = shelf.items.filterIsInstance<HomeItem.Song>().map { it.track }
        // One card per artist, or someone with a favourite would see only them
        val at = songs.indexOfFirst { it.thumbnail.isNotBlank() && it.id !in taken && it.artistNames().firstOrNull()?.let(::artistKey) !in artists }
        if (at >= 0) {
            val song = shown(songs[at])
            taken += song.id
            songs[at].artistNames().firstOrNull()?.let { artists += artistKey(it) }
            add(BannerCard("song-${song.id}", BannerKind.PICK, words.shelfTitle(shelf), song.title, song.artist, song.thumbnail, songs, at))
            continue
        }
        val album = shelf.items.filterIsInstance<HomeItem.Collection>().firstOrNull { it.thumbnail.isNotBlank() && it.id !in taken } ?: continue
        taken += album.id
        add(BannerCard(album.key, BannerKind.PICK, words.shelfTitle(shelf), album.title, album.subtitle, album.thumbnail, collection = album))
    }
}

private fun greeting(words: ScreenStrings, hour: Int): String = when (hour) {
    in 5..11 -> words.goodMorning
    in 12..17 -> words.goodAfternoon
    in 18..22 -> words.goodEvening
    else -> words.lateNight
}

@Composable
fun HomeBanner(cards: List<BannerCard>, pool: List<Track>, listening: Listening, turns: Boolean, height: Dp, actions: HomeActions) {
    val canvas = NatkiTheme.colors.canvas
    val pager = rememberPagerState { cards.size }
    val dice = remember { Dice() }
    LaunchedEffect(pool) { dice.fill(pool) }
    val flicks = remember(pager) { EveryFlickCounts(pager) }
    val waited = remember { mutableFloatStateOf(NOT_WAITING) }
    TurnPages(pager, cards, paused = !turns || listening.isCovered || dice.isRolling, waited, onGrabbed = flicks::grabbed)
    BoxWithConstraints(modifier = Modifier.fillMaxWidth().height(height)) {
        val wide = maxWidth > 600.dp
        cards.forEachIndexed { index, card ->
            // The pictures stay in place and melt into each other, only the words move with the finger
            if (abs(index - pager.currentPage) <= 1) {
                key(card.id) {
                    val cover = if (card.kind == BannerKind.RANDOM) dice.song?.shown()?.thumbnail.orEmpty() else card.cover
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
        HorizontalPager(
            state = pager,
            key = { cards.getOrNull(it)?.id ?: it },
            flingBehavior = flicks,
            modifier = Modifier.fillMaxSize(),
        ) { page ->
            val card = cards.getOrNull(page) ?: return@HorizontalPager
            Box(modifier = Modifier.fillMaxSize().padding(horizontal = TEXT_EDGE)) {
                if (card.kind == BannerKind.RANDOM) Reel(dice, Modifier.align(Alignment.BottomEnd).padding(bottom = 62.dp))
                CardWords(card, dice, pool, listening, actions, Modifier.align(Alignment.BottomStart))
            }
        }
        if (cards.size > 1) Dots(pager, cards.size, waited, Modifier.align(Alignment.BottomEnd).padding(end = TEXT_EDGE, bottom = 21.dp))
    }
}

/**
 * The page a swipe let go at [position] goes to. [heading] is where the last one was still going when this one caught it.
 * A swipe always goes one page on from there, or the second of two quick ones would only finish the turn of the first.
 */
fun pageAfterSwipe(position: Float, direction: Int, heading: Int?, lastPage: Int): Int = when {
    direction > 0 -> maxOf(floor(position).toInt(), heading ?: 0) + 1
    direction < 0 -> minOf(ceil(position).toInt(), heading ?: lastPage) - 1
    else -> heading ?: position.roundToInt()
}.coerceIn(0, lastPage)

/**
 * Which way a finger sent the page, 0 when it only held it. Speeds and distances are in pages. A very quick flick is
 * often over in so few touches that Android calls its speed nothing, how far it came still tells. Less will do while the
 * page is [moving] already, nobody only nudges it then.
 */
fun swipeDirection(speed: Float, moved: Float, moving: Boolean): Int = when {
    abs(speed) > 0.35f -> speed.sign.toInt()
    abs(moved) > (if (moving) 0.05f else 0.1f) -> moved.sign.toInt()
    else -> 0
}

private const val TURN_STIFFNESS = 460f

private class EveryFlickCounts(private val pager: PagerState) : TargetedFlingBehavior {
    private val position get() = pager.currentPage + pager.currentPageOffsetFraction
    private var heading: Int? = null
    private var grabbedAt = 0f

    fun grabbed() {
        grabbedAt = position
    }

    override suspend fun ScrollScope.performFling(initialVelocity: Float, onRemainingDistanceUpdated: (Float) -> Unit): Float {
        val width = pager.layoutInfo.run { pageSize + pageSpacing }.toFloat()
        if (width <= 0f || pager.pageCount == 0) return initialVelocity
        val from = position
        val direction = swipeDirection(initialVelocity / width, from - grabbedAt, moving = heading != null)
        val target = pageAfterSwipe(from, direction, heading, pager.pageCount - 1)
        heading = target
        val distance = (target - from) * width
        // Any faster and it would shoot past the page and come back
        val most = abs(distance) * sqrt(TURN_STIFFNESS)
        var gone = 0f
        AnimationState(0f, initialVelocity.coerceIn(-most, most)).animateTo(distance, spring(stiffness = TURN_STIFFNESS, visibilityThreshold = 0.5f)) {
            scrollBy(value - gone)
            gone = value
            onRemainingDistanceUpdated(distance - gone)
        }
        // Only when nothing caught it on the way
        heading = null
        return 0f
    }
}

private const val NOT_WAITING = -1f

/** As fine as the dot can show it. Following every frame would keep the screen busy for nothing. */
private const val WAIT_STEPS = 70

/** Turns to the next page now and then, until someone takes it into their own hands. [waited] goes from 0 to 1 until it does. */
@Composable
private fun TurnPages(pager: PagerState, cards: List<BannerCard>, paused: Boolean, waited: MutableFloatState, onGrabbed: () -> Unit) {
    val calm = NatkiTheme.reduceMotion
    var taken by remember { mutableStateOf(false) }
    // Heard directly: a quick flick is over before the next frame, and a state read by the page would never show it
    LaunchedEffect(pager) {
        pager.interactionSource.interactions.collect {
            if (it is DragInteraction.Start) {
                taken = true
                onGrabbed()
            }
        }
    }
    LaunchedEffect(pager.settledPage, cards.size, paused, taken, calm) {
        // Covered in the middle of its own turn it would be found again standing between two pages. What a finger set
        // going comes to rest by itself, and straightening it here would stop it dead
        if (!taken && pager.currentPageOffsetFraction != 0f) pager.scrollToPage(pager.currentPage)
        if (calm || paused || taken || cards.size < 2) return@LaunchedEffect
        val wait = if (cards.getOrNull(pager.settledPage)?.kind == BannerKind.RANDOM) 11_000L else 7_000L
        try {
            repeat(WAIT_STEPS) { step ->
                // No frame comes while the app is out of sight, so it doesn't count on there
                withFrameNanos { waited.floatValue = step / WAIT_STEPS.toFloat() }
                delay(wait / WAIT_STEPS)
            }
        } finally {
            waited.floatValue = NOT_WAITING
        }
        pager.animateScrollToPage((pager.settledPage + 1) % cards.size, animationSpec = tween(520, easing = NatkiMotion.IosEasing))
    }
}

@Composable
private fun BannerArt(cover: String, soft: Boolean, wide: Boolean, shown: () -> Float) {
    // Each picture fades by itself, a whole layer of them would be drawn aside first
    val fade = Modifier.graphicsLayer {
        alpha = shown().coerceIn(0f, 1f)
        compositingStrategy = CompositingStrategy.ModulateAlpha
    }
    if (soft) return SoftCover(cover, Modifier.fillMaxSize().then(fade), strength = 0.5f)
    // Cut out at its left edge, and not painted over with black there: that would hide the picture next to it
    val beside = Modifier
        .graphicsLayer {
            alpha = shown().coerceIn(0f, 1f)
            compositingStrategy = CompositingStrategy.Offscreen
        }
        .drawWithCache {
            val edge = Brush.horizontalGradient(0f to Color.Transparent, 0.5f to Color.Black)
            onDrawWithContent {
                drawContent()
                drawRect(edge, blendMode = BlendMode.DstIn)
            }
        }
    Box(modifier = Modifier.fillMaxSize()) {
        AsyncImage(
            model = largeCover(cover),
            contentDescription = null,
            contentScale = ContentScale.Crop,
            // From the top, or a portrait loses its head
            alignment = Alignment.TopCenter,
            modifier = if (wide) Modifier.align(Alignment.CenterEnd).fillMaxHeight().width(420.dp).then(beside) else Modifier.fillMaxSize().then(fade),
        )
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
    val wonShown = won?.shown()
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
            text = wonShown?.title ?: card.title,
            style = NatkiTypography.display(28f, colors.textPrimary),
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        val detail = wonShown?.artist ?: card.detail
        if (detail.isNotBlank()) {
            Text(detail, color = colors.textPrimary.copy(alpha = 0.72f), fontSize = 13.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Row(modifier = Modifier.padding(top = 4.dp), horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            val album = card.collection
            when {
                card.kind == BannerKind.RANDOM -> HeroPill(
                    label = if (dice.isRolling) words.rolling else words.roll,
                    icon = R.drawable.ic_shuffle,
                    onClick = {
                        scope.launch {
                            dice.roll(pool, calm) { haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove) }?.let { first ->
                                actions.playQueue(listOf(first) + (pool - first).shuffled().take(49), 0)
                            }
                        }
                    },
                    enabled = !dice.isRolling,
                )
                album != null -> HeroPill(
                    label = words.view,
                    icon = if (album.kind == CollectionKind.YT_ALBUM) R.drawable.ic_album else R.drawable.ic_playlist_play,
                    onClick = { actions.open.collection(album) },
                )
                song != null -> {
                    HeroPill(
                        label = if (isPlaying) strings.pause else strings.play,
                        icon = if (isPlaying) R.drawable.ic_pause else R.drawable.ic_play,
                        onClick = { if (listening.song?.id == song.id) actions.togglePlay() else actions.playQueue(card.songs, card.at) },
                    )
                    CircleAction(
                        icon = R.drawable.ic_more,
                        label = strings.moreOptions,
                        onClick = { openMenu(SongMenu(song)) },
                    )
                }
            }
        }
    }
}

/** The dot of the page in sight fills up until the next one comes. */
@Composable
private fun Dots(pager: PagerState, count: Int, waited: FloatState, modifier: Modifier) {
    val colors = NatkiTheme.colors
    val ms = if (NatkiTheme.reduceMotion) 0 else NatkiMotion.TOGGLE_MS
    val isWaiting by remember { derivedStateOf { waited.floatValue >= 0f } }
    Row(modifier = modifier, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        repeat(count) { index ->
            val here = index == pager.targetPage
            val fills = here && isWaiting
            val width by animateDpAsState(if (fills) 24.dp else if (here) 18.dp else 6.dp, tween(ms, easing = NatkiMotion.IosEasing), label = "dot")
            Box(
                Modifier.size(width, 6.dp).clip(CircleShape).background(colors.textPrimary.copy(alpha = if (here && !fills) 0.92f else 0.32f)).drawBehind {
                    if (fills) drawRoundRect(colors.textPrimary, size = Size(size.width * waited.floatValue.coerceAtLeast(0f), size.height), cornerRadius = CornerRadius(size.height / 2f))
                },
            )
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
            ) { ArtworkBox(url = song.shown().thumbnail, size = 100.dp, cornerRadius = 12.dp) }
        }
    }
}
