package app.natki.mobile.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.VectorConverter
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitTouchSlopOrCancellation
import androidx.compose.foundation.gestures.drag
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.input.pointer.util.addPointerInputChange
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import app.natki.mobile.ui.components.IslandState
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlin.math.abs
import kotlin.math.sign
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch

/** Lyrics lie to the left of the queue, and both of them under the cover. */
enum class PlayerPanel {
    COVER, LYRICS, QUEUE;

    /** What lies where a finger going ([x], [y]) is pulling from, null when nothing does. One of the two is always 0. */
    fun beside(x: Float, y: Float): PlayerPanel? = when (this) {
        COVER -> QUEUE.takeIf { y < 0f }
        LYRICS -> if (y > 0f) COVER else QUEUE.takeIf { x < 0f }
        QUEUE -> if (y > 0f) COVER else LYRICS.takeIf { x > 0f }
    }

    /** Pressing the open panel's button folds back to the cover; pressing the other opens it. */
    fun toggle(target: PlayerPanel): PlayerPanel = if (this == target) COVER else target
}

/** What takes the cover's place in the player, and how far a finger has pulled it along. */
@Stable
internal class PlayerPages(start: PlayerPanel, private val scope: CoroutineScope) {
    var panel by mutableStateOf(start)
        private set

    /** The one before, so the new one knows from which side to come. */
    var before by mutableStateOf(start)
        private set
    private val lean = Animatable(Offset.Zero, Offset.VectorConverter)
    private var start = Offset.Zero
    private var moved = Offset.Zero
    var calm = false
    var onTurn: (from: PlayerPanel, to: PlayerPanel) -> Unit = { _, _ -> }

    /** Where the page is seen, away from its place. */
    val shift: Offset get() = lean.value
    val isPulled: Boolean get() = moved != Offset.Zero

    fun show(next: PlayerPanel) {
        if (next == panel) return
        before = panel
        panel = next
    }

    fun grab() {
        start = lean.value
        moved = Offset.Zero
    }

    fun drag(amount: Offset) {
        moved += amount
        if (calm) return
        // Heavier than the finger: the next page only comes once it is let go. Where nothing waits it hardly gives way.
        val hold = if (panel.beside(moved.x, moved.y) != null) 0.5f else 0.12f
        val to = start + moved * hold
        scope.launch(start = CoroutineStart.UNDISPATCHED) { lean.snapTo(to) }
    }

    fun release(velocity: Offset, flick: Float, far: Float) {
        val next = panel.beside(moved.x, moved.y)
        val isX = moved.x != 0f
        val isTurning = next != null && turns(if (isX) moved.x else moved.y, if (isX) velocity.x else velocity.y, flick, far)
        if (next != null && isTurning) {
            onTurn(panel, next)
            show(next)
        }
        moved = Offset.Zero
        scope.launch {
            // The next page takes a frame or two to put together. Let go of before that, this one would first spring back.
            if (isTurning) repeat(2) { withFrameNanos {} }
            lean.animateTo(Offset.Zero, if (isTurning) NatkiMotion.open() else NatkiMotion.close())
        }
    }

    companion object {
        /** A flick has to go the way the finger came. A very quick one is often called slow by Android, how far it came still tells. */
        fun turns(moved: Float, velocity: Float, flick: Float, far: Float): Boolean =
            if (abs(velocity) > flick) velocity.sign == moved.sign && abs(moved) > far / 5f else abs(moved) > far
    }
}

@Composable
internal fun rememberPlayerPages(learn: (PlayerHint) -> Unit): PlayerPages {
    val scope = rememberCoroutineScope()
    val pages = rememberSaveable(saver = Saver({ it.panel }, { PlayerPages(it, scope) })) { PlayerPages(PlayerPanel.COVER, scope) }
    val calm = NatkiTheme.reduceMotion
    val haptics = LocalHapticFeedback.current
    SideEffect {
        pages.calm = calm
        pages.onTurn = { from, to ->
            haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
            if (from == PlayerPanel.COVER && to == PlayerPanel.QUEUE) learn(PlayerHint.QUEUE)
        }
    }
    return pages
}

private val FAR = 64.dp
private val FLICK = 500.dp

/**
 * Up from the cover to the queue, sideways between lyrics and queue, down to the cover. Covers, lists and handles inside
 * take their own drags first, and what isn't wanted here is left to the [island], which closes the player.
 */
