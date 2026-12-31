package app.natki.mobile.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.PlaylistAdd
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.core.Track
import app.natki.mobile.playback.PlaybackUiState
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.editRows
import app.natki.mobile.ui.components.fadeEdges
import app.natki.mobile.ui.components.rememberRowOrder
import app.natki.mobile.ui.theme.NatkiTheme

/** The songs still to come. One tap plays, moving and removing wait behind the edit button. */
@Composable
fun QueuePanel(playback: PlaybackUiState, actions: PlayerActions, modifier: Modifier = Modifier) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val upcomingStart = playback.currentIndex + 1
    val upcoming = remember(playback.queue, upcomingStart) { playback.queue.drop(upcomingStart) }
    var editing by remember { mutableStateOf(false) }
    var savingAs by remember { mutableStateOf<String?>(null) }
    val list = rememberLazyListState()
    val isEditing = editing && upcoming.isNotEmpty()

    Column(modifier = modifier) {
        Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = strings.upNextSection,
                color = colors.textPrimary,
                fontSize = 15.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.weight(1f),
            )
            if (isEditing) {
                TextButton(onClick = actions.clearUpcoming) { Text(strings.clearUpcoming, color = colors.textSecondary, fontSize = 13.sp) }
            } else if (playback.queue.isNotEmpty()) {
                IconButton(
                    onClick = { savingAs = strings.queueDefaultName(playback.currentTrack?.title.orEmpty()) },
                    modifier = Modifier.size(48.dp),
                ) {
                    Icon(Icons.AutoMirrored.Outlined.PlaylistAdd, contentDescription = strings.saveQueueAsPlaylist, tint = colors.textSecondary)
                }
            }
            if (upcoming.isNotEmpty()) {
                TextButton(onClick = { editing = !editing }) {
                    Text(if (editing) strings.screens.done else strings.screens.edit, color = colors.accent, fontSize = 13.sp)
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

    savingAs?.let { name ->
        AlertDialog(
            onDismissRequest = { savingAs = null },
            containerColor = colors.surface,
            title = { Text(strings.saveQueueTitle, color = colors.textPrimary) },
            text = {
                OutlinedTextField(
                    value = name,
                    onValueChange = { savingAs = it },
                    singleLine = true,
                    placeholder = { Text(strings.playlistNamePlaceholder, color = colors.textTertiary) },
                    modifier = Modifier.fillMaxWidth().imePadding(),
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    actions.saveQueue(name, playback.queue)
                    savingAs = null
                }) {
                    Text(strings.create, color = colors.accent)
                }
            },
            dismissButton = {
                TextButton(onClick = { savingAs = null }) { Text(strings.cancel, color = colors.textSecondary) }
            },
        )
    }
}

@Composable
private fun QueueRow(track: Track, onPlay: () -> Unit) {
    val colors = NatkiTheme.colors
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .clickable(onClick = onPlay)
            .padding(vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ArtworkBox(url = track.thumbnail, size = 44.dp, cornerRadius = 8.dp)
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = track.title,
                color = colors.textPrimary,
                fontSize = 14.sp,
                fontWeight = FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = track.artist.ifBlank { NatkiTheme.strings.unknownArtist },
                color = colors.textSecondary,
                fontSize = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
