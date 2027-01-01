package app.natki.mobile.ui.components

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.input.pointer.util.addPointerInputChange
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.sin

/** Where the island is on its way from the play bar (0) to the whole screen (1), as draw() in native/src/shell/player.rs has it. */
object IslandPath {
    fun frame(bar: Rect, screen: Size, progress: Float): Rect = frame(bar, Rect(Offset.Zero, screen), progress)

    fun frame(from: Rect, to: Rect, progress: Float): Rect {
        if (progress <= 1f) return lerp(from, to, progress)
        // The spring goes a little past the end. Growing on all sides alike never uncovers what lies behind an edge.
        val (dx, dy) = to.size * ((progress - 1f) / 2f)
        return Rect(to.left - dx, to.top - dy, to.right + dx, to.bottom + dy)
    }

    /** Rounds out in mid flight and lands square. */
    fun corner(barCorner: Float, swell: Float, progress: Float): Float =
        (barCorner * (1f - progress) + swell * sin(PI.toFloat() * progress)).coerceAtLeast(0f)

    /** Whether letting go here opens it. A flick decides by itself, otherwise a fifth of the way is enough to change over. */
    fun opensOnRelease(wasOpen: Boolean, progress: Float, velocity: Float, flick: Float): Boolean = when {
        abs(velocity) > flick -> velocity < 0f
        wasOpen -> progress > 0.8f
        else -> progress > 0.2f
    }
}

/** The play bar and the full player are one thing: opening grows it out of the bar, closing folds it back in. */
@Stable
class IslandState(startsOpen: Boolean, private val scope: CoroutineScope) {
    private val motion = Animatable(if (startsOpen) 1f else 0f, visibilityThreshold = 0.0005f)
    private var job: Job? = null
    internal var calm = false
    internal var player: LayoutCoordinates? = null

    val progress: Float get() = motion.value

    /** Changes only at the very end, so what waits for it isn't drawn again at every step on the way. */
    val isFull by derivedStateOf { motion.value >= 1f }
    var isOpen by mutableStateOf(startsOpen)
        private set

    /** The player is there to be drawn, also while it is only on its way. */
    var isShown by mutableStateOf(startsOpen)
        private set
    internal var bar by mutableStateOf(Rect.Zero)
    internal var barCover by mutableStateOf(Rect.Zero)
    internal var cover by mutableStateOf<Rect?>(null)
    internal var coverCorner by mutableStateOf(0.dp)

    fun open() = go(true, 0f)

    fun close() = go(false, 0f)

    internal fun drag(dy: Float) {
        job?.cancel()
        isShown = true
        // One pixel of the finger is one pixel of the top edge
        val next = (progress - dy / bar.top.coerceAtLeast(1f)).coerceIn(0f, 1f)
        scope.launch(start = CoroutineStart.UNDISPATCHED) { motion.snapTo(next) }
    }

    internal fun release(velocity: Float, flick: Float) =
        go(IslandPath.opensOnRelease(isOpen, progress, velocity, flick), -velocity / bar.top.coerceAtLeast(1f))

    private fun go(open: Boolean, velocity: Float) {
        isOpen = open
        job?.cancel()
        job = scope.launch {
            val target = if (open) 1f else 0f
            if (calm) {
                isShown = open
                motion.snapTo(target)
                return@launch
            }
            if (!isShown) {
                isShown = true
                // Putting the player together takes a frame or two, the movement starts after that and doesn't skip its beginning
                repeat(2) { withFrameNanos {} }
            }
            motion.animateTo(target, if (open) NatkiMotion.open(0.0005f) else NatkiMotion.close(0.0005f), velocity)
            isShown = open
        }
    }
}

@Composable
fun rememberIslandState(): IslandState {
    val scope = rememberCoroutineScope()
    // Turning the phone starts the screen over, the player stays where it was
    val state = rememberSaveable(saver = Saver({ it.isOpen }, { IslandState(it, scope) })) { IslandState(false, scope) }
    val calm = NatkiTheme.reduceMotion
    SideEffect { state.calm = calm }
    return state
}

