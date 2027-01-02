package app.natki.mobile.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.BlurEffect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TileMode
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.ResolvedTextDirection
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.core.LyricLineUi
import app.natki.mobile.core.LyricWordUi
import app.natki.mobile.core.LyricsData
import app.natki.mobile.core.LyricsPrefs
import app.natki.mobile.ui.components.Backdrop
import app.natki.mobile.ui.components.backdropSource
import app.natki.mobile.ui.components.canBlur
import app.natki.mobile.ui.components.fadeEdges
import app.natki.mobile.ui.components.rememberBackdrop
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.sin
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private const val LINE_ROOM = 1.3f
private const val LOOK_MS = 480
private const val FOLLOW_MS = 660
private const val BLUR_MS = 290
private val FollowEasing = CubicBezierEasing(0.42f, 0f, 0.16f, 1f)
private const val HANDS_OFF_MS = 6_000L

/** What is sung stands out, what comes next is easier to read than what is over. */
private const val NEXT_ALPHA = 0.48f
private const val PAST_ALPHA = 0.34f
private const val RESTING_ALPHA = 0.42f
private const val READING_ALPHA = 0.66f
private const val UNSUNG_ALPHA = 0.58f

/** The voices behind the lead and the reading of a line stand under it, smaller and quieter. */
private const val BACKING_SIZE = 0.7f
private const val BACKING_ALPHA = 0.82f
private const val READING_LINE_SIZE = 0.58f
private const val READING_LINE_ALPHA = 0.72f

/** The lines beside the sung one are smaller by being drawn so. Another font size would wrap them anew and make the page jump. */
private const val RESTING_SCALE = 0.94f

/** Out of focus beside the sung line, more so further away. Older phones can't, and show them sharp. */
private val NEAR_BLUR = 1.3.dp
private val FAR_BLUR = 2.9.dp

/** Brings a row to a bit above the middle, with what was just sung still over it. */
private suspend fun LazyListState.showRow(index: Int, animate: Boolean) {
    val wanted = (layoutInfo.viewportSize.height * 0.3f).toInt()
    val here = layoutInfo.visibleItemsInfo.firstOrNull { it.index == index }
    when {
        !animate -> scrollToItem(index, -wanted)
        here == null -> animateScrollToItem(index, -wanted)
        else -> animateScrollBy((here.offset - wanted).toFloat(), tween(FOLLOW_MS, easing = FollowEasing))
    }
}

/** Where the song is, from frame to frame while [runs] and as the player tells it otherwise. */
@Composable
private fun rememberPlace(runs: Boolean): () -> Long {
    val told = LocalSongClock.current
    val place = remember { mutableLongStateOf(told()) }
    val speed by rememberUpdatedState(LocalSongSpeed.current)
    LaunchedEffect(runs, told) {
        if (!runs) {
            snapshotFlow { told() }.collect { place.longValue = it }
        } else {
            val smooth = SmoothPlace(place.longValue.toDouble())
            var last = withFrameNanos { it }
            while (true) {
                withFrameNanos { now ->
                    place.longValue = smooth.step(told(), (now - last) / 1_000_000.0 * speed)
                    last = now
                }
            }
        }
    }
    return remember { { place.longValue } }
}

