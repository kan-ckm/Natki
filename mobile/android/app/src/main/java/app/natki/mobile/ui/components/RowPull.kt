package app.natki.mobile.ui.components

import androidx.annotation.DrawableRes
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.unit.dp
import app.natki.mobile.ui.Glyph
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlin.math.abs
import kotlin.math.sign
import kotlinx.coroutines.launch

/** What happens when a row is pulled aside far enough, and let go there. */
class RowPull(@DrawableRes val icon: Int, val act: () -> Unit)

/** How far a row has to go until it does something. */
private val FAR_ENOUGH = 68.dp

/** Past the point where it does something a row gives way only slowly, as there is nothing more to get. */
internal fun pulledTo(finger: Float, enough: Float): Float {
    val past = abs(finger) - enough
    return if (past <= 0f) finger else sign(finger) * (enough + past * 0.22f)
}

/**
 * A row that can be pulled to the [right] and to the [left], each side for what is done most with what is in it. All of it
 * is in the menu of the row too. Without either it stays where it is.
 */
@Composable
fun PulledRow(right: RowPull?, left: RowPull?, modifier: Modifier = Modifier, row: @Composable BoxScope.(Modifier) -> Unit) {
    val calm = NatkiTheme.reduceMotion
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val enough = with(LocalDensity.current) { FAR_ENOUGH.toPx() }
    val x = remember { Animatable(0f) }
    val toRight by rememberUpdatedState(right)
    val toLeft by rememberUpdatedState(left)
    val canPull = right != null || left != null
    val pulls = if (!canPull) Modifier else Modifier.pointerInput(calm, enough) {
        var finger = 0f
        fun pull() = if (finger > 0f) toRight else toLeft
        val back = { scope.launch { if (calm) x.snapTo(0f) else x.animateTo(0f, NatkiMotion.close()) } }
        detectHorizontalDragGestures(
            onDragStart = { finger = 0f },
            onDragEnd = {
                if (abs(finger) >= enough) pull()?.act?.invoke()
                back()
            },
            onDragCancel = { back() },
        ) { change, by ->
            change.consume()
            val wasEnough = abs(finger) >= enough
            finger += by
            if (pull() == null) finger = 0f
            if (wasEnough != abs(finger) >= enough) haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
            val to = pulledTo(finger, enough)
            scope.launch { x.snapTo(to) }
        }
    }
    Box(modifier.then(pulls)) {
        val side by remember { derivedStateOf { sign(x.value).toInt() } }
        val isFar by remember(enough) { derivedStateOf { abs(x.value) >= enough } }
        // Only there while the row is out of its place
        (if (side > 0) right else if (side < 0) left else null)?.let { PullMark(it.icon, side, isFar, enough) { x.value } }
        row(Modifier.graphicsLayer { translationX = if (canPull) x.value else 0f })
    }
}

/** In the middle of what the row has laid open, and lit once letting go does something. */
@Composable
private fun BoxScope.PullMark(@DrawableRes icon: Int, side: Int, isFar: Boolean, enough: Float, at: () -> Float) {
    val colors = NatkiTheme.colors
    Box(
        Modifier.align(if (side > 0) Alignment.CenterStart else Alignment.CenterEnd).graphicsLayer {
            val open = (abs(at()) / enough).coerceAtMost(1f)
            translationX = (at() - side * size.width) / 2f
            alpha = NatkiMotion.ease(open, 0.3f, 0.8f)
            scaleX = if (isFar) 1.2f else 0.7f + 0.3f * open
            scaleY = scaleX
        },
    ) { Glyph(icon, null, if (isFar) colors.accent else colors.textSecondary, 19.dp) }
}
