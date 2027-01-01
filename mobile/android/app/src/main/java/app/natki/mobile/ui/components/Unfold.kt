package app.natki.mobile.ui.components

import android.os.SystemClock
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.node.DelegatableNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.TraversableNode
import androidx.compose.ui.node.requireLayoutCoordinates
import androidx.compose.ui.node.traverseDescendants
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import java.lang.ref.WeakReference
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch

/** What a finger last went down on. Whatever opens because of it grows out of there and folds back to it. */
object Touched {
    private var bounds = Rect.Zero
    private var cover: Rect? = null
    private var origin: Origin? = null
    private var at = 0L

    /** [cover] is the picture on it, if there is one. */
    fun note(what: LayoutCoordinates, cover: LayoutCoordinates?) {
        if (!what.isAttached) return
        bounds = what.inWindow()
        this.cover = cover?.takeIf { it.isAttached }?.inWindow()
        origin = Origin(what, cover)
        at = SystemClock.uptimeMillis()
    }

    /** Null when it is too long ago to be the reason, an update that turns up by itself came from nowhere. */
    fun recent(): Rect? = bounds.takeIf { !it.isEmpty && SystemClock.uptimeMillis() - at < 1_500 }

    fun recentCover(): Rect? = cover.takeIf { recent() != null }

    fun recentOrigin(): Origin? = origin.takeIf { recent() != null }
}

/** The thing something was opened from. By the time it closes again that may have moved, or be gone. */
class Origin(what: LayoutCoordinates, cover: LayoutCoordinates?) {
    // Weak, or the last touch would hold on to a screen that is long closed
    private val what = WeakReference(what)
    private val cover = WeakReference(cover)

    /** Null once it is no longer on the page. */
    fun place(): Rect? = what.get()?.seen()

    fun coverPlace(): Rect? = cover.get()?.seen()

    private fun LayoutCoordinates.seen(): Rect? = takeIf { it.isAttached && !it.boundsInWindow().isEmpty }?.inWindow()
}

private fun LayoutCoordinates.inWindow() = Rect(positionInWindow(), size.toSize())

private object CoverKey

private class CoverNode : Modifier.Node(), TraversableNode {
    override val traverseKey: Any = CoverKey
}

private data object CoverElement : ModifierNodeElement<CoverNode>() {
    override fun create() = CoverNode()
    override fun update(node: CoverNode) = Unit
}

/** Marks a picture that can fly to the page it opens. Goes first, before its size. */
fun Modifier.isCover(): Modifier = this then CoverElement

/** The picture on whatever was pressed. */
internal fun DelegatableNode.coverInside(): LayoutCoordinates? {
    var found: LayoutCoordinates? = null
    traverseDescendants(CoverKey) { node: TraversableNode ->
        found = node.requireLayoutCoordinates()
        TraversableNode.Companion.TraverseDescendantsAction.CancelTraversal
    }
    return found
}

/** One thing on its way between the place it was opened from (0) and its own place (1). */
@Stable
class UnfoldState(isOpen: Boolean, private val scope: CoroutineScope) {
    private val motion = Animatable(if (isOpen) 1f else 0f, visibilityThreshold = 0.0005f)
    private val pulled = Animatable(0f)
    private val faded = Animatable(0f)
    private var job: Job? = null
    private var flung = 0f
    private var origin: Origin? = null
    private var from: Rect? = null
    private var coverFrom: Rect? = null
    internal var inside: LayoutCoordinates? = null
    internal var landing: LayoutCoordinates? = null
    private var place by mutableStateOf(Rect.Zero)
    internal var calm = false

    val progress: Float get() = motion.value

    /** How far a finger has pulled it down, in pixels. */
    val pull: Float get() = pulled.value

    /** Less than 1 only while it goes without having a place to go to. */
    internal val alpha: Float get() = 1f - faded.value

    /** Changes only at the very end, so what waits for it isn't drawn again at every step on the way. */
    val isFull by derivedStateOf { motion.value >= 1f && faded.value == 0f }

    /** How dark it is behind it. */
    val shade: Float get() = 0.6f * progress.coerceIn(0f, 1f) * (1f - pull / place.height.coerceAtLeast(1f)).coerceIn(0f, 1f)

    suspend fun open(touched: Rect?, cover: Rect? = null, origin: Origin? = null) {
        if (alpha < 1f) {
            motion.snapTo(0f)
            faded.snapTo(0f)
        }
        if (progress >= 1f) return
        this.origin = origin
        from = touched
        coverFrom = cover
        if (calm) return motion.snapTo(1f)
        // Putting it together takes a while, the movement starts after that and doesn't skip its beginning
        withFrameNanos {}
        motion.animateTo(1f, NatkiMotion.open(0.0005f))
    }

    /**
     * Back to where it came from, or on down when a finger was already taking it there. When the place it came from is gone,
     * or [isElsewhere] because another page is shown now, it only fades: it would land on something that isn't its own.
     */
    suspend fun fold(isElsewhere: Boolean = false) {
        job?.cancel()
        val home = origin
        when {
            calm -> motion.snapTo(0f)
            pull > 0f -> pulled.animateTo(place.height * 1.2f, NatkiMotion.close(1f), flung)
            isElsewhere || (home != null && home.place() == null) -> fade()
            else -> {
                // A playlist that was just played may have moved to the front of the list
                if (home != null && progress >= 1f) {
                    from = home.place()
                    if (coverFrom != null) coverFrom = home.coverPlace()
                }
                if (!returns(home)) fade()
            }
        }
    }