@Composable
fun SungLyrics(lyrics: LyricsData, prefs: LyricsPrefs, isPlaying: Boolean, onSeek: (Long) -> Unit) {
    val calm = NatkiTheme.reduceMotion
    val size = prefs.size.sp.sp
    val scope = rememberCoroutineScope()
    val rows = remember(lyrics) { lyricRows(lyrics) }
    val hasWords = remember(lyrics) { lyrics.lines.any { it.words.isNotEmpty() } }
    var inPause by remember(lyrics) { mutableStateOf(false) }
    val songPlace = rememberPlace(runs = isPlaying && !calm && lyrics.isSynced && (hasWords || inPause))
    val place = remember(lyrics.offsetMs) { { (songPlace() + lyrics.offsetMs).coerceAtLeast(0L) } }
    // The page only has to look again when the song reaches another row
    val active by remember(rows, place) { derivedStateOf { if (lyrics.isSynced) rowAt(rows, place()) else -1 } }
    LaunchedEffect(rows, active) { inPause = rows.getOrNull(active) is LyricRow.Pause }

    val list = rememberLazyListState()
    var inHand by remember { mutableStateOf(false) }
    // Only a finger counts, following the song scrolls the list as well
    val isDragged by list.interactionSource.collectIsDraggedAsState()
    LaunchedEffect(isDragged) {
        if (isDragged) {
            inHand = true
        } else if (inHand) {
            delay(HANDS_OFF_MS)
            inHand = false
        }
    }
    LaunchedEffect(active, inHand) { if (active >= 0 && !inHand) list.showRow(active, animate = !calm) }

    val behind = rememberBackdrop()
    Box(Modifier.fillMaxSize()) {
        LazyColumn(
            state = list,
            modifier = Modifier.fillMaxSize().backdropSource(behind, Color.Transparent) { inHand }.fadeEdges(36.dp),
            contentPadding = PaddingValues(vertical = 36.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            itemsIndexed(rows) { index, row ->
                when (row) {
                    is LyricRow.Pause -> PauseDots(row, isActive = index == active, size, place)
                    is LyricRow.Line -> {
                        val alpha = when {
                            !lyrics.isSynced -> 0.9f
                            index == active -> 1f
                            inHand -> READING_ALPHA
                            index < active -> PAST_ALPHA
                            index == active + 1 -> NEXT_ALPHA
                            else -> RESTING_ALPHA
                        }
                        // Whoever looks for a line has to be able to read them all
                        val blur = when {
                            !canBlur || !prefs.softLines || calm || !lyrics.isSynced || inHand || index == active -> 0.dp
                            abs(index - active) == 1 -> NEAR_BLUR
                            else -> FAR_BLUR
                        }
                        SungLine(
                            line = row.line,
                            isActive = index == active,
                            alpha = alpha,
                            blur = blur,
                            size = size,
                            withReading = prefs.readings,
                            place = place,
                            modifier = Modifier.fillMaxWidth().clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                enabled = lyrics.isSynced,
                            ) {
                                inHand = false
                                onSeek((row.line.timeMs - lyrics.offsetMs).coerceAtLeast(0L))
                            },
                        )
                    }
                }
            }
        }
        BackToLine(isShown = inHand && active >= 0, behind) {
            inHand = false
            scope.launch { list.showRow(active, animate = !calm) }
        }
    }
}

