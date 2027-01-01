package app.natki.mobile.ui.components

import androidx.activity.compose.BackHandler
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalContext
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.currentCompositionLocalContext
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlin.math.roundToInt

enum class OverlayPlace {
    /** Comes up over the lower edge and goes back under it. */
    BOTTOM,

    /** Appears where it stays. */
    MIDDLE,

    /** Opens at the corner of the button that was touched and stays there. */
    BESIDE,
}

/** Sheets and dialogs. They live here instead of where they are asked for, so they can still fold away after that is gone. */
@Stable
class Overlays(internal val backdrop: Backdrop?) {
    internal val all = mutableStateListOf<Overlay>()

    /** Something lies over the app and takes the touches. */
    val isBusy: Boolean get() = all.any { it.isWanted }

    /** One may still be on its way out. */
    val isEmpty: Boolean get() = all.isEmpty()
}

@Stable
internal class Overlay(val place: OverlayPlace, val title: String?, val touched: Rect?, onDismiss: () -> Unit, locals: CompositionLocalContext, content: @Composable () -> Unit) {
    var onDismiss by mutableStateOf(onDismiss)
    var locals by mutableStateOf(locals)
    var content by mutableStateOf(content)
    var isWanted by mutableStateOf(true)
}

val LocalOverlays = staticCompositionLocalOf { Overlays(null) }

/** Shows [content] over everything for as long as this is part of the screen. */
@Composable
fun Overlay(place: OverlayPlace, title: String?, onDismiss: () -> Unit, content: @Composable () -> Unit) {
    val overlays = LocalOverlays.current
    val locals = currentCompositionLocalContext
    val overlay = remember { Overlay(place, title, Touched.recent(), onDismiss, locals, content) }
    SideEffect {
        overlay.onDismiss = onDismiss
        overlay.locals = locals
        overlay.content = content
    }
    DisposableEffect(overlay) {
        overlays.all += overlay
        onDispose { overlay.isWanted = false }
    }
}

@Composable
fun OverlayHost(overlays: Overlays) {
    overlays.all.forEach { overlay ->
        key(overlay) { OverlayLayer(overlay, overlays.backdrop) { overlays.all -= overlay } }
    }
}

@Composable
private fun OverlayLayer(overlay: Overlay, backdrop: Backdrop?, onGone: () -> Unit) {
    val state = rememberUnfoldState()
    LaunchedEffect(overlay.isWanted) {
        if (overlay.isWanted) {
            state.open(null)
        } else {
            state.fold()
            onGone()
        }
    }
    BackHandler(enabled = overlay.isWanted) { overlay.onDismiss() }
    val isSheet = overlay.place == OverlayPlace.BOTTOM
    val button = overlay.touched.takeIf { overlay.place == OverlayPlace.BESIDE }
    val darkness = if (button != null) 0.5f else 1f
    Box(
        modifier = Modifier
            .fillMaxSize()
            .drawBehind { drawRect(Color.Black, alpha = state.shade * darkness) }
            // On its way out it no longer stands between a finger and the page
            .then(if (overlay.isWanted) Modifier.pointerInput(overlay) { detectTapGestures { overlay.onDismiss() } } else Modifier)
            .safeDrawingPadding()
            .padding(horizontal = if (isSheet) 8.dp else if (button != null) 12.dp else 24.dp, vertical = 8.dp),
        contentAlignment = if (isSheet) Alignment.BottomCenter else Alignment.Center,
    ) {
        val colors = NatkiTheme.colors
        val corners = if (button != null) MENU_CORNER else PANEL_CORNER
        val shape = RoundedCornerShape(corners)
        // Which corner of it is at the button
        var corner by remember { mutableStateOf(TransformOrigin.Center) }
        val placed = when {
            button != null -> Modifier.beside(button) { corner = it }.width(IntrinsicSize.Max).widthIn(min = 210.dp, max = 300.dp)
            isSheet -> Modifier.widthIn(max = 560.dp).fillMaxWidth()
            else -> Modifier.widthIn(max = 420.dp).fillMaxWidth()
        }
        Box(
            modifier = placed
                .onGloballyPositioned(state::put)
                .graphicsLayer {
                    val at = state.progress
                    when {
                        isSheet -> translationY = (1f - at) * (size.height + BELOW_THE_EDGE.toPx()) + state.pull
                        button != null -> {
                            transformOrigin = corner
                            scaleX = 0.5f + 0.5f * at
                            scaleY = scaleX
                            // Solid early: words over somebody's cover can't be read
                            alpha = NatkiMotion.ease(at, 0f, 0.25f)
                        }
                        else -> {
                            scaleX = 0.94f + 0.06f * at
                            scaleY = scaleX
                            alpha = NatkiMotion.ease(at, 0f, 0.7f)
                        }
                    }
                }
                .clip(shape)
                .then(if (backdrop != null) Modifier.glassOver(backdrop, corners).background(colors.glassThin) else Modifier.background(colors.panel))
                .glassRim(shape)
                .semantics { overlay.title?.let { paneTitle = it } }
                .then(if (overlay.isWanted) Modifier.pointerInput(Unit) { detectTapGestures {} } else Modifier.ignoreTouches())
                .then(if (isSheet) Modifier.pullsDown(state, overlay) else Modifier)
                .then(if (NatkiTheme.reduceMotion) Modifier else Modifier.animateContentSize(NatkiMotion.close())),
        ) {
            CompositionLocalProvider(overlay.locals) { overlay.content() }
        }
    }
}

