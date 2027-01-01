package app.natki.mobile.ui.guide

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlinx.coroutines.delay

/** What a finger does: a tap where it starts from, a swipe when there is somewhere [to] go, or a touch that stays. */
internal class Move(val from: Offset, val to: Offset = from, val stays: Boolean = false)

/** Long enough to read what is asked for and try it alone. */
private const val WAITS_MS = 1_400L
private const val RESTS_MS = 1_700L
private val TIP = 23.dp

/** Does what is asked for, as often as it takes, until someone touches the screen. [aim] is asked again every time, things move. */
@Composable
internal fun Finger(ask: Any?, isTouched: Boolean, aim: () -> Move?) {
    val aims by rememberUpdatedState(aim)
    val calm = NatkiTheme.reduceMotion
    val at = remember { Animatable(Offset.Zero, Offset.VectorConverter) }
    val shown = remember { Animatable(0f) }
    val press = remember { Animatable(0f) }
    val ring = remember { Animatable(0f) }
    LaunchedEffect(ask, isTouched) {
        shown.snapTo(0f)
        ring.snapTo(0f)
        if (ask == null || isTouched) return@LaunchedEffect
        delay(WAITS_MS)
        while (true) {
            val move = aims()
            if (move == null) {
                delay(RESTS_MS)
                continue
            }
            at.snapTo(move.from)
            press.snapTo(0f)
            ring.snapTo(0f)
            shown.animateTo(1f, tween(if (calm) 0 else 200))
            press.animateTo(1f, tween(if (calm) 0 else 140))
            when {
                move.stays -> ring.animateTo(1f, tween(750, easing = LinearEasing))
                move.to == move.from -> ring.animateTo(1f, tween(320, easing = NatkiMotion.IosEasing))
                calm -> Unit
                else -> at.animateTo(move.to, tween(650, easing = NatkiMotion.IosEasing))
            }
            press.animateTo(0f, tween(if (calm) 0 else 120))
            shown.animateTo(0f, tween(if (calm) 0 else 240))
            delay(RESTS_MS)
        }
    }
    val ink = NatkiTheme.colors.textPrimary
    Canvas(Modifier.fillMaxSize()) {
        if (shown.value == 0f) return@Canvas
        val tip = TIP.toPx() * (1.2f - 0.2f * press.value)
        drawCircle(ink, tip, at.value, alpha = 0.30f * shown.value)
        drawCircle(ink, tip, at.value, alpha = 0.85f * shown.value, style = Stroke(2.dp.toPx()))
        if (ring.value > 0f) drawCircle(ink, tip * (1f + 0.9f * ring.value), at.value, alpha = 0.5f * (1f - ring.value) * shown.value, style = Stroke(2.dp.toPx()))
    }
}