/** Three lines the way [prefs] have them, for the page where they are chosen. */
@Composable
fun LyricsPicture(prefs: LyricsPrefs, modifier: Modifier = Modifier) {
    val words = NatkiTheme.strings.screens.settings
    val calm = NatkiTheme.reduceMotion
    Column(modifier.padding(horizontal = 18.dp, vertical = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        listOf(words.sampleBefore, words.sampleNow, words.sampleNext).forEachIndexed { index, text ->
            SungLine(
                line = remember(text) { LyricLineUi(0L, text) },
                isActive = index == 1,
                alpha = if (index == 0) PAST_ALPHA else if (index == 1) 1f else NEXT_ALPHA,
                blur = if (index == 1 || !canBlur || calm || !prefs.softLines) 0.dp else FAR_BLUR,
                size = prefs.size.sp.sp,
                withReading = prefs.readings,
                place = { 0L },
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

@Composable
private fun BoxScope.BackToLine(isShown: Boolean, behind: Backdrop?, onClick: () -> Unit) {
    val calm = NatkiTheme.reduceMotion
    AnimatedVisibility(
        visible = isShown,
        enter = if (calm) EnterTransition.None else fadeIn() + scaleIn(NatkiMotion.makeRoom(), 0.7f),
        exit = if (calm) ExitTransition.None else fadeOut() + scaleOut(NatkiMotion.giveBackRoom(), 0.7f),
        modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 8.dp),
    ) {
        GlassSurface(cornerRadius = 18.dp, backdrop = behind) {
            Text(
                text = NatkiTheme.strings.jumpToCurrentLine,
                color = NatkiTheme.colors.textPrimary,
                fontSize = 12.sp,
                fontWeight = FontWeight.Medium,
                modifier = Modifier.clickable(onClick = onClick).padding(horizontal = 14.dp, vertical = 8.dp),
            )
        }
    }
}

@Composable
private fun SungLine(line: LyricLineUi, isActive: Boolean, alpha: Float, blur: Dp, size: TextUnit, withReading: Boolean, place: () -> Long, modifier: Modifier) {
    val calm = NatkiTheme.reduceMotion
    val look = tween<Float>(if (calm) 0 else LOOK_MS, easing = FastOutSlowInEasing)
    val shownAlpha by animateFloatAsState(alpha, look, label = "lineAlpha")
    val scale by animateFloatAsState(if (isActive) 1f else RESTING_SCALE, look, label = "lineScale")
    // Lets go slowly, a word still moving when its line is over comes to rest instead of dropping
    val wave = animateFloatAsState(if (isActive) 1f else 0f, look, label = "lineWave")
    val softness by animateDpAsState(blur, tween(if (calm) 0 else BLUR_MS, easing = FastOutSlowInEasing), label = "lineBlur")
    val color = NatkiTheme.colors.textPrimary
    Column(
        modifier = modifier.graphicsLayer {
            this.alpha = shownAlpha
            scaleX = scale
            scaleY = scale
            transformOrigin = TransformOrigin(0f, 0.5f)
            renderEffect = softness.toPx().takeIf { it > 0.2f }?.let { BlurEffect(it, it, TileMode.Decal) }
        },
    ) {
        Voice(line, size, { wave.value }, place)
        val reading = line.reading?.takeIf { withReading }
        if (reading != null) {
            Text(reading, color = color.copy(alpha = READING_LINE_ALPHA), fontSize = size * READING_LINE_SIZE, lineHeight = size * READING_LINE_SIZE * LINE_ROOM, fontWeight = FontWeight.Medium)
        }
        line.backing?.let { Voice(it, size * BACKING_SIZE, { wave.value }, place, Modifier.graphicsLayer { this.alpha = BACKING_ALPHA }) }
    }
}

/** What one voice sings. [wave] is how much of the singing shows. */
@Composable
private fun Voice(line: LyricLineUi, size: TextUnit, wave: () -> Float, place: () -> Long, modifier: Modifier = Modifier) {
    val calm = NatkiTheme.reduceMotion
    val color = NatkiTheme.colors.textPrimary
    var pieces by remember(line) { mutableStateOf<List<Piece>>(emptyList()) }
    var laid by remember(line) { mutableStateOf<TextLayoutResult?>(null) }
    Text(
        text = line.text,
        // White, whatever the cover's colours are
        color = color,
        fontSize = size,
        lineHeight = size * LINE_ROOM,
        fontWeight = FontWeight.Bold,
        onTextLayout = {
            laid = it
            pieces = if (calm || line.words.isEmpty()) emptyList() else piecesOf(line, it)
        },
        modifier = modifier
            .drawWithContent {
                val text = laid
                val share = wave()
                if (text == null || pieces.isEmpty() || share <= 0.01f) {
                    drawContent()
                } else {
                    val now = place()
                    pieces.forEach { drawPiece(text, it, now, share, color, size.toPx()) }
                }
            }
            .padding(vertical = 2.dp),
    )
}

/** The part of a word that lies on one row of the text, and the room around it that is drawn along with it. */
private class Piece(
    val word: LyricWordUi,
    val letters: String,
    val left: Float,
    val right: Float,
    val firstLetter: Int,
    val lastLetter: Int,
    val isRtl: Boolean,
    val row: Int,
    val top: Float,
    val bottom: Float,
) {
    var clipLeft = -ROOM
    var clipRight = ROOM

    companion object {
        /** Past any edge of the text. */
        const val ROOM = 100_000f
    }
}

private fun piecesOf(line: LyricLineUi, text: TextLayoutResult): List<Piece> {
    val pieces = mutableListOf<Piece>()
    val end = text.layoutInput.text.length
    line.words.forEach { word ->
        var from = word.from
        while (from < word.to && from < end) {
            val row = text.getLineForOffset(from)
            var to = from
            var left = Float.MAX_VALUE
            var right = -Float.MAX_VALUE
            while (to < word.to && to < end && text.getLineForOffset(to) == row) {
                val box = text.getBoundingBox(to)
                left = minOf(left, box.left)
                right = maxOf(right, box.right)
                to++
            }
            pieces += Piece(
                word, line.text.substring(word.from, word.to), left, right, from - word.from, to - word.from,
                text.getBidiRunDirection(from) == ResolvedTextDirection.Rtl, row, text.getLineTop(row), text.getLineBottom(row),
            )
            from = to
        }
    }
    // Whatever lies between two words, a comma or a bracket, is shared between them
    pieces.groupBy { it.row }.values.forEach { inRow ->
        inRow.sortedBy { it.left }.zipWithNext { a, b ->
            val middle = (a.right + b.left) / 2f
            a.clipRight = middle
            b.clipLeft = middle
        }
    }
    // A row without any timed word would stay empty. Then the line is better off lit as a whole
    return if (pieces.map { it.row }.distinct().size == text.lineCount) pieces else emptyList()
}

private const val SOFT_LETTERS = 0.6f
private const val DROP_EM = 0.094f
private const val HELD_ZOOM = 0.075f
private const val HELD_LIFT_EM = 0.08f

/** [share] is how much of the singing shows, none of it on a line at rest. */
private fun DrawScope.drawPiece(text: TextLayoutResult, piece: Piece, now: Long, share: Float, color: Color, size: Float) {
    val above = 2.dp.toPx()
    val word = piece.word
    val swell = heldSwell(word, piece.letters, now) * share
    val drop = DROP_EM * size * (1f - risen(word, now)) * share - HELD_LIFT_EM * size * swell
    val dim = color.copy(alpha = color.alpha * (1f - (1f - UNSUNG_ALPHA) * share))
    val at = sungShare(word, now)
    withTransform({
        translate(0f, above + drop)
        scale(1f + HELD_ZOOM * swell, 1f + HELD_ZOOM * swell, Offset((piece.left + piece.right) / 2f, (piece.top + piece.bottom) / 2f))
    }) {
        clipRect(piece.clipLeft, piece.top, piece.clipRight, piece.bottom) {
            when (at) {
                0f -> drawText(text, dim)
                1f -> drawText(text, color)
                else -> {
                    val head = -SOFT_LETTERS + at * (piece.letters.length + 2 * SOFT_LETTERS)
                    val perLetter = (piece.right - piece.left) / (piece.lastLetter - piece.firstLetter)
                    fun x(letter: Float) = (letter - piece.firstLetter) * perLetter
                    val (lit, unlit) = x(head - SOFT_LETTERS) to x(head + SOFT_LETTERS)
                    drawText(
                        text,
                        Brush.horizontalGradient(
                            colors = if (piece.isRtl) listOf(dim, color) else listOf(color, dim),
                            startX = if (piece.isRtl) piece.right - unlit else piece.left + lit,
                            endX = if (piece.isRtl) piece.right - lit else piece.left + unlit,
                        ),
                    )
                }
            }
        }
    }
}

/** Three dots that fill one after the other until the singing goes on. They keep their place at rest, so no line moves for them. */
@Composable
private fun PauseDots(pause: LyricRow.Pause, isActive: Boolean, size: TextUnit, place: () -> Long) {
    val calm = NatkiTheme.reduceMotion
    val color = NatkiTheme.colors.textPrimary
    val pops = remember { List(3) { Animatable(0f) } }
    LaunchedEffect(isActive, calm) {
        pops.forEachIndexed { k, pop ->
            launch {
                val to = if (isActive) 1f else 0f
                if (calm) return@launch pop.snapTo(to)
                if (isActive) delay(70L * k)
                pop.animateTo(to, if (isActive) spring(0.55f, 260f) else spring(1f, 260f))
            }
        }
    }
    Canvas(Modifier.fillMaxWidth().height(with(LocalDensity.current) { (size * LINE_ROOM).toDp() })) {
        val letter = size.toPx()
        val dot = letter * 0.34f
        val now = if (isActive) place() else pause.fromMs
        val share = ((now - pause.fromMs).toFloat() / (pause.toMs - pause.fromMs)).coerceIn(0f, 1f)
        pops.forEachIndexed { k, pop ->
            val fill = dotFill(k, share) * pop.value.coerceIn(0f, 1f)
            val bob = if (calm) 0f else sin(now / 2600f * 2f * PI.toFloat() + k * 0.9f) * letter * 0.06f * pop.value
            drawCircle(
                color = color.copy(alpha = 0.26f + 0.74f * fill),
                radius = dot / 2f * (0.62f + 0.38f * pop.value) * (0.82f + 0.18f * fill),
                center = Offset(dot * (0.6f + k * 1.9f), center.y + bob),
            )
        }
    }
}