/** Pulls the island up out of the bar or back down into it. Whatever lies inside and wants the drag takes it first. */
fun Modifier.islandDrag(state: IslandState): Modifier = pointerInput(state) {
    val speed = VelocityTracker()
    detectVerticalDragGestures(
        onDragStart = { speed.resetTracking() },
        onDragEnd = { state.release(speed.calculateVelocity().y, 700.dp.toPx()) },
        onDragCancel = { state.release(0f, Float.MAX_VALUE) },
    ) { change, amount ->
        change.consume()
        speed.addPointerInputChange(change)
        state.drag(amount)
    }
}

fun Modifier.islandBar(state: IslandState): Modifier = onGloballyPositioned { state.bar = it.boundsInRoot() }

/** The bar's own cover steps aside while the flying one is under way. */
fun Modifier.islandBarCover(state: IslandState): Modifier = onGloballyPositioned { state.barCover = it.boundsInRoot() }
    .graphicsLayer { alpha = if (state.progress == 0f) 1f else 0f }

/** The place in the player where the flying cover lands. */
fun Modifier.islandCover(state: IslandState, corner: Dp): Modifier = onGloballyPositioned {
    val player = state.player?.takeIf { p -> p.isAttached } ?: return@onGloballyPositioned
    state.cover = player.localBoundingBoxOf(it, clipBounds = false)
    state.coverCorner = corner
}.graphicsLayer { alpha = if (state.progress == 1f) 1f else 0f }

internal class Rounded(private val size: Size, private val corner: Float) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline =
        Outline.Rounded(RoundRect(Rect(Offset.Zero, this.size), CornerRadius(corner)))
}

/** Draws [player] in whatever shape the island has right now, and [cover] on its way between the bar and the player. */
@Composable
fun Island(state: IslandState, barCorner: Dp, barCoverCorner: Dp, cover: @Composable (Dp) -> Unit, player: @Composable () -> Unit) {
    // Put together ahead of time, otherwise the first touch waits for it. Until it is wanted it has no place on the screen.
    var isReady by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        delay(1_500)
        isReady = true
    }
    if (!state.isShown && !isReady) return
    Box(
        modifier = Modifier
            .layout { measurable, constraints ->
                val all = measurable.measure(constraints)
                if (state.isShown) layout(all.width, all.height) { all.place(0, 0) } else layout(0, 0) {}
            }
            .fillMaxSize()
            .islandDrag(state)
            .drawBehind { drawRect(Color.Black, alpha = (0.6f * state.progress).coerceIn(0f, 1f)) },
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .graphicsLayer {
                    val at = state.progress
                    if (at == 1f) return@graphicsLayer
                    val frame = IslandPath.frame(state.bar, size, at)
                    val scale = frame.width / size.width
                    transformOrigin = TransformOrigin(0f, 0f)
                    scaleX = scale
                    scaleY = scale
                    translationX = frame.left
                    translationY = frame.top
                    alpha = NatkiMotion.ease(at, 0f, 0.4f)
                    shape = Rounded(Size(size.width, frame.height / scale), IslandPath.corner(barCorner.toPx(), 34.dp.toPx(), at) / scale)
                    clip = true
                }
                .onGloballyPositioned { state.player = it },
        ) { player() }

        val place = state.cover ?: return@Box
        val side = with(LocalDensity.current) { place.width.toDp() }
        Box(
            modifier = Modifier
                // Its place can be wider than the screen
                .wrapContentSize(Alignment.TopStart, unbounded = true)
                .size(side)
                .graphicsLayer {
                    val at = state.progress
                    if (at == 0f || at == 1f) {
                        alpha = 0f
                        return@graphicsLayer
                    }
                    val screen = state.player?.size ?: return@graphicsLayer
                    val frame = IslandPath.frame(state.bar, Size(screen.width.toFloat(), screen.height.toFloat()), at)
                    val zoom = frame.width / screen.width
                    val landing = Rect(frame.topLeft + place.topLeft * zoom, place.size * zoom)
                    val now = lerp(state.barCover, landing, at.coerceIn(0f, 1f))
                    val scale = now.width / place.width
                    transformOrigin = TransformOrigin(0f, 0f)
                    scaleX = scale
                    scaleY = scale
                    translationX = now.left
                    translationY = now.top
                    val corner = barCoverCorner.toPx() + (state.coverCorner.toPx() - barCoverCorner.toPx()) * at
                    shape = RoundedCornerShape(corner.coerceAtLeast(0f) / scale)
                    clip = true
                },
        ) { cover(side) }
    }
}
