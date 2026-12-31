package app.natki.mobile.ui.components

import androidx.activity.compose.BackHandler
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme

enum class OverlayPlace { BOTTOM, MIDDLE }

/** Sheets and dialogs. They live here instead of where they are asked for, so they can still fold away after that is gone. */
@Stable
class Overlays {
    internal val all = mutableStateListOf<Overlay>()

    /** Something lies over the app and takes the touches. */
    val isBusy: Boolean get() = all.any { it.isWanted }
}

@Stable
internal class Overlay(val place: OverlayPlace, val title: String?, val touched: Rect?, onDismiss: () -> Unit, locals: CompositionLocalContext, content: @Composable () -> Unit) {
    var onDismiss by mutableStateOf(onDismiss)
    var locals by mutableStateOf(locals)
    var content by mutableStateOf(content)
    var isWanted by mutableStateOf(true)
}

val LocalOverlays = staticCompositionLocalOf { Overlays() }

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
        key(overlay) { OverlayLayer(overlay) { overlays.all -= overlay } }
    }
}

@Composable
private fun OverlayLayer(overlay: Overlay, onGone: () -> Unit) {
    val state = rememberUnfoldState(least = 0.6f)
    LaunchedEffect(overlay.isWanted) {
        if (overlay.isWanted) {
            state.open(overlay.touched)
        } else {
            state.fold()
            onGone()
        }
    }
    BackHandler(enabled = overlay.isWanted) { overlay.onDismiss() }
    val isSheet = overlay.place == OverlayPlace.BOTTOM
    Box(
        modifier = Modifier
            .fillMaxSize()
            .drawBehind { drawRect(Color.Black, alpha = state.shade) }
            // On its way out it no longer stands between a finger and the page
            .then(if (overlay.isWanted) Modifier.pointerInput(overlay) { detectTapGestures { overlay.onDismiss() } } else Modifier)
            .safeDrawingPadding()
            .padding(horizontal = if (isSheet) 8.dp else 24.dp, vertical = 8.dp),
        contentAlignment = if (isSheet) Alignment.BottomCenter else Alignment.Center,
    ) {
        val colors = NatkiTheme.colors
        val shape = RoundedCornerShape(PANEL_CORNER)
        Box(
            modifier = Modifier
                .widthIn(max = if (isSheet) 560.dp else 420.dp)
                .fillMaxWidth()
                .unfold(state, PANEL_CORNER, colors.panel)
                .clip(shape)
                .background(colors.panel)
                .border(1.dp, colors.borderGlass, shape)
                .semantics { overlay.title?.let { paneTitle = it } }
                .then(if (overlay.isWanted) Modifier.pointerInput(Unit) { detectTapGestures {} } else Modifier.ignoreTouches())
                .then(if (isSheet) Modifier.pullsDown(state, overlay) else Modifier)
                .then(if (NatkiTheme.reduceMotion) Modifier else Modifier.animateContentSize(NatkiMotion.close())),
        ) {
            CompositionLocalProvider(overlay.locals) { overlay.content() }
        }
    }
}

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
