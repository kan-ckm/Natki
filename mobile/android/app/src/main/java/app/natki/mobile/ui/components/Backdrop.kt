package app.natki.mobile.ui.components

import android.os.Build
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.BlurEffect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TileMode
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.unit.Dp

/** The content floating glass sits on, recorded once as it draws so the glass can draw it again blurred. */
@Stable
class Backdrop(internal val layer: GraphicsLayer) {
    internal var origin by mutableStateOf(Offset.Zero)
}

/** Null below Android 12, which has no blur of its own; glass falls back to a denser tint there. */
@Composable
fun rememberBackdrop(): Backdrop? {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return null
    val layer = rememberGraphicsLayer()
    return remember(layer) { Backdrop(layer) }
}

/** Marks what glass blurs. [canvas] fills the gaps, or the blur would fade out where nothing is drawn. */
fun Modifier.backdropSource(backdrop: Backdrop?, canvas: Color): Modifier =
    if (backdrop == null) {
        this
    } else {
        onGloballyPositioned { backdrop.origin = it.positionInWindow() }
            .drawWithContent {
                backdrop.layer.record {
                    drawRect(canvas)
                    this@drawWithContent.drawContent()
                }
                drawLayer(backdrop.layer)
            }
    }

@Composable
fun Modifier.blurredBackdrop(backdrop: Backdrop, radius: Dp): Modifier {
    val blurred = rememberGraphicsLayer()
    var origin by remember { mutableStateOf(Offset.Zero) }
    return onGloballyPositioned { origin = it.positionInWindow() }
        .drawBehind {
            blurred.renderEffect = BlurEffect(radius.toPx(), radius.toPx(), TileMode.Clamp)
            blurred.record {
                translate(backdrop.origin.x - origin.x, backdrop.origin.y - origin.y) { drawLayer(backdrop.layer) }
            }
            drawLayer(blurred)
        }
}
