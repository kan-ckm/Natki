package app.natki.mobile.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import app.natki.mobile.core.Crossfeed
import app.natki.mobile.core.EqPrefs
import app.natki.mobile.core.LoudnessPrefs
import app.natki.mobile.core.OrbitPrefs
import app.natki.mobile.core.RoomPrefs
import app.natki.mobile.core.SongTuning
import app.natki.mobile.core.StereoPrefs
import app.natki.mobile.core.Track
import app.natki.mobile.playback.BeatMeter
import app.natki.mobile.playback.EqCurve
import app.natki.mobile.playback.SpectrumMeter
import app.natki.mobile.ui.theme.NatkiColorScheme
import app.natki.mobile.ui.theme.NatkiTheme
import coil.compose.rememberAsyncImagePainter
import coil.request.ImageRequest
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.max
import kotlin.math.pow
import kotlin.math.sin

/** The song the pictures of the Audio Lab move to. */
class LabSound(val meter: BeatMeter, val isPlaying: Boolean, val song: Track?)

/** What is heard at the moment. Read [seen] while drawing to be drawn again with every frame, and the rest along with it. */
@Stable
class LabLive {
    var seen by mutableLongStateOf(0L)
    var secs = 0f
    var beat = 0f
    var turn = 0.12f
    val bars = FloatArray(SpectrumMeter.BARS)
}

/** Follows the song while it plays, and comes to rest with it. */
@Composable
internal fun rememberLabLive(sound: LabSound?): LabLive {
    val live = remember { LabLive() }
    val follows = rememberCanFollow(sound?.isPlaying == true)
    LaunchedEffect(sound?.meter, follows) {
        val meter = sound?.meter ?: return@LaunchedEffect
        val heard = FloatArray(SpectrumMeter.BARS)
        if (follows) {
            meter.watch()
            meter.spectrum.watch()
        }
        try {
            var last = 0L
            while (follows || live.beat > 0.01f || live.bars.any { it > 0.01f }) {
                withFrameNanos { at ->
                    val secs = if (last == 0L) 0f else ((at - last) / 1e9f).coerceAtMost(0.1f)
                    last = at
                    val now = System.nanoTime() + SEEN_LATER_NS
                    if (!follows || meter.heardUs(now)?.let { meter.spectrum.at(it, heard) } != true) heard.fill(0f)
                    for (bar in heard.indices) live.bars[bar] += (heard[bar] - live.bars[bar]) * (1f - exp(-secs * if (heard[bar] > live.bars[bar]) 40f else 9f))
                    live.beat = if (follows) meter.at(now) else live.beat * exp(-secs * 9f)
                    if (follows) {
                        live.secs += secs
                        // Where it is heard, but without a jump when that isn't where it was drawn
                        meter.turnAt(now)?.let { live.turn += ((it - live.turn + 0.5f).mod(1f) - 0.5f) * (1f - exp(-secs * 12f)) }
                    }
                    live.seen = at
                }
            }
        } finally {
            if (follows) {
                meter.spectrum.unwatch()
                meter.unwatch()
            }
        }
    }
    return live
}

@Composable
private fun share(isOn: Boolean): State<Float> = glides(if (isOn) 1f else 0f)

@Composable
private fun glides(to: Float): State<Float> = animateFloatAsState(to, if (NatkiTheme.reduceMotion) snap() else spring(0.9f, 320f), label = "labPicture")