    /** False when its place went away meanwhile, as that of a playlist that is being deleted. */
    private suspend fun returns(home: Origin?): Boolean = coroutineScope {
        val way = launch { motion.animateTo(0f, NatkiMotion.close(0.0005f)) }
        while (home != null && way.isActive) {
            withFrameNanos {}
            if (home.place() == null) {
                way.cancelAndJoin()
                return@coroutineScope false
            }
        }
        true
    }

    private suspend fun fade() {
        faded.animateTo(1f, NatkiMotion.gone())
        motion.snapTo(0f)
        faded.snapTo(0f)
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

    private fun start(): Rect = from ?: place.shrunk(0.08f)

    internal fun corner(own: Float, most: Float): Float {
        val start = if (from == null) own else minOf(start().minDimension / 2f, most)
        return (start + (own - start) * progress).coerceAtLeast(0f)
    }

    internal val home: Rect get() = place

    /** Where the cover is on its way between what was touched and its place on the page; null while it is just part of the page. */
    internal fun flyingCover(): Rect? {
        val at = progress
        val start = coverFrom ?: return null
        if (at >= 1f || pull > 0f) return null
        val end = landingPlace() ?: return null
        return lerp(start, end, at)
    }

    internal fun landingPlace(): Rect? {
        val page = inside?.takeIf { it.isAttached } ?: return null
        val cover = landing?.takeIf { it.isAttached } ?: return null
        // Measured within the page, which itself is still drawn small somewhere else
        return page.localBoundingBoxOf(cover, clipBounds = false).translate(place.topLeft)
    }

    companion object {
        /** A flick decides by itself, otherwise a quarter of the way down is enough. */
        fun letsGo(pull: Float, height: Float, velocity: Float, flick: Float): Boolean =
            if (kotlin.math.abs(velocity) > flick) velocity > 0f else pull > height * 0.25f
    }
}

private fun Rect.shrunk(by: Float) = Rect(left + width * by / 2, top + height * by / 2, right - width * by / 2, bottom - height * by / 2)

@Composable
fun rememberUnfoldState(isOpen: Boolean = false): UnfoldState {
    val scope = rememberCoroutineScope()
    val calm = NatkiTheme.reduceMotion
    val state = remember { UnfoldState(isOpen, scope) }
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

private val LocalUnfold = staticCompositionLocalOf<UnfoldState?> { null }

/** The place on a page that the touched cover flies to. Until it is there the page leaves it empty. */
@Composable
fun Modifier.coverLandsHere(): Modifier {
    val page = LocalUnfold.current ?: return this
    DisposableEffect(page) { onDispose { page.landing = null } }
    return onGloballyPositioned { page.landing = it }.graphicsLayer { alpha = if (page.flyingCover() == null) 1f else 0f }
}

/**
 * A page over the one it was opened from, which stays as it was underneath. [page] is still shown while it folds away.
 * [cover] draws the one that flies between the two, as large as the page has it. [on] is where in the app it is opened,
 * for a page that can be left by going somewhere else. [onGone] hears when nothing of it is left.
 */
@Composable
fun <T : Any> UnfoldingPage(
    page: T?,
    state: UnfoldState,
    on: Any? = null,
    cover: (@Composable (T) -> Unit)? = null,
    onGone: () -> Unit = {},
    content: @Composable (T) -> Unit,
) {
    var last by remember { mutableStateOf(page) }
    var openedOn by remember { mutableStateOf(on) }
    if (page != null) {
        last = page
        openedOn = on
    }
    LaunchedEffect(page == null) {
        if (page != null) {
            state.open(Touched.recent(), Touched.recentCover().takeIf { cover != null }, Touched.recentOrigin())
        } else if (last != null) {
            state.fold(isElsewhere = openedOn != on)
            last = null
            onGone()
        }
    }
    val shown = last ?: return
    Box(modifier = Modifier.fillMaxSize().graphicsLayer { alpha = state.alpha }.drawBehind { drawRect(Color.Black, alpha = state.shade) }) {
        // A tap between the rows must not reach the page underneath
        val catching = if (page != null) Modifier.pointerInput(Unit) { detectTapGestures {} } else Modifier
        Box(modifier = Modifier.fillMaxSize().unfold(state, 0.dp, NatkiTheme.colors.canvas).onGloballyPositioned { state.inside = it }.then(catching)) {
            CompositionLocalProvider(LocalUnfold provides state) { content(shown) }
        }
        if (cover != null && !state.isFull) {
            Box(
                Modifier.clearAndSetSemantics {}.graphicsLayer {
                    val now = state.flyingCover()
                    alpha = if (now == null) 0f else 1f
                    if (now == null) return@graphicsLayer
                    transformOrigin = TransformOrigin(0f, 0f)
                    translationX = now.left - state.home.left
                    translationY = now.top - state.home.top
                    scaleX = now.width / size.width
                    scaleY = now.height / size.height
                },
            ) { cover(shown) }
        }
    }
}