@Composable
internal fun Modifier.turnsPages(pages: PlayerPages, island: IslandState): Modifier {
    val density = LocalDensity.current
    val far = with(density) { FAR.toPx() }
    val flick = with(density) { FLICK.toPx() }
    val list = remember(pages, island, far, flick) { ListPull(pages, island, far, flick) }
    return nestedScroll(list).pointerInput(pages, island) {
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false)
            list.hasScrolled = false
            var isAcross = false
            var ahead = Offset.Zero
            val first = awaitTouchSlopOrCancellation(down.id) { change, over ->
                isAcross = isSideways(over)
                val isWanted = when {
                    !island.isFull -> false
                    isAcross -> pages.panel != PlayerPanel.COVER
                    else -> abs(over.y) > abs(over.x) && pages.panel.beside(0f, over.y) != null
                }
                if (isWanted) {
                    ahead = over
                    change.consume()
                }
            } ?: return@awaitEachGesture
            val speed = VelocityTracker()
            speed.addPointerInputChange(down)
            speed.addPointerInputChange(first)
            pages.grab()
            fun along(way: Offset) = if (isAcross) Offset(way.x, 0f) else Offset(0f, way.y)
            // A flick can be over in two or three touches, the one that gave it away is a good part of it
            pages.drag(along(ahead))
            val isWhole = drag(first.id) { change ->
                pages.drag(along(change.positionChange()))
                speed.addPointerInputChange(change)
                change.consume()
            }
            val velocity = speed.calculateVelocity()
            pages.release(if (isWhole) along(Offset(velocity.x, velocity.y)) else Offset.Zero, flick, if (isWhole) far else Float.MAX_VALUE)
        }
    }
}

/**
 * Sideways over lyrics or the queue, decided before the list inside hears of it: one that is just following the song takes
 * every touch at once, whichever way it goes.
 */
@Composable
internal fun Modifier.passesSideways(pages: PlayerPages, island: IslandState): Modifier {
    val density = LocalDensity.current
    val far = with(density) { FAR.toPx() }
    val flick = with(density) { FLICK.toPx() }
    return pointerInput(pages, island) {
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            val speed = VelocityTracker()
            speed.addPointerInputChange(down)
            var way = Offset.Zero
            var isOurs = false
            while (true) {
                val change = awaitPointerEvent(PointerEventPass.Initial).changes.firstOrNull { it.id == down.id }
                if (change == null || !change.pressed) break
                speed.addPointerInputChange(change)
                val step = change.positionChange()
                way += step
                if (isOurs) {
                    pages.drag(Offset(step.x, 0f))
                } else if (way.getDistance() > viewConfiguration.touchSlop) {
                    if (!island.isFull || pages.panel == PlayerPanel.COVER || !isSideways(way)) return@awaitEachGesture
                    isOurs = true
                    pages.grab()
                    pages.drag(Offset(way.x, 0f))
                }
                if (isOurs) change.consume()
            }
            if (isOurs) pages.release(Offset(speed.calculateVelocity().x, 0f), flick, far)
        }
    }
}

/** Reading is never quite upright, so going sideways has to be meant. */
private fun isSideways(way: Offset) = abs(way.x) > abs(way.y) * 1.5f

/** A list that was at its top when the finger came takes the page along. One that had to scroll there first stops at its top. */
private class ListPull(
    private val pages: PlayerPages,
    private val island: IslandState,
    private val far: Float,
    private val flick: Float,
) : NestedScrollConnection {
    var hasScrolled = false

    override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
        if (!pages.isPulled || available.y >= 0f || source != NestedScrollSource.UserInput) return Offset.Zero
        pages.drag(Offset(0f, available.y))
        return Offset(0f, available.y)
    }

    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
        if (source != NestedScrollSource.UserInput) return Offset.Zero
        if (consumed.y != 0f) hasScrolled = true
        if (hasScrolled || available.y <= 0f || !island.isFull || pages.panel == PlayerPanel.COVER) return Offset.Zero
        if (!pages.isPulled) pages.grab()
        pages.drag(Offset(0f, available.y))
        return Offset(0f, available.y)
    }

    override suspend fun onPreFling(available: Velocity): Velocity {
        if (!pages.isPulled) return Velocity.Zero
        pages.release(Offset(0f, available.y), flick, far)
        return available
    }
}
