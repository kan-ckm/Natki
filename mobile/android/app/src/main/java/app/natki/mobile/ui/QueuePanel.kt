package app.natki.mobile.ui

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
import androidx.compose.foundation.lazy.itemsIndexed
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
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.editRows
import app.natki.mobile.ui.components.fadeEdges
import app.natki.mobile.ui.components.rememberRowOrder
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
    val list = rememberLazyListState()
    val isEditing = editing && upcoming.isNotEmpty()

    Column(modifier = modifier) {
        Row(modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = strings.upNextSection,
                style = NatkiTypography.display(18f, colors.textPrimary),
                modifier = Modifier.weight(1f),
            )
            if (isEditing) {
                NatkiPill(onClick = actions.clearUpcoming, label = strings.clear)
                Spacer(Modifier.width(8.dp))
            } else if (playback.queue.isNotEmpty()) {
                GlyphButton(R.drawable.ic_playlist_add, strings.saveQueueAsPlaylist, { saving = true })
            }
            if (upcoming.isNotEmpty()) {
                NatkiPill(
                    onClick = { editing = !editing },
                    label = if (editing) strings.screens.done else strings.screens.edit,
                    tone = if (editing) PillTone.MAIN else PillTone.QUIET,
                )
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
                if (isEditing) {
                    editRows(order) { index, _ -> actions.removeFromQueue(upcomingStart + index) }
                } else {
                    itemsIndexed(order.rows, key = { _, row -> row.key }) { index, row ->
                        QueueRow(row.track, onPlay = { actions.jumpTo(upcomingStart + index) })
                    }
                }
            }
        }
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

@Composable
private fun QueueRow(track: Track, onPlay: () -> Unit) {
    CoverRow(title = track.title, detail = track.artist.ifBlank { NatkiTheme.strings.unknownArtist }, onClick = onPlay) {
        ArtworkBox(url = track.thumbnail, size = 46.dp, cornerRadius = 8.dp)
    }
}
