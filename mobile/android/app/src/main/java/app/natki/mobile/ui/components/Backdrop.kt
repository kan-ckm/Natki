package app.natki.mobile.ui.components

import android.graphics.RuntimeShader
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlurEffect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ColorMatrix
import androidx.compose.ui.graphics.RenderEffect
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.TileMode
import androidx.compose.ui.graphics.asComposeRenderEffect
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import app.natki.mobile.ui.theme.LocalGlass
import kotlin.math.ceil

// The desktop's glass: native/src/gfx/shaders/composite.wgsl and DOCK_GLASS in native/src/theme.rs

/** The content floating glass sits on, recorded once as it draws so the glass can draw it again blurred. */
@Stable
class Backdrop(internal val layer: GraphicsLayer) {
    internal var origin by mutableStateOf(Offset.Zero)
}

/** Below Android 12 there is no blur. */
val canBlur = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S

/** Null where there is no blur or it is turned off; glass falls back to a denser tint there. */
@Composable
fun rememberBackdrop(): Backdrop? {
    if (!canBlur || !LocalGlass.current) return null
    val layer = rememberGraphicsLayer()
    return remember(layer) { Backdrop(layer) }
}

/**
 * Marks what glass blurs. [canvas] fills the gaps, or the blur would fade out where nothing is drawn.
 * Nothing is recorded while no glass [isWanted].
 */
fun Modifier.backdropSource(backdrop: Backdrop?, canvas: Color, isWanted: () -> Boolean = { true }): Modifier =
    if (backdrop == null) {
        this
    } else {
        onGloballyPositioned { backdrop.origin = it.positionInWindow() }
            .drawWithContent {
                if (!isWanted()) return@drawWithContent drawContent()
                backdrop.layer.record {
                    drawRect(canvas)
                    this@drawWithContent.drawContent()
                }
                drawLayer(backdrop.layer)
            }
    }

/** Blurred this many times smaller and drawn back up: what the blur hides anyway isn't worked out first. */
private const val GLASS_SHRINK = 4f
private val GLASS_BLUR = 28.dp
private const val GLASS_SATURATION = 1.45f
private const val GLASS_BEND = 0.85f

/** What lies behind, blurred, richer in colour and bent along the edge the way thick glass does. */
@Composable
fun Modifier.glassOver(backdrop: Backdrop, corner: Dp): Modifier {
    val blurred = rememberGraphicsLayer()
    val lens = remember { if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) Lens() else null }
    var place by remember { mutableStateOf(Offset.Zero to 1f) }
    return onGloballyPositioned {
        // A menu that is still opening is drawn smaller than it is, and what it lies on is not
        val from = it.localToWindow(Offset.Zero)
        place = from to ((it.localToWindow(Offset(it.size.width.toFloat(), 0f)).x - from.x) / it.size.width).coerceAtLeast(0.05f)
    }
        .drawBehind {
            val (origin, shownAt) = place
            val small = Size(ceil(size.width / GLASS_SHRINK), ceil(size.height / GLASS_SHRINK))
            val blur = BlurEffect(GLASS_BLUR.toPx() / GLASS_SHRINK, GLASS_BLUR.toPx() / GLASS_SHRINK, TileMode.Clamp)
            blurred.renderEffect =
                if (lens != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) lens.over(blur, small, corner.toPx() / GLASS_SHRINK, density / GLASS_SHRINK) else blur
            blurred.colorFilter = Saturated
            blurred.record(size = IntSize(small.width.toInt(), small.height.toInt())) {
                scale(1f / GLASS_SHRINK / shownAt, pivot = Offset.Zero) {
                    translate(backdrop.origin.x - origin.x, backdrop.origin.y - origin.y) { drawLayer(backdrop.layer) }
                }
            }
            scale(GLASS_SHRINK, pivot = Offset.Zero) { drawLayer(blurred) }
        }
}

private val Saturated = ColorFilter.colorMatrix(ColorMatrix().apply { setToSaturation(GLASS_SATURATION) })

/** The curved edge: it shifts what is seen through it, splits its colours a little and catches light along the top. */
@RequiresApi(Build.VERSION_CODES.TIRAMISU)
private class Lens {
    private val shader = RuntimeShader(LENS)
    private var made: RenderEffect? = null
    private var madeFor: Any? = null

    /** [unit] is what one dp measures in the small picture. */
    fun over(blur: RenderEffect, size: Size, corner: Float, unit: Float): RenderEffect {
        val wanted = Triple(size, corner, unit)
        made?.let { if (wanted == madeFor) return it }
        shader.setFloatUniform("size", size.width, size.height)
        shader.setFloatUniform("corner", corner)
        shader.setFloatUniform("unit", unit)
        shader.setFloatUniform("bend", GLASS_BEND)
        val bent = android.graphics.RenderEffect.createRuntimeShaderEffect(shader, "behind")
        return android.graphics.RenderEffect.createChainEffect(bent, blur.asAndroidRenderEffect()).asComposeRenderEffect().also {
            made = it
            madeFor = wanted
        }
    }
}

private const val LENS = """
uniform shader behind;
uniform float2 size;
uniform float corner;
uniform float unit;
uniform float bend;

float outside(float2 p) {
    float2 q = abs(p) - size * 0.5 + corner;
    return min(max(q.x, q.y), 0.0) + length(max(q, float2(0.0))) - corner;
}

half4 main(float2 at) {
    float2 p = at - size * 0.5;
    float d = outside(p);
    float edge = clamp(1.0 + d / (16.0 * unit), 0.0, 1.0);
    if (edge <= 0.0) return behind.eval(at);
    float2 n = float2(outside(p + float2(1.0, 0.0)) - d, outside(p + float2(0.0, 1.0)) - d);
    n /= max(length(n), 0.0001);
    float2 from = at - n * (edge * edge * (3.0 - 2.0 * edge) * 4.5 * bend * unit);
    float2 split = n * (0.66 * bend * edge * edge * edge * unit);
    float2 last = size - 0.5;
    half4 c = behind.eval(clamp(from, float2(0.5), last));
    c.r = behind.eval(clamp(from + split, float2(0.5), last)).r;
    c.b = behind.eval(clamp(from - split, float2(0.5), last)).b;
    float top = clamp(-n.y * 0.72 + 0.28, 0.0, 1.0);
    c.rgb = min(c.rgb + half(top * smoothstep(0.68, 1.0, edge) * 0.32 * bend) * c.a, half3(c.a));
    return c;
}
"""

/** The thin line of light around glass, brighter where it comes from. */
fun Modifier.glassRim(shape: Shape, strength: Float = 1f): Modifier =
    border(1.dp, Brush.verticalGradient(listOf(Color.White.copy(alpha = 0.20f * strength), Color.White.copy(alpha = 0.05f * strength))), shape)

/** A button of glass. It is see-through instead of blurred: a page has many, and what is behind them is plain or soft already. */
fun Modifier.glassButton(shape: Shape): Modifier =
    clip(shape)
        .background(Brush.verticalGradient(listOf(Color.White.copy(alpha = 0.14f), Color.White.copy(alpha = 0.08f))))
        .glassRim(shape, strength = 0.45f)
