package app.natki.mobile.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Link
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.PlayArrow
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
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
import androidx.compose.foundation.background
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.ui.components.DropletStyle
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.theme.NatkiTheme

private enum class LibraryFilter {
    LIKED,
    PLAYLISTS,
    RECENT,
    DOWNLOADS,
}

@Composable
fun LibraryScreen(
    state: NatkiUiState,
    currentTrackId: String?,
    onPlayQueue: (List<Track>, Int) -> Unit,
    onOpenLiked: () -> Unit,
    onOpenPlaylist: (UserPlaylist) -> Unit,
    onToggleLike: (Track) -> Unit,
    onAddToPlaylist: (Track) -> Unit,
    onPlayNext: (Track) -> Unit,
    onAddToQueue: (Track) -> Unit,
    onCreatePlaylist: (String) -> Unit,
    onImportLink: () -> Unit,
    onDeletePlaylist: (String) -> Unit,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings

    var filter by remember { mutableStateOf(LibraryFilter.LIKED) }
    var showCreateDialog by remember { mutableStateOf(false) }
    var newPlaylistName by remember { mutableStateOf("") }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 16.dp),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 12.dp, bottom = 10.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = strings.libraryTitle,
                color = colors.textPrimary,
                fontSize = 26.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = (-0.5).sp,
            )
            Row {
                IconButton(onClick = onImportLink, modifier = Modifier.size(48.dp)) {
                    Icon(
                        imageVector = Icons.Outlined.Link,
                        contentDescription = strings.importLink.action,
                        tint = colors.textPrimary,
                    )
                }
                IconButton(onClick = { showCreateDialog = true }, modifier = Modifier.size(48.dp)) {
                    Icon(
                        imageVector = Icons.Outlined.Add,
                        contentDescription = strings.newPlaylist,
                        tint = colors.accent,
                    )
                }
            }
        }

        NatkiDropletSegmentedBar(
            items = LibraryFilter.entries,
            selected = filter,
            onSelect = { filter = it },
            label = { entry ->
                when (entry) {
                    LibraryFilter.LIKED -> strings.filterLiked
                    LibraryFilter.PLAYLISTS -> strings.filterPlaylists
                    LibraryFilter.RECENT -> strings.filterHistory
                    LibraryFilter.DOWNLOADS -> strings.downloads.tab
                }
            },
            style = DropletStyle.PILL,
            modifier = Modifier.padding(bottom = 12.dp),
        )

        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(bottom = 164.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            when (filter) {
                LibraryFilter.LIKED -> {
                    item {
                        SurfaceCard(modifier = Modifier.clickable(onClick = onOpenLiked)) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Box(
                                    modifier = Modifier
                                        .size(48.dp)
                                        .clip(RoundedCornerShape(12.dp))
                                        .background(colors.accent),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Icon(
                                        imageVector = Icons.Filled.Favorite,
                                        contentDescription = null,
                                        tint = colors.accentInk,
                                        modifier = Modifier.size(22.dp),
                                    )
                                }
                                Spacer(Modifier.width(12.dp))
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(
                                        text = strings.filterLiked,
                                        color = colors.textPrimary,
                                        fontSize = 15.sp,
                                        fontWeight = FontWeight.SemiBold,
                                    )
                                    Text(
                                        text = strings.songsCount(state.likedSongs.size),
                                        color = colors.textSecondary,
                                        fontSize = 12.sp,
                                    )
                                }
                                if (state.likedSongs.isNotEmpty()) {
                                    IconButton(
                                        onClick = { onPlayQueue(state.likedSongs, 0) },
                                        modifier = Modifier.size(48.dp),
                                    ) {
                                        Icon(
                                            imageVector = Icons.Outlined.PlayArrow,
                                            contentDescription = strings.playAll,
                                            tint = colors.accent,
                                        )
                                    }
                                }
                            }
                        }
                    }
                    if (state.likedSongs.isEmpty()) {
                        item {
                            SurfaceCard {
                                Text(
                                    text = strings.emptyLikedHint,
                                    color = colors.textSecondary,
                                    fontSize = 13.sp,
                                )
                            }
                        }
                    } else {
                        itemsIndexed(state.likedSongs, key = { _, t -> t.id }) { index, track ->
                            TrackRow(
                                track = track,
                                isActive = track.id == currentTrackId,
                                isLiked = true,
                                onPlay = { onPlayQueue(state.likedSongs, index) },
                                onToggleLike = { onToggleLike(track) },
                                onAddToPlaylist = { onAddToPlaylist(track) },
                                onPlayNext = { onPlayNext(track) },
                                onAddToQueue = { onAddToQueue(track) },
                            )
                        }
                    }
                }
                LibraryFilter.RECENT -> {
                    if (state.recentSongs.isEmpty()) {
                        item {
                            SurfaceCard {
                                Text(
                                    text = strings.emptyHistoryHint,
                                    color = colors.textSecondary,
                                    fontSize = 13.sp,
                                )
                            }
                        }
                    } else {
                        itemsIndexed(state.recentSongs, key = { idx, t -> "${t.id}-$idx" }) { index, track ->
                            TrackRow(
                                track = track,
                                isActive = track.id == currentTrackId,
                                isLiked = track.id in state.likedIds,
                                onPlay = { onPlayQueue(state.recentSongs, index) },
                                onToggleLike = { onToggleLike(track) },
                                onAddToPlaylist = { onAddToPlaylist(track) },
                                onPlayNext = { onPlayNext(track) },
                                onAddToQueue = { onAddToQueue(track) },
                            )
                        }
                    }
                }
                LibraryFilter.DOWNLOADS -> downloadsContent(
                    songs = state.offlineSongs,
                    wifiOnly = state.downloadWifiOnly,
                    currentTrackId = currentTrackId,
                    likedIds = state.likedIds,
                    onPlayQueue = onPlayQueue,
                    onToggleLike = onToggleLike,
                    onAddToPlaylist = onAddToPlaylist,
                    onPlayNext = onPlayNext,
                    onAddToQueue = onAddToQueue,
                )
                LibraryFilter.PLAYLISTS -> {
                    if (state.playlists.isEmpty()) {
                        item {
                            SurfaceCard {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    Text(
                                        text = strings.emptyPlaylistsTitle,
                                        color = colors.textPrimary,
                                        fontWeight = FontWeight.SemiBold,
                                    )
                                    Text(
                                        text = strings.emptyPlaylistsHint,
                                        color = colors.textSecondary,
                                        fontSize = 13.sp,
                                    )
                                    Button(
                                        onClick = { showCreateDialog = true },
                                        colors = ButtonDefaults.buttonColors(
                                            containerColor = colors.accent,
                                            contentColor = colors.accentInk,
                                        ),
                                    ) {
                                        Text(strings.createPlaylist)
                                    }
                                }
                            }
                        }
                    } else {
                        items(state.playlists, key = { it.id }) { playlist ->
                            SurfaceCard(modifier = Modifier.clickable { onOpenPlaylist(playlist) }) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    ArtworkBox(
                                        url = playlist.songs.firstOrNull()?.thumbnail.orEmpty(),
                                        size = 48.dp,
                                        cornerRadius = 10.dp,
                                    )
                                    Spacer(Modifier.width(12.dp))
                                    Column(modifier = Modifier.weight(1f)) {
                                        Row(
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(5.dp),
                                        ) {
                                            if (playlist.isPinned) {
                                                Icon(
                                                    imageVector = Icons.Outlined.PushPin,
                                                    contentDescription = strings.pinnedLabel,
                                                    tint = colors.accent,
                                                    modifier = Modifier.size(13.dp),
                                                )
                                            }
                                            Text(
                                                text = playlist.name,
                                                color = colors.textPrimary,
                                                fontSize = 15.sp,
                                                fontWeight = FontWeight.SemiBold,
                                            )
                                        }
                                        Text(
                                            text = strings.songsCount(playlist.songCount),
                                            color = colors.textSecondary,
                                            fontSize = 12.sp,
                                        )
                                    }
                                    Row {
                                        IconButton(
                                            onClick = {
                                                if (playlist.songs.isNotEmpty()) {
                                                    onPlayQueue(playlist.songs, 0)
                                                }
                                            },
                                            enabled = playlist.songs.isNotEmpty(),
                                            modifier = Modifier.size(48.dp),
                                        ) {
                                            Icon(
                                                imageVector = Icons.Outlined.PlayArrow,
                                                contentDescription = strings.playPlaylistAction,
                                                tint = if (playlist.songs.isNotEmpty()) colors.accent else colors.textTertiary,
                                            )
                                        }
                                        IconButton(
                                            onClick = { onDeletePlaylist(playlist.id) },
                                            modifier = Modifier.size(48.dp),
                                        ) {
                                            Icon(
                                                imageVector = Icons.Outlined.DeleteOutline,
                                                contentDescription = strings.deletePlaylistAction,
                                                tint = colors.textSecondary,
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if (showCreateDialog) {
        AlertDialog(
            onDismissRequest = { showCreateDialog = false },
            containerColor = colors.surface,
            title = { Text(strings.newPlaylist, color = colors.textPrimary) },
            text = {
                OutlinedTextField(
                    value = newPlaylistName,
                    onValueChange = { newPlaylistName = it },
                    placeholder = { Text(strings.playlistNamePlaceholder, color = colors.textTertiary) },
                    singleLine = true,
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        onCreatePlaylist(newPlaylistName)
                        newPlaylistName = ""
                        showCreateDialog = false
                    },
                ) {
                    Text(strings.create, color = colors.accent)
                }
            },
            dismissButton = {
                TextButton(onClick = { showCreateDialog = false }) {
                    Text(strings.cancel, color = colors.textSecondary)
                }
            },
        )
    }
}