/** From deep to high: how loud the song is there, and the line that lifts or lowers it. [held] is the knob under a finger, it has to stay there. */
@Composable
fun EqPicture(eq: EqPrefs, live: LabLive?, modifier: Modifier, hasKnobs: Boolean = false, held: Int? = null) {
    val colors = NatkiTheme.colors
    val on = share(eq.isOn)
    val calm = NatkiTheme.reduceMotion
    val gains = eq.gains.mapIndexed { band, gain -> animateFloatAsState(gain, if (calm || band == held) snap() else spring(0.82f, 420f), label = "gain") }
    val lifts = remember(eq) {
        val curve = EqCurve(eq.gains)
        FloatArray(SpectrumMeter.BARS) { if (eq.isOn) curve.at(EqPrefs.hzAt((it + 0.5f) / SpectrumMeter.BARS)) / 40f else 0f }
    }
    val line = remember { Path() }
    val filled = remember { Path() }
    Canvas(modifier) {
        val ink = lerp(colors.textTertiary, colors.accent, on.value)
        val middle = size.height / 2f
        val knob = if (hasKnobs) EQ_KNOB.toPx() else 1.dp.toPx()
        val room = middle - knob * 2f
        fun y(band: Int) = middle - gains[band].value / EqPrefs.MOST * room
        if (live != null) {
            live.seen
            val step = size.width / live.bars.size
            for (bar in live.bars.indices) {
                val level = live.bars[bar]
                if (level < 0.01f) continue
                val high = (level + lifts[bar] * minOf(1f, level * 3f)).coerceIn(0f, 1f) * size.height * 0.9f
                drawRoundRect(ink, Offset(step * (bar + 0.2f), size.height - high), Size(step * 0.6f, high), CornerRadius(step * 0.3f), alpha = 0.13f + 0.07f * on.value)
            }
        }
        if (hasKnobs) drawLine(colors.borderSubtle, Offset(0f, middle), Offset(size.width, middle), 1.dp.toPx())
        // Through every knob, level at each of them and out to the sides
        line.reset()
        val step = size.width / gains.size
        line.moveTo(0f, y(0))
        for (band in gains.indices) {
            val x = step * (band + 0.5f)
            if (band == 0) line.lineTo(x, y(0)) else line.cubicTo(x - step / 2, y(band - 1), x - step / 2, y(band), x, y(band))
        }
        line.lineTo(size.width, y(gains.lastIndex))
        filled.reset()
        filled.addPath(line)
        filled.lineTo(size.width, size.height)
        filled.lineTo(0f, size.height)
        filled.close()
        drawPath(filled, Brush.verticalGradient(listOf(ink.copy(alpha = 0.24f), ink.copy(alpha = 0f))))
        drawPath(line, ink, style = Stroke((if (hasKnobs) 2.5f else 2f).dp.toPx(), cap = StrokeCap.Round))
        if (hasKnobs) {
            for (band in gains.indices) {
                val at = Offset(step * (band + 0.5f), y(band))
                if (band == held) drawCircle(ink, knob * 2f, at, alpha = 0.2f)
                drawCircle(colors.panel, knob + 2.dp.toPx(), at)
                drawCircle(ink, knob, at)
            }
        }
    }
}

internal val EQ_KNOB = 7.dp

/** The song on its way round the listener, in front of them and behind, right where it is heard. */
@Composable
fun OrbitPicture(orbit: OrbitPrefs, live: LabLive, song: Track?, modifier: Modifier) {
    val colors = NatkiTheme.colors
    val on = share(orbit.isOn)
    val depth = glides(orbit.depth)
    val context = LocalContext.current
    val cover = song?.thumbnail.orEmpty()
    val picture = rememberAsyncImagePainter(remember(cover) { ImageRequest.Builder(context).data(cover.ifEmpty { null }).size(144).build() })
    val round = remember { Path() }
    Canvas(modifier) {
        if (orbit.isOn) live.seen
        val wide = orbitReach(size) * (LEAST_ORBIT + (1f - LEAST_ORBIT) * depth.value)
        val flat = minOf(wide * 0.36f, size.height * 0.3f)
        fun place(turn: Float) = center + Offset(sin(turn * TURN) * wide, -cos(turn * TURN) * flat)
        fun near(turn: Float) = 0.5f - cos(turn * TURN) * 0.5f
        val side = size.height * 0.3f

        fun song() {
            val turn = live.turn
            for (step in TRAIL downTo 1) {
                val back = turn - step * 0.016f
                drawCircle(colors.accent, side * 0.24f * (0.6f + 0.4f * near(back)) * (1f - step / (TRAIL + 4f)), place(back), alpha = (1f - step / (TRAIL + 1f)) * 0.3f * on.value)
            }
            val at = place(turn)
            val half = side / 2f * (0.68f + 0.32f * near(turn))
            drawCircle(colors.accent, half * 1.3f, at, alpha = 0.14f * on.value)
            drawCircle(colors.surfaceHover, half, at)
            round.reset()
            round.addOval(Rect(at, half))
            val alpha = (0.45f + 0.55f * on.value) * (0.62f + 0.38f * near(turn))
            clipPath(round) { translate(at.x - half, at.y - half) { with(picture) { draw(Size(half * 2f, half * 2f), alpha) } } }
            drawCircle(colors.accent, half, at, alpha = 0.3f + 0.4f * on.value, style = Stroke(1.dp.toPx()))
        }

        drawOval(colors.textPrimary, center - Offset(wide, flat), Size(wide * 2f, flat * 2f), alpha = 0.12f + 0.16f * on.value, style = Stroke(1.25.dp.toPx()))
        val isBehind = near(live.turn) < 0.5f
        if (isBehind) song()
        // Seen from above the ear that is nearer hears more
        val towards = sin(live.turn * TURN) * depth.value * on.value
        head(center, size.height * 0.15f, 0.5f - towards * 0.5f, 0.5f + towards * 0.5f, colors)
        if (!isBehind) song()
    }
}

