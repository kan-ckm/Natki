package app.natki.mobile.ui.components

import android.os.SystemClock
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** What a finger last went down on. Whatever opens because of it grows out of there and folds back to it. */
object Touched {
    private var bounds = Rect.Zero
    private var at = 0L

    fun note(what: LayoutCoordinates) {
        if (!what.isAttached) return
        bounds = Rect(what.positionInWindow(), what.size.toSize())
        at = SystemClock.uptimeMillis()
    }

    /** Null when it is too long ago to be the reason, an update that turns up by itself came from nowhere. */
    fun recent(): Rect? = bounds.takeIf { !it.isEmpty && SystemClock.uptimeMillis() - at < 1_500 }
}

/** One thing on its way between the place it was opened from (0) and its own place (1). */
@Stable
class UnfoldState(isOpen: Boolean, private val least: Float, private val scope: CoroutineScope) {
    private val motion = Animatable(if (isOpen) 1f else 0f, visibilityThreshold = 0.0005f)
    private val pulled = Animatable(0f)
    private var job: Job? = null
    private var flung = 0f
    private var from: Rect? = null
    private var place by mutableStateOf(Rect.Zero)
    internal var calm = false

    val progress: Float get() = motion.value

    /** How far a finger has pulled it down, in pixels. */
    val pull: Float get() = pulled.value

    /** Changes only at the very end, so what waits for it isn't drawn again at every step on the way. */
    val isFull by derivedStateOf { motion.value >= 1f }

    /** How dark it is behind it. */
    val shade: Float get() = 0.6f * progress.coerceIn(0f, 1f) * (1f - pull / place.height.coerceAtLeast(1f)).coerceIn(0f, 1f)

    suspend fun open(touched: Rect?) {
        if (progress >= 1f) return
        from = touched
        if (calm) return motion.snapTo(1f)
        // Putting it together takes a while, the movement starts after that and doesn't skip its beginning
        withFrameNanos {}
        motion.animateTo(1f, NatkiMotion.open(0.0005f))
    }

    /** Back to where it came from, or on down when a finger was already taking it there. */
    suspend fun fold() {
        job?.cancel()
        when {
            calm -> motion.snapTo(0f)
            pull > 0f -> pulled.animateTo(place.height * 1.2f, NatkiMotion.close(1f), flung)
            else -> motion.animateTo(0f, NatkiMotion.close(0.0005f))
        }
    }

    fun drag(dy: Float) {
        job?.cancel()
        val next = (pull + dy).coerceAtLeast(0f)
        scope.launch(start = CoroutineStart.UNDISPATCHED) { pulled.snapTo(next) }
    }

    fun release(velocity: Float, flick: Float, onDismiss: () -> Unit) {
        if (pull == 0f) return
        if (letsGo(pull, place.height, velocity, flick)) {
            flung = velocity
            onDismiss()
        } else {
            job = scope.launch { pulled.animateTo(0f, NatkiMotion.close(1f), velocity) }
        }
    }

    internal fun put(at: LayoutCoordinates) {
        place = Rect(at.positionInWindow(), at.size.toSize())
    }

    /** Where it is drawn right now. With nothing to come out of it grows a little on the spot. */
    internal fun frame(): Rect = IslandPath.frame(start(), place, progress)

    private fun start(): Rect = from?.let { startsAt(it, place, least) } ?: place.shrunk(0.08f)

    internal fun corner(own: Float, most: Float): Float {
        val start = if (from == null) own else minOf(start().minDimension / 2f, most)
        return (start + (own - start) * progress).coerceAtLeast(0f)
    }

    internal val home: Rect get() = place

    companion object {
        /**
         * Around what was touched, but at [least] this part of its own size: text the size of a grain only flickers.
         * A button at the edge of the screen doesn't push it over that edge.
         */
        fun startsAt(touched: Rect, place: Rect, least: Float): Rect {
            val width = maxOf(touched.width, place.width * least)
            val height = maxOf(touched.height, place.height * least)
            val left = (touched.center.x - width / 2f).coerceAtMost(maxOf(place.right, touched.right) - width).coerceAtLeast(minOf(place.left, touched.left))
            return Rect(Offset(left, touched.center.y - height / 2f), Size(width, height))
        }

        /** A flick decides by itself, otherwise a quarter of the way down is enough. */
        fun letsGo(pull: Float, height: Float, velocity: Float, flick: Float): Boolean =
            if (kotlin.math.abs(velocity) > flick) velocity > 0f else pull > height * 0.25f
    }
}

private fun Rect.shrunk(by: Float) = Rect(left + width * by / 2, top + height * by / 2, right - width * by / 2, bottom - height * by / 2)

@Composable
fun rememberUnfoldState(isOpen: Boolean = false, least: Float = 0f): UnfoldState {
    val scope = rememberCoroutineScope()
    val calm = NatkiTheme.reduceMotion
    val state = remember { UnfoldState(isOpen, least, scope) }
    SideEffect { state.calm = calm }
    return state
}

/**
 * Draws what follows in whatever shape it has on the way: first an empty piece of [ground], what is on it appears once
 * there is room for it. [corner] is the one it keeps once it is there.
 */
fun Modifier.unfold(state: UnfoldState, corner: Dp, ground: Color): Modifier = onGloballyPositioned(state::put)
    .graphicsLayer {
        val at = state.progress
        val home = state.home
        translationY = state.pull
        if (at == 1f) return@graphicsLayer
        if (home.isEmpty) {
            alpha = 0f
            return@graphicsLayer
        }
        val frame = state.frame()
        translationX = frame.left - home.left
        translationY = frame.top - home.top + state.pull
        alpha = NatkiMotion.ease(at, 0f, 0.25f)
        shape = Rounded(frame.size, state.corner(corner.toPx(), 34.dp.toPx()))
        // Past the end the spring makes it larger than its own place, clipping there would cut it off
        clip = at < 1f
    }
    .drawBehind { if (state.progress < 1f) drawRect(ground, size = state.frame().size) }
    .graphicsLayer {
        val at = state.progress
        if (at == 1f || state.home.isEmpty) return@graphicsLayer
        transformOrigin = TransformOrigin(0f, 0f)
        val scale = state.frame().width / state.home.width
        scaleX = scale
        scaleY = scale
        alpha = NatkiMotion.ease(at, 0.1f, 0.6f)
    }

/** A page over the one it was opened from, which stays as it was underneath. [page] is still shown while it folds away. */
@Composable
fun <T : Any> UnfoldingPage(page: T?, state: UnfoldState, content: @Composable (T) -> Unit) {
    var last by remember { mutableStateOf(page) }
    if (page != null) last = page
    LaunchedEffect(page == null) {
        if (page != null) {
            state.open(Touched.recent())
        } else if (last != null) {
            state.fold()
            last = null
        }
    }
    val shown = last ?: return
    Box(modifier = Modifier.fillMaxSize().drawBehind { drawRect(Color.Black, alpha = state.shade) }) {
        // A tap between the rows must not reach the page underneath
        val catching = if (page != null) Modifier.pointerInput(Unit) { detectTapGestures {} } else Modifier
        Box(modifier = Modifier.fillMaxSize().unfold(state, 0.dp, NatkiTheme.colors.canvas).then(catching)) { content(shown) }
    }
}
