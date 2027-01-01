package app.natki.mobile.ui.components

import androidx.compose.animation.core.VisibilityThreshold
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.grid.LazyGridItemScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import app.natki.mobile.R
import app.natki.mobile.core.Track
import app.natki.mobile.ui.ArtworkBox
import app.natki.mobile.ui.Glyph
import app.natki.mobile.ui.GlyphButton
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlinx.coroutines.flow.map

data class Keyed<T>(val key: String, val item: T)

/** The same song can be in a queue twice, so its place among its copies is part of the key. */
fun keyed(tracks: List<Track>): List<Keyed<Track>> {
    val seen = HashMap<String, Int>()
    return tracks.map { track ->
        val copy = seen.merge(track.id, 1, Int::plus)
        Keyed("${track.id}#$copy", track)
    }
}

/** Rows being dragged into another order. The list moves under the finger, [onMoved] hears of it once, at the end. */
@Stable
class RowOrder<T> internal constructor(start: List<Keyed<T>>, private val list: LazyListState, private val onMoved: (Int, Int) -> Unit) {
    val rows = mutableStateListOf<Keyed<T>>().apply { addAll(start) }
    internal var held by mutableStateOf<String?>(null)
        private set
    internal var offset by mutableFloatStateOf(0f)
        private set
    private var from = 0
    /** How many items the list has above these rows. */
    private var above = 0

    fun indexOf(key: String): Int = rows.indexOfFirst { it.key == key }

    internal fun pickUp(key: String) {
        val item = list.layoutInfo.visibleItemsInfo.firstOrNull { it.key == key } ?: return
        from = indexOf(key)
        above = item.index - from
        offset = 0f
        held = key
    }

    internal fun drag(by: Float) {
        offset += by
        settle()
    }

    internal fun drop() {
        val key = held ?: return
        held = null
        offset = 0f
        val to = indexOf(key)
        if (to >= 0 && to != from) onMoved(from, to)
    }

    internal fun step(index: Int, by: Int) {
        val to = index + by
        if (index !in rows.indices || to !in rows.indices) return
        rows.add(to, rows.removeAt(index))
        onMoved(index, to)
    }

    /** Scrolls while a row is held at the edge of the list. */
    internal suspend fun followEdges(edge: Float) {
        while (true) {
            withFrameNanos { }
            val key = held ?: return
            val info = list.layoutInfo
            val item = info.visibleItemsInfo.firstOrNull { it.key == key } ?: continue
            val top = item.offset + offset
            val past = when {
                top < info.viewportStartOffset + edge -> top - (info.viewportStartOffset + edge)
                top + item.size > info.viewportEndOffset - info.afterContentPadding - edge ->
                    top + item.size - (info.viewportEndOffset - info.afterContentPadding - edge)
                else -> 0f
            }
            if (past == 0f) continue
            offset += list.scrollBy((past * 0.2f).coerceIn(-edge / 4f, edge / 4f))
            settle()
        }
    }

    private fun settle() {
        val key = held ?: return
        val items = list.layoutInfo.visibleItemsInfo
        val item = items.firstOrNull { it.key == key } ?: return
        val now = indexOf(key)
        // The last move has not been laid out yet
        if (item.index - above != now) return
        val middle = item.offset + offset + item.size / 2f
        val other = items.firstOrNull {
            it.key != key && it.index - above in rows.indices && middle >= it.offset && middle <= it.offset + it.size
        } ?: return
        val to = other.index - above
        val place = if (to > now) other.offset + other.size - item.size else other.offset
        // The list holds on to its first row, which would scroll it along with a move there
        if (item.index == list.firstVisibleItemIndex || other.index == list.firstVisibleItemIndex) {
            list.requestScrollToItem(list.firstVisibleItemIndex, list.firstVisibleItemScrollOffset)
        }
        rows.add(to, rows.removeAt(now))
        offset += item.offset - place
    }
}