/** How far the widest way round goes out from the middle. */
internal fun orbitReach(size: Size) = size.width / 2f - size.height * 0.22f

/** A way round that is no way at all couldn't be taken hold of. */
internal const val LEAST_ORBIT = 0.3f
private const val TRAIL = 9
private const val TURN = 2f * PI.toFloat()

/** The listener with headphones on, each side as bright as what it hears. */
private fun DrawScope.head(at: Offset, radius: Float, left: Float, right: Float, colors: NatkiColorScheme) {
    val white = colors.textPrimary
    drawCircle(colors.canvas, radius * 1.05f, at, alpha = 0.55f)
    drawCircle(white, radius * 0.86f, at, alpha = 0.16f)
    drawArc(white, 180f, 180f, false, at - Offset(radius, radius), Size(radius * 2f, radius * 2f), alpha = 0.75f, style = Stroke(radius * 0.16f, cap = StrokeCap.Round))
    val cup = Size(radius * 0.42f, radius * 0.95f)
    fun cup(x: Float, heard: Float) = drawRoundRect(white, Offset(x - cup.width / 2f, at.y - cup.height * 0.3f), cup, CornerRadius(cup.width / 2f), alpha = 0.3f + 0.7f * heard.coerceIn(0f, 1f))
    cup(at.x - radius, left)
    cup(at.x + radius, right)
}

/** Sound leaves the song, meets the wall and comes back softer. The wall stands as far off as the room is large. */
@Composable
fun RoomPicture(room: RoomPrefs, live: LabLive, modifier: Modifier) {
    val colors = NatkiTheme.colors
    val on = share(room.isOn)
    val large = glides(room.size)
    val mix = glides(room.mix)
    val damping = glides(room.damping)
    Canvas(modifier) {
        if (room.isOn) live.seen
        val from = Offset(size.width * 0.12f, size.height / 2f)
        val wall = size.width * roomWall(large.value)
        val way = wall - from.x
        val thick = 1.75.dp.toPx()
        fun wave(center: Offset, radius: Float, start: Float, ink: Color, alpha: Float) {
            if (alpha < 0.02f || radius < thick) return
            val open = (74f - radius / size.height * 38f).coerceIn(24f, 74f)
            drawArc(ink, start - open / 2f, open, false, center - Offset(radius, radius), Size(radius * 2f, radius * 2f), alpha = alpha.coerceAtMost(1f), style = Stroke(thick, cap = StrokeCap.Round))
        }
        drawLine(colors.borderSubtle, Offset(from.x, size.height * 0.86f), Offset(wall, size.height * 0.86f), 1.dp.toPx())
        var hit = 0f
        // The same time for every room, so a large one is crossed faster instead of looking slow
        repeat(WAVES) { wave ->
            val age = (live.secs * 0.42f + 0.18f + wave / WAVES.toFloat()) % 1f
            val gone = age * way * 2f
            val fades = exp(-age * 1.9f)
            if (gone <= way) {
                wave(from, gone, 0f, colors.textPrimary, 0.9f * fades * (0.35f + 0.65f * on.value))
            } else {
                val back = gone - way
                hit = max(hit, 1f - back / (way * 0.16f))
                wave(Offset(wall + way * 0.12f, from.y), back + way * 0.12f, 180f, colors.accent, (0.5f + 0.9f * mix.value) * (1f - 0.55f * damping.value) * fades * on.value)
            }
        }
        val struck = hit.coerceIn(0f, 1f) * on.value
        val high = size.height * 0.66f
        // A soft wall is a thick one
        val wallWide = (3f + 7f * damping.value * on.value).dp.toPx()
        drawRoundRect(lerp(colors.textSecondary, colors.accent, struck), Offset(wall, (size.height - high) / 2f), Size(wallWide, high), CornerRadius(wallWide / 2f), alpha = 0.35f + 0.35f * on.value + 0.3f * struck)
        val radius = size.height * 0.11f
        drawCircle(colors.accent, radius * (1.35f + 0.5f * live.beat * on.value), from, alpha = 0.16f)
        drawCircle(lerp(colors.textSecondary, colors.accent, on.value), radius * (0.8f + 0.2f * live.beat * on.value), from)
    }
}

