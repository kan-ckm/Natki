package app.natki.mobile.ui.components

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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.DragHandle
import androidx.compose.material.icons.outlined.RemoveCircleOutline
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import app.natki.mobile.core.Track
import app.natki.mobile.ui.ArtworkBox
import app.natki.mobile.ui.theme.NatkiTheme

/** The same song can be in a queue twice, so its place among its copies is part of the key. */
data class KeyedTrack(val key: String, val track: Track)

fun keyed(tracks: List<Track>): List<KeyedTrack> {
    val seen = HashMap<String, Int>()
    return tracks.map { track ->
        val copy = seen.merge(track.id, 1, Int::plus)
        KeyedTrack("${track.id}#$copy", track)
    }
}

/** Songs being dragged into another order. The list moves under the finger, [onMoved] hears of it once, at the end. */
@Stable
class RowOrder internal constructor(tracks: List<Track>, private val list: LazyListState, private val onMoved: (Int, Int) -> Unit) {
    val rows = mutableStateListOf<KeyedTrack>().apply { addAll(keyed(tracks)) }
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
fun rememberRowOrder(tracks: List<Track>, list: LazyListState, onMoved: (Int, Int) -> Unit): RowOrder {
    val moved by rememberUpdatedState(onMoved)
    val order = remember(tracks, list) { RowOrder(tracks, list) { from, to -> moved(from, to) } }
    val edge = with(LocalDensity.current) { 56.dp.toPx() }
    LaunchedEffect(order, order.held) { if (order.held != null) order.followEdges(edge) }
    return order
}

fun LazyListScope.editRows(order: RowOrder, onRemove: (Int, Track) -> Unit) {
    items(order.rows, key = { it.key }) { row -> EditRow(row, order, onRemove) }
}

@Composable
private fun LazyItemScope.EditRow(row: KeyedTrack, order: RowOrder, onRemove: (Int, Track) -> Unit) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val haptics = LocalHapticFeedback.current
    val held = order.held == row.key
    val placed = when {
        held -> Modifier.zIndex(1f).graphicsLayer { translationY = order.offset }
        NatkiTheme.reduceMotion -> Modifier
        else -> Modifier.animateItem()
    }
    Row(
        modifier = placed
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(if (held) colors.surfaceHover else colors.canvas.copy(alpha = 0f))
            .semantics {
                customActions = listOf(
                    CustomAccessibilityAction(strings.moveUp) { order.step(order.indexOf(row.key), -1); true },
                    CustomAccessibilityAction(strings.moveDown) { order.step(order.indexOf(row.key), 1); true },
                )
            }
            .padding(vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(onClick = { onRemove(order.indexOf(row.key), row.track) }, modifier = Modifier.size(48.dp)) {
            Icon(
                imageVector = Icons.Outlined.RemoveCircleOutline,
                contentDescription = strings.delete,
                tint = colors.errorText,
                modifier = Modifier.size(20.dp),
            )
        }
        ArtworkBox(url = row.track.thumbnail, size = 44.dp, cornerRadius = 8.dp)
        Column(modifier = Modifier.weight(1f).padding(start = 12.dp)) {
            Text(
                text = row.track.title,
                color = colors.textPrimary,
                fontSize = 14.sp,
                fontWeight = FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = row.track.artist.ifBlank { strings.unknownArtist },
                color = colors.textSecondary,
                fontSize = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Box(
            modifier = Modifier
                .size(48.dp)
                .pointerInput(order, row.key) {
                    detectDragGestures(
                        onDragStart = {
                            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                            order.pickUp(row.key)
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
            Icon(
                imageVector = Icons.Outlined.DragHandle,
                contentDescription = strings.screens.dragToReorder,
                tint = colors.textSecondary,
                modifier = Modifier.size(22.dp),
            )
        }
    }
}
