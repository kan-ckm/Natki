package app.natki.mobile.ui.components

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutLinearInEasing
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerEventTimeoutCancellationException
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.natki.mobile.R
import app.natki.mobile.ui.Glyph
import app.natki.mobile.ui.GlyphButton
import app.natki.mobile.ui.theme.NatkiTheme
import kotlin.math.floor

// The motion of the play and skip buttons, after native/src/transport.rs

private enum class PlayFace { PLAY, PAUSE, WAIT }

/** Play squashes, turns into pause while it is too small to see it happen, and springs back. In the bar and in the player alike. */
@Composable
fun PlayGlyph(isPlaying: Boolean, isWaiting: Boolean, tint: Color, size: Dp) {
    val strings = NatkiTheme.strings
    val calm = NatkiTheme.reduceMotion
    val wanted = if (isWaiting) PlayFace.WAIT else if (isPlaying) PlayFace.PAUSE else PlayFace.PLAY
    var shown by remember { mutableStateOf(wanted) }
    val scale = remember { Animatable(1f) }
    LaunchedEffect(wanted, calm) {
        if (calm) {
            shown = wanted
            scale.snapTo(1f)
            return@LaunchedEffect
        }
        if (shown != wanted) {
            scale.animateTo(0.5f, tween(85, easing = FastOutLinearInEasing))
            shown = wanted
        }
        scale.animateTo(1f, spring(dampingRatio = 0.38f, stiffness = 560f))
    }
    Box(
        modifier = Modifier.graphicsLayer {
            scaleX = scale.value
            scaleY = scale.value
        },
        contentAlignment = Alignment.Center,
    ) {
        when (shown) {
            PlayFace.WAIT -> CircularProgressIndicator(color = tint, strokeWidth = 2.dp, modifier = Modifier.size(size))
            PlayFace.PAUSE -> Glyph(R.drawable.ic_pause, strings.pause, tint, size)
            PlayFace.PLAY -> Glyph(R.drawable.ic_play, strings.play, tint, size)
        }
    }
}

/** native/assets/icons/skipTriangle.svg, in the units of next.svg: 50 by 34 from y = -1. */
private const val TRIANGLE =
    "M25.0421 10.1619c3.6671 2.0192 3.6671 7.3532 0 9.3724L7.77605 29.0416C4.26903 30.9728 0 28.4 0 24.3554V5.34085C.000002 1.29627 4.26903-1.27642 7.77605.654667L25.0421 10.1619z"
private const val ICON_WIDTH = 50f
private const val ICON_HEIGHT = 34f
private val TRIANGLE_CENTER = Offset(14.35f, 14.5f)
private const val TRIANGLE_STEP = 21.05f

/**
 * The front triangle runs off and shrinks away, the back one takes its place and a new one grows in behind. With [onHold]
 * it can be held down as well, which then isn't a press.
 */
@Composable
fun SkipButton(backwards: Boolean, label: String, size: Dp, modifier: Modifier = Modifier, onHold: ((Boolean) -> Unit)? = null, onClick: () -> Unit) {
    val haptics = LocalHapticFeedback.current
    val calm = NatkiTheme.reduceMotion
    val tint = NatkiTheme.colors.textPrimary
    val triangle = remember { PathParser().parsePathString(TRIANGLE).toPath() }
    var presses by remember { mutableIntStateOf(0) }
    // One spring for all presses, so quick ones run together
    val run = remember { Animatable(0f) }
    LaunchedEffect(presses, calm) {
        if (calm) run.snapTo(presses.toFloat()) else run.animateTo(presses.toFloat(), spring(dampingRatio = 0.62f, stiffness = 420f))
    }
    GlyphButton(
        onClick = {
            haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
            presses++
            onClick()
        },
        modifier = if (onHold == null) modifier else modifier.holds(onHold),
    ) {
        Canvas(Modifier.size(size).semantics { contentDescription = label }) {
            // How far into the newest step it is. Far behind, it plays the steps it is catching up on
            val behind = run.value - (presses - 1)
            val step = (if (behind >= 0f) behind else run.value - floor(run.value)).coerceAtLeast(0f)
            val gone = step.coerceAtMost(1f)
            val unit = minOf(this.size.width / ICON_WIDTH, this.size.height / ICON_HEIGHT)
            fun draw(shift: Float, scale: Float, alpha: Float) {
                if (scale <= 0.001f || alpha <= 0.001f) return
                withTransform({
                    translate((this@Canvas.size.width - ICON_WIDTH * unit) / 2f, (this@Canvas.size.height - ICON_HEIGHT * unit) / 2f)
                    scale(unit, unit, Offset.Zero)
                    if (backwards) scale(-1f, 1f, Offset(ICON_WIDTH / 2f, 0f))
                    translate(shift, 1f)
                    scale(scale, scale, TRIANGLE_CENTER)
                }) { drawPath(triangle, tint, alpha) }
            }
            draw(0f, step, (step * 2.5f).coerceAtMost(1f))
            draw(TRIANGLE_STEP * step, 1f, 1f)
            draw(TRIANGLE_STEP + TRIANGLE_STEP * 0.8f * gone, 1f - gone, 1f - gone)
        }
    }
}

/** Tells when a finger has stayed down for a while and when it is gone again. The button itself hears nothing more of it. */
@Composable
private fun Modifier.holds(onHold: (Boolean) -> Unit): Modifier {
    val haptics = LocalHapticFeedback.current
    val hold by rememberUpdatedState(onHold)
    return pointerInput(Unit) {
        awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false)
            try {
                withTimeout(viewConfiguration.longPressTimeoutMillis) { waitForUpOrCancellation() }
                return@awaitEachGesture
            } catch (_: PointerEventTimeoutCancellationException) {
                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
            }
            hold(true)
            try {
                do {
                    val event = awaitPointerEvent(PointerEventPass.Initial)
                    event.changes.forEach { it.consume() }
                } while (event.changes.any { it.pressed })
            } finally {
                // Also when the player is closed under the finger
                hold(false)
            }
        }
    }
}