/** Where a menu goes: under its button, above it when there is more room, and along the side of the screen the button is on. */
data class MenuSpot(val left: Float, val top: Float, val isAbove: Boolean, val isRight: Boolean) {
    companion object {
        /** All in the same coordinates, [room] is where a menu may be at all. */
        fun of(button: Rect, menu: Size, room: Rect, gap: Float): MenuSpot {
            val isRight = button.center.x > room.center.x
            val isAbove = button.bottom + gap + menu.height > room.bottom && button.top - room.top > room.bottom - button.bottom
            val left = if (isRight) button.right - menu.width else button.left
            val top = if (isAbove) button.top - gap - menu.height else button.bottom + gap
            return MenuSpot(
                left = left.coerceIn(room.left, maxOf(room.left, room.right - menu.width)),
                top = top.coerceIn(room.top, maxOf(room.top, room.bottom - menu.height)),
                isAbove = isAbove,
                isRight = isRight,
            )
        }
    }
}

private fun Modifier.beside(button: Rect, cornerAt: (TransformOrigin) -> Unit): Modifier = layout { measurable, constraints ->
    val menu = measurable.measure(constraints.copy(minWidth = 0, minHeight = 0))
    layout(constraints.maxWidth, constraints.maxHeight) {
        val origin = coordinates?.positionInWindow() ?: Offset.Zero
        val room = Rect(Offset.Zero, Size(constraints.maxWidth.toFloat(), constraints.maxHeight.toFloat()))
        val spot = MenuSpot.of(button.translate(-origin), Size(menu.width.toFloat(), menu.height.toFloat()), room, 2.dp.toPx())
        cornerAt(TransformOrigin(if (spot.isRight) 1f else 0f, if (spot.isAbove) 1f else 0f))
        menu.place(spot.left.roundToInt(), spot.top.roundToInt())
    }
}

/** Further down than the system's buttons are high, so nothing of a closed sheet is left to see. */
private val BELOW_THE_EDGE = 72.dp
private val MENU_CORNER = 20.dp
val PANEL_CORNER = 24.dp

/** A second tap on a row that has already done its work does nothing more. */
private fun Modifier.ignoreTouches(): Modifier = pointerInput(Unit) {
    awaitPointerEventScope { while (true) awaitPointerEvent(PointerEventPass.Initial).changes.forEach { it.consume() } }
}

/** The list inside scrolls first, once it is at its top the finger takes the whole sheet along. */
@Composable
private fun Modifier.pullsDown(state: UnfoldState, overlay: Overlay): Modifier {
    val flick = with(LocalDensity.current) { 700.dp.toPx() }
    val scroll = remember(state, overlay, flick) {
        object : NestedScrollConnection {
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                if (state.pull <= 0f || available.y >= 0f) return Offset.Zero
                val used = maxOf(available.y, -state.pull)
                state.drag(used)
                return Offset(0f, used)
            }

            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                if (source != NestedScrollSource.UserInput || available.y <= 0f) return Offset.Zero
                state.drag(available.y)
                return Offset(0f, available.y)
            }

            override suspend fun onPreFling(available: Velocity): Velocity {
                if (state.pull <= 0f) return Velocity.Zero
                state.release(available.y, flick) { overlay.onDismiss() }
                return available
            }
        }
    }
    return nestedScroll(scroll).draggable(
        state = rememberDraggableState(state::drag),
        orientation = Orientation.Vertical,
        onDragStopped = { velocity -> state.release(velocity, flick) { overlay.onDismiss() } },
    )
}