/** Where the wall stands across the picture, and the size of a room with its wall there. */
internal fun roomWall(size: Float) = 0.45f + 0.47f * size

internal fun roomSize(wall: Float) = ((wall - 0.45f) / 0.47f).coerceIn(0f, 1f)

private const val WAVES = 4

/** Two speakers in front of the listener, and what crosses from each of them to the other ear. */
@Composable
fun StereoPicture(stereo: StereoPrefs, live: LabLive, modifier: Modifier) {
    val colors = NatkiTheme.colors
    val on = share(!stereo.isPlain)
    val feed = glides(if (stereo.crossfeed == Crossfeed.OFF) 0f else 0.4f + 0.6f * stereo.crossfeed.ordinal / Crossfeed.entries.lastIndex)
    val width = glides(if (stereo.mono) 0f else stereo.width)
    val balance = glides(stereo.balance)
    val swapped = glides(if (stereo.isSwapped) -1f else 1f)
    val deep = glides(stereo.monoBassHz / StereoPrefs.MOST_BASS)
    Canvas(modifier) {
        if (!stereo.isPlain) live.seen
        val head = size.height * 0.15f
        val me = Offset(center.x, size.height * 0.72f)
        val apart = stereoReach(size) * width.value / 2f
        val high = size.height * (0.2f + 0.16f * width.value / 2f)
        val speakers = listOf(-1f, 1f).map { Offset(center.x + it * apart * swapped.value, high) }
        val ears = listOf(Offset(me.x - head, me.y), Offset(me.x + head, me.y))
        val levels = listOf((1f - balance.value).coerceIn(0f, 1f), (1f + balance.value).coerceIn(0f, 1f))
        if (deep.value > 0.01f) drawCircle(colors.accent, head * (1.5f + 2.2f * deep.value) * (1f + 0.25f * live.beat), me, alpha = 0.07f + 0.1f * live.beat)
        for (side in 0..1) {
            val way = ears[side] - speakers[side]
            // Up to the speaker, which lets a little of what is behind it through
            val from = speakers[side] + way * (size.height * 0.07f / way.getDistance()).coerceAtMost(1f)
            drawLine(colors.textPrimary, from, ears[side], 1.25.dp.toPx(), StrokeCap.Round, alpha = 0.08f + 0.3f * levels[side])
            if (feed.value > 0.01f) {
                val across = ears[1 - side]
                repeat(4) { dot ->
                    val along = (live.secs * 0.55f + dot / 4f) % 1f
                    val way = speakers[side] + (across - speakers[side]) * along
                    drawCircle(colors.accent, 2.25.dp.toPx(), way - Offset(0f, sin(along * PI.toFloat()) * head * 0.6f), alpha = (feed.value * sin(along * PI.toFloat())).coerceIn(0f, 1f))
                }
            }
        }
        for (side in 0..1) {
            val radius = size.height * 0.07f
            drawCircle(colors.accent, radius * (1.5f + 0.9f * live.beat * on.value), speakers[side], alpha = 0.18f * levels[side])
            drawCircle(lerp(colors.textSecondary, colors.accent, on.value), radius, speakers[side], alpha = 0.25f + 0.75f * levels[side])
        }
        head(me, head, levels[0], levels[1], colors)
    }
}

