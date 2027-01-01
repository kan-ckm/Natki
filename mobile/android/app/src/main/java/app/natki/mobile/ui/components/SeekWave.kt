package app.natki.mobile.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.unit.dp
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlin.math.PI
import kotlin.math.max
import kotlin.math.roundToInt
import kotlin.math.sin

/** A song's own silhouette, the same one the desktop app draws for it (native/src/shell/player.rs). */
object WaveShape {
    private const val MIN_BARS = 44
    private const val STEP_DP = 6.2f

    fun bars(widthDp: Float): Int = max(MIN_BARS, (widthDp / STEP_DP).roundToInt())

    fun heights(songId: String, bars: Int): FloatArray {
        val seed = songId.toByteArray().fold(0x811c9dc5u) { hash, byte -> (hash xor byte.toUByte().toUInt()) * 0x01000193u }
        return FloatArray(bars) { height(seed, it, bars) }
    }

    private fun height(seed: UInt, i: Int, bars: Int): Float {
        var x = seed xor (i.toUInt() * 0x9e3779b9u)
        x = (x xor (x shr 16)) * 0x7feb352du
        x = (x xor (x shr 15)) * 0x846ca68bu
        val random = ((x xor (x shr 16)) shr 16).toFloat() / 65535f
        val arch = 0.55f + 0.45f * sin(i.toFloat() / (bars - 1).coerceAtLeast(1) * PI.toFloat())
        return (0.28f + random * 0.72f) * arch
    }
}

/**
 * The song as a waveform to scrub through. [onScrub] follows the finger and gets null once it lifts.
 * Without [tapSeeks] only a drag along it counts, a tap goes to whatever it lies on. The bar being played jumps with [beat].
 */
@Composable
fun SeekWave(
    songId: String,
    progress: () -> Float,
    label: String,
    onScrub: (Float?) -> Unit,
    onSeek: (Float) -> Unit,
    modifier: Modifier = Modifier,
    tapSeeks: Boolean = true,
    beat: () -> Float = { 0f },
) {
    val colors = NatkiTheme.colors
    val scrub by rememberUpdatedState(onScrub)
    val seek by rememberUpdatedState(onSeek)
    var held by remember { mutableStateOf(false) }
    val lit by animateFloatAsState(
        targetValue = if (held) 1f else 0f,
        animationSpec = tween(if (NatkiTheme.reduceMotion) 0 else NatkiMotion.MICRO_MS),
        label = "waveLit",
    )
    val shape = remember(songId) { mutableStateOf(FloatArray(0)) }

    Canvas(
        modifier = modifier
            .semantics {
                contentDescription = label
                progressBarRangeInfo = ProgressBarRangeInfo(progress(), 0f..1f)
                setProgress { seek(it.coerceIn(0f, 1f)); true }
            }
            .pointerInput(songId, tapSeeks) {
                awaitEachGesture {
                    val touch = awaitFirstDown()
                    val down = if (tapSeeks) touch else awaitHorizontalTouchSlopOrCancellation(touch.id) { change, _ -> change.consume() } ?: return@awaitEachGesture
                    fun at(x: Float) = (x / size.width).coerceIn(0f, 1f)
                    var place = at(down.position.x)
                    down.consume()
                    held = true
                    scrub(place)
                    try {
                        while (true) {
                            val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                            change.consume()
                            if (!change.pressed) {
                                seek(place)
                                break
                            }
                            place = at(change.position.x)
                            scrub(place)
                        }
                    } finally {
                        held = false
                        scrub(null)
                    }
                }
            },
    ) {
        val bars = WaveShape.bars(size.width / density)
        val heights = shape.value.takeIf { it.size == bars } ?: WaveShape.heights(songId, bars).also { shape.value = it }
        val step = size.width / bars
        // The taller the wave, the bolder its bars
        val boldest = 3.dp.toPx() + (size.height - 16.dp.toPx()).coerceAtLeast(0f) * 0.045f
        val barWidth = (step - 2.dp.toPx()).coerceIn(1.2.dp.toPx(), boldest)
        val idle = colors.textPrimary.copy(alpha = 0.26f + 0.12f * lit)
        // Read while drawing: the wave moves on without anything being put together again
        val place = progress().coerceIn(0f, 1f)
        val head = place * bars
        for (i in 0 until bars) {
            // The bar under the playhead fills up as it passes instead of flipping colour
            val filled = (head - i).coerceIn(0f, 1f)
            val jump = if (filled > 0f && filled < 1f) 1f + 0.5f * beat() else 1f
            val barHeight = (size.height * heights[i] * (0.86f + 0.14f * lit) * jump).coerceIn(2.5.dp.toPx(), size.height)
            drawRoundRect(
                color = lerp(idle, colors.accent, filled),
                topLeft = Offset(i * step + (step - barWidth) / 2f, (size.height - barHeight) / 2f),
                size = Size(barWidth, barHeight),
                cornerRadius = CornerRadius(barWidth / 2f),
            )
        }
        if (lit > 0.01f) {
            val width = 2.dp.toPx()
            drawRoundRect(
                color = colors.textPrimary.copy(alpha = 0.9f * lit),
                topLeft = Offset((size.width * place - width / 2f).coerceIn(0f, size.width - width), 0f),
                size = Size(width, size.height),
                cornerRadius = CornerRadius(width / 2f),
            )
        }
    }
}
