package app.natki.mobile.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import app.natki.mobile.R
import app.natki.mobile.core.Track
import app.natki.mobile.playback.PlaybackUiState
import app.natki.mobile.ui.components.DragHandle
import app.natki.mobile.ui.components.Keyed
import app.natki.mobile.ui.components.NatkiDialog
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.RowOrder
import app.natki.mobile.ui.components.Swap
import app.natki.mobile.ui.components.draggedRow
import app.natki.mobile.ui.components.fadeEdges
import app.natki.mobile.ui.components.rememberRowOrder
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography

/** The songs still to come. One tap plays, moving and removing wait behind the edit button. */
@Composable
fun QueuePanel(playback: PlaybackUiState, actions: PlayerActions, modifier: Modifier = Modifier) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val upcomingStart = playback.currentIndex + 1
    val upcoming = remember(playback.queue, upcomingStart) { playback.queue.drop(upcomingStart) }
    var editing by remember { mutableStateOf(false) }
    var saving by remember { mutableStateOf(false) }
    var clearing by remember { mutableStateOf(false) }
    val list = rememberLazyListState()
    val isEditing = editing && upcoming.isNotEmpty()

    Column(modifier = modifier) {
        Row(modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = strings.upNextSection,
                style = NatkiTypography.display(18f, colors.textPrimary),
                modifier = Modifier.weight(1f),
            )
            Swap(isEditing, align = Alignment.CenterEnd) { isOn ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    if (isOn) {
                        NatkiPill(onClick = { clearing = true }, label = strings.screens.clearAll, icon = R.drawable.ic_trash)
                        Spacer(Modifier.width(8.dp))
                        NatkiPill(onClick = { editing = false }, label = strings.screens.done, tone = PillTone.MAIN)
                    } else {
                        if (playback.queue.isNotEmpty()) GlassDisc(R.drawable.ic_playlist_add, strings.saveQueueAsPlaylist, { saving = true })
                        if (upcoming.isNotEmpty()) ToolChip(R.drawable.ic_select, strings.screens.edit) { editing = true }
                    }
                }
            }
        }
        if (upcoming.isEmpty()) {
            PlanetNote(title = strings.queueEmpty)
        } else {
            val order = rememberRowOrder(upcoming, list) { from, to -> actions.moveInQueue(upcomingStart + from, upcomingStart + to) }
            LazyColumn(
                state = list,
                modifier = Modifier.fillMaxSize().fadeEdges(16.dp),
                contentPadding = PaddingValues(vertical = 12.dp),
            ) {
                items(order.rows, key = { it.key }) { row ->
                    QueueRow(
                        row = row,
                        order = order,
                        isEditing = isEditing,
                        onPlay = { actions.jumpTo(upcomingStart + order.indexOf(row.key)) },
                        onRemove = { actions.removeFromQueue(upcomingStart + order.indexOf(row.key)) },
                    )
                }
            }
        }
    }

    if (clearing) {
        NatkiDialog(
            title = strings.screens.clearQueueTitle(upcoming.size),
            onDismiss = { clearing = false },
            confirm = strings.screens.clearAll,
            onConfirm = {
                clearing = false
                editing = false
                actions.clearUpcoming()
            },
            danger = true,
            dismiss = strings.screens.keepIt,
        ) {}
    }
    if (saving) {
        NameDialog(
            title = strings.saveQueueTitle,
            initial = strings.queueDefaultName(playback.currentTrack?.title.orEmpty()),
            confirm = strings.create,
            onConfirm = { actions.saveQueue(it, playback.queue) },
        ) { saving = false }
    }
}

/** The same row either way, what edits it moves in on both sides. */
@Composable
private fun LazyItemScope.QueueRow(row: Keyed<Track>, order: RowOrder<Track>, isEditing: Boolean, onPlay: () -> Unit, onRemove: () -> Unit) {
    val strings = NatkiTheme.strings
    val calm = NatkiTheme.reduceMotion
    val track = row.item.shown()
    val comes = if (calm) EnterTransition.None else fadeIn(tween(NatkiMotion.TOGGLE_MS)) + expandHorizontally(NatkiMotion.close())
    val goes = if (calm) ExitTransition.None else fadeOut(tween(NatkiMotion.MICRO_MS)) + shrinkHorizontally(NatkiMotion.close())
    CoverRow(
        title = track.title,
        detail = track.artist.ifBlank { strings.unknownArtist },
        modifier = draggedRow(order, row.key),
        onClick = onPlay.takeIf { !isEditing },
        trailing = { Box { AnimatedVisibility(isEditing, enter = comes, exit = goes, label = "handle") { DragHandle(order, row.key) } } },
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            AnimatedVisibility(isEditing, enter = comes, exit = goes, label = "remove") {
                GlyphButton(R.drawable.ic_minus_circle, strings.delete, onRemove, tint = NatkiTheme.colors.errorText, size = 20.dp)
            }
            ArtworkBox(url = track.thumbnail, size = 46.dp, cornerRadius = 8.dp)
        }
    }
}