@Composable
fun rememberRowOrder(tracks: List<Track>, list: LazyListState, onMoved: (Int, Int) -> Unit): RowOrder<Track> =
    rememberRowOrder(tracks, ::keyed, list, onMoved)

@Composable
fun <T> rememberRowOrder(items: List<T>, keyed: (List<T>) -> List<Keyed<T>>, list: LazyListState, onMoved: (Int, Int) -> Unit): RowOrder<T> {
    val moved by rememberUpdatedState(onMoved)
    val order = remember(items, list) { RowOrder(keyed(items), list) { from, to -> moved(from, to) } }
    val edge = with(LocalDensity.current) { 56.dp.toPx() }
    LaunchedEffect(order, order.held) { if (order.held != null) order.followEdges(edge) }
    return order
}

/** Rows make room and close up again like everything else. */
@Composable
fun LazyItemScope.stepsAside(): Modifier =
    if (NatkiTheme.reduceMotion) Modifier else Modifier.animateItem(placementSpec = NatkiMotion.close(IntOffset.VisibilityThreshold))

@Composable
fun LazyGridItemScope.stepsAside(): Modifier =
    if (NatkiTheme.reduceMotion) Modifier else Modifier.animateItem(placementSpec = NatkiMotion.close(IntOffset.VisibilityThreshold))

fun LazyListScope.editRows(order: RowOrder<Track>, onRemove: (Int, Track) -> Unit) {
    items(order.rows, key = { it.key }) { row -> EditRow(row, order, onRemove) }
}

/** How a row looks and moves while the rows are put in order; a screen reader gets the same as two actions. */
@Composable
fun LazyItemScope.draggedRow(order: RowOrder<*>, key: String): Modifier {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val held = order.held == key
    val placed = if (held) Modifier.zIndex(1f).graphicsLayer { translationY = order.offset } else stepsAside()
    return placed
        .fillMaxWidth()
        .clip(RoundedCornerShape(12.dp))
        .background(if (held) colors.surfaceHover else colors.canvas.copy(alpha = 0f))
        .semantics {
            customActions = listOf(
                CustomAccessibilityAction(strings.moveUp) { order.step(order.indexOf(key), -1); true },
                CustomAccessibilityAction(strings.moveDown) { order.step(order.indexOf(key), 1); true },
            )
        }
}

@Composable
fun DragHandle(order: RowOrder<*>, key: String) {
    val haptics = LocalHapticFeedback.current
    Box(
        modifier = Modifier
            .size(48.dp)
            .pointerInput(order, key) {
                detectDragGestures(
                    onDragStart = {
                        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                        order.pickUp(key)
                    },
                    onDrag = { change, amount ->
                        change.consume()
                        order.drag(amount.y)
                    },
                    onDragEnd = order::drop,
                    onDragCancel = order::drop,
                )
            },
        contentAlignment = Alignment.Center,
    ) {
        Glyph(R.drawable.ic_list, NatkiTheme.strings.screens.dragToReorder, NatkiTheme.colors.textSecondary, 18.dp)
    }
}

@Composable
private fun LazyItemScope.EditRow(row: Keyed<Track>, order: RowOrder<Track>, onRemove: (Int, Track) -> Unit) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    Row(
        modifier = draggedRow(order, row.key)
            .padding(vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphButton(R.drawable.ic_close, strings.delete, { onRemove(order.indexOf(row.key), row.item) }, tint = colors.errorText, size = 15.dp)
        ArtworkBox(url = row.item.thumbnail, size = 46.dp, cornerRadius = 8.dp)
        Column(modifier = Modifier.weight(1f).padding(start = 12.dp)) {
            Text(
                text = row.item.title,
                color = colors.textPrimary,
                fontSize = 14.5.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = row.item.artist.ifBlank { strings.unknownArtist },
                color = colors.textSecondary,
                fontSize = 13.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        DragHandle(order, row.key)
    }
}