/** How far apart the speakers are when the song is as wide as it goes. */
internal fun stereoReach(size: Size) = size.width / 2f - size.height * 0.16f

/** The quiet parts come up to the loud ones, and nothing goes over the lines. */
@Composable
fun LoudnessPicture(loudness: LoudnessPrefs, live: LabLive, modifier: Modifier) {
    val colors = NatkiTheme.colors
    val on = share(loudness.isOn)
    val compression = glides(loudness.compression)
    val boost = glides(loudness.boostDb / LoudnessPrefs.MOST_BOOST)
    Canvas(modifier) {
        if (loudness.isOn) live.seen
        val most = size.height * 0.38f
        val dashes = PathEffect.dashPathEffect(floatArrayOf(5.dp.toPx(), 5.dp.toPx()))
        for (way in listOf(-1f, 1f)) {
            val y = center.y + most * way
            drawLine(colors.accent, Offset(0f, y), Offset(size.width, y), 1.dp.toPx(), pathEffect = dashes, alpha = 0.18f + 0.34f * on.value)
        }
        val bars = (size.width / 9.dp.toPx()).toInt().coerceAtLeast(8)
        val step = size.width / bars
        repeat(bars) { bar ->
            val at = bar + live.secs * 7f
            val whole = at.toInt()
            // As loud as the song happened to be there, always the same for the same place in it
            fun song(i: Int) = 0.08f + 0.8f * abs(sin(i * 1.7f) * cos(i * 0.31f)).pow(1.4f)
            val own = song(whole) + (song(whole + 1) - song(whole)) * (at - whole)
            val lifted = ((own + (1f - own) * 0.62f * compression.value * on.value) * (1f + 0.35f * boost.value * on.value)).coerceAtMost(1f)
            fun bar(level: Float, alpha: Float) {
                val high = (level * most * 2f).coerceAtLeast(3.dp.toPx())
                drawRoundRect(lerp(colors.textSecondary, colors.accent, on.value), Offset(step * (bar + 0.22f), center.y - high / 2f), Size(step * 0.56f, high), CornerRadius(step * 0.28f), alpha = alpha)
            }
            bar(lifted, 0.35f + 0.3f * (1f - on.value))
            if (on.value > 0.01f) bar(own, 0.55f * on.value)
        }
    }
}

/** A wave of the song: it runs faster with the speed and stands closer with the pitch. */
@Composable
fun TuningPicture(tuning: SongTuning, live: LabLive, modifier: Modifier) {
    val colors = NatkiTheme.colors
    val on = share(!tuning.isUsualTempo)
    val pitch = glides(2f.pow(tuning.semitones / 12f))
    val line = remember { Path() }
    // Its own clock, a new speed must not throw the wave somewhere else
    val run = remember { floatArrayOf(0f, 0f) }
    Canvas(modifier) {
        live.seen
        run[1] += (live.secs - run[0]) * tuning.speed
        run[0] = live.secs
        val points = 72
        fun draw(shift: Float, high: Float, alpha: Float, wide: Float) {
            line.reset()
            for (point in 0..points) {
                val u = point / points.toFloat()
                val y = center.y + sin(u * 3.2f * pitch.value * TURN - run[1] * 4.2f + shift) * sin(u * PI.toFloat()) * size.height * high
                if (point == 0) line.moveTo(0f, y) else line.lineTo(u * size.width, y)
            }
            drawPath(line, lerp(colors.textSecondary, colors.accent, on.value), alpha, Stroke(wide, cap = StrokeCap.Round))
        }
        val high = 0.24f + 0.12f * live.beat
        draw(0.9f, high * 0.7f, 0.22f, 1.5.dp.toPx())
        draw(0f, high, 0.95f, 2.25.dp.toPx())
    }
}
