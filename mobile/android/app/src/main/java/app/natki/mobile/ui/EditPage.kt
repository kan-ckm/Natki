package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import app.natki.mobile.R
import app.natki.mobile.ui.components.DragHandle
import app.natki.mobile.ui.components.Keyed
import app.natki.mobile.ui.components.arrives
import app.natki.mobile.ui.components.draggedRow
import app.natki.mobile.ui.components.rememberArrival
import app.natki.mobile.ui.components.rememberRowOrder
import app.natki.mobile.ui.theme.NatkiTheme

/** Several at once, and any of them to another place: the rest of the page is away meanwhile. */
@Composable
fun <T> EditPage(
    items: List<T>,
    keyed: (List<T>) -> List<Keyed<T>>,
    isCovered: Boolean,
    done: () -> Unit,
    move: (from: Int, to: Int) -> Unit,
    tools: @Composable (chosen: List<T>) -> Unit,
    row: @Composable (item: T, modifier: Modifier, pick: () -> Unit, trailing: @Composable () -> Unit) -> Unit,
) {
    val strings = NatkiTheme.strings
    var picked by remember { mutableStateOf(emptySet<String>()) }
    val list = rememberLazyListState()
    val order = rememberRowOrder(items, keyed, list, move)
    val chosen = order.rows.filter { it.key in picked }.map { it.item }
    val arrival = rememberArrival()
    BackHandler(enabled = !isCovered, onBack = done)
    LaunchedEffect(items.isEmpty()) { if (items.isEmpty()) done() }

    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = TEXT_EDGE, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            PageTitle(if (chosen.isEmpty()) strings.screens.edit else strings.screens.chosen(chosen.size), Modifier.weight(1f))
            NatkiPill(done, label = strings.screens.done, tone = PillTone.MAIN)
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = TEXT_EDGE).padding(bottom = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val isAll = chosen.size == items.size
            NatkiPill(
                onClick = { picked = if (isAll) emptySet() else order.rows.mapTo(HashSet()) { it.key } },
                label = if (isAll) strings.downloads.selectNone else strings.downloads.selectAll,
                icon = R.drawable.ic_select,
            )
            Spacer(Modifier.weight(1f))
            tools(chosen)
        }
        SongList(list) {
            items(order.rows, key = { it.key }) { (key, item) ->
                val isPicked = key in picked
                row(item, draggedRow(order, key).picks(isPicked), { picked = if (isPicked) picked - key else picked + key }) {
                    Row(Modifier.arrives(arrival), verticalAlignment = Alignment.CenterVertically) {
                        PickMark(isPicked)
                        DragHandle(order, key)
                    }
                }
            }
        }
    }
}
