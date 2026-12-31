package app.natki.mobile.ui.components

import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.Dp

/** Lets a scrolling list melt away at both ends instead of being cut off. */
fun Modifier.fadeEdges(size: Dp): Modifier =
    graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
        .drawWithContent {
            drawContent()
            val part = (size.toPx() / this.size.height).coerceIn(0f, 0.5f)
            // Only the alpha of these counts
            val mask = Brush.verticalGradient(0f to Color.Transparent, part to Color.Black, 1f - part to Color.Black, 1f to Color.Transparent)
            drawRect(mask, blendMode = BlendMode.DstIn)
        }
