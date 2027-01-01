package app.natki.mobile.ui

import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.union
import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.dp
import app.natki.mobile.core.PlayerLook
import app.natki.mobile.ui.theme.NatkiMotion

val LocalPlayerLook = staticCompositionLocalOf { PlayerLook.SQUARE }

/** How much wider than the screen an edge to edge cover may get, so that it reaches down to the song's name. Its sides are cut off. */
internal const val EDGE_COVER = 1.4f

/** What the controls are lifted by, the name then stands where the cover melts away. */
internal val EDGE_LIFT = 32.dp
private const val MELTS = 0.36f

/**
 * A cover without a card: its lower part, or its left one when the controls are beside it, goes over into what is behind.
 * [share] is how much of that there is yet, [more] how much further up it reaches than usual.
 */
internal fun Modifier.meltsAway(isBeside: Boolean, share: () -> Float, more: () -> Float = { 0f }): Modifier =
    graphicsLayer { compositingStrategy = if (share() > 0f) CompositingStrategy.Offscreen else CompositingStrategy.Auto }
        .drawWithContent {
            drawContent()
            val now = share().coerceIn(0f, 1f)
            if (now == 0f) return@drawWithContent
            // The clock and the buttons stand on it, white on whatever the cover is
            if (!isBeside) drawRect(Brush.verticalGradient(0f to Color.Black.copy(alpha = 0.5f * now), 0.28f to Color.Transparent))
            val below = (if (isBeside) 0f else MELTS * now) + more()
            if (below > 0f) drawRect(Brush.verticalGradient(*melting(below)), blendMode = BlendMode.DstIn)
            if (isBeside) drawRect(Brush.horizontalGradient(*melting(MELTS * now), startX = size.width, endX = 0f), blendMode = BlendMode.DstIn)
        }

/** Solid up to the last [part], and from there to nothing without a line to be seen. */
private fun melting(part: Float): Array<Pair<Float, Color>> =
    Array(MELT_STEPS + 1) { step ->
        val at = step / MELT_STEPS.toFloat()
        (1f - part + part * at).coerceIn(0f, 1f) to Color.Black.copy(alpha = 1f - NatkiMotion.ease(at, 0f, 1f))
    }

private const val MELT_STEPS = 8

/** Lets it out under the clock, the camera and the system's buttons, where everything else in the player stays clear of. */
@Composable
internal fun Modifier.reachesEdges(top: Boolean = true, bottom: Boolean = false, right: Boolean = false): Modifier {
    val bars = WindowInsets.statusBars.union(WindowInsets.navigationBars).union(WindowInsets.displayCutout)
    return layout { measurable, constraints ->
        val above = if (top) bars.getTop(this) else 0
        val below = if (bottom) bars.getBottom(this) else 0
        val beside = if (right) bars.getRight(this, layoutDirection) else 0
        val width = constraints.maxWidth + beside
        val height = constraints.maxHeight + above + below
        val whole = measurable.measure(constraints.copy(minWidth = width, maxWidth = width, minHeight = height, maxHeight = height))
        layout(constraints.maxWidth, constraints.maxHeight) { whole.place(0, -above) }
    }
}
