package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.outlined.ArrowDownward
import androidx.compose.material.icons.outlined.ArrowUpward
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material.icons.outlined.RemoveCircleOutline
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Shuffle
import androidx.compose.material.icons.automirrored.outlined.Sort
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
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
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.core.CollectionDetail
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.Track
import app.natki.mobile.core.TextFold
import app.natki.mobile.ui.theme.NatkiTheme

private enum class TrackSort {
    DEFAULT,
    TITLE,
    ARTIST,
    DURATION,
}

@Composable
fun CollectionDetailScreen(
    detail: CollectionDetail,
    isLoading: Boolean,
    isLoadingMore: Boolean,
    error: String?,
    currentTrackId: String?,
    likedIds: Set<String>,
    onBack: () -> Unit,
    onRetry: () -> Unit,
    onRetryMore: () -> Unit,
    onPlayQueue: (List<Track>, Int, Boolean) -> Unit,
    onToggleLike: (Track) -> Unit,
    onAddToPlaylist: (Track) -> Unit,
    onPlayNext: (Track) -> Unit,
    onAddToQueue: (Track) -> Unit,
    onRenamePlaylist: (String, String) -> Unit,
    onTogglePin: (String) -> Unit,
    onDeletePlaylist: (String) -> Unit,
    onRemoveSong: (String, String) -> Unit,
    onMoveSong: (String, Int, Int) -> Unit,
) {
    BackHandler(onBack = onBack)
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val isUserPlaylist = detail.kind == CollectionKind.USER_PLAYLIST
    val isLiked = detail.kind == CollectionKind.LIKED_SONGS

    var filterQuery by remember(detail.id) { mutableStateOf("") }
    var sortMode by remember(detail.id) { mutableStateOf(TrackSort.DEFAULT) }
    var sortDesc by remember(detail.id) { mutableStateOf(false) }
    var sortMenuOpen by remember { mutableStateOf(false) }
    var showRenameDialog by remember { mutableStateOf(false) }
    var renameDraft by remember(detail.title) { mutableStateOf(detail.title) }

    val displayedSongs = remember(detail.songs, filterQuery, sortMode, sortDesc) {
        val needle = TextFold.normalizeVi(filterQuery)
        val filtered = if (needle.isEmpty()) {
            detail.songs
        } else {
            detail.songs.filter { t ->
                TextFold.normalizeVi(t.title).contains(needle) ||
                    TextFold.normalizeVi(t.artist).contains(needle) ||
                    TextFold.normalizeVi(t.album).contains(needle)
            }
        }
        val sorted = when (sortMode) {
            TrackSort.DEFAULT -> filtered
            TrackSort.TITLE -> filtered.sortedBy { TextFold.normalizeVi(it.title) }
            TrackSort.ARTIST -> filtered.sortedBy { TextFold.normalizeVi(it.artist) }
            TrackSort.DURATION -> filtered.sortedBy { it.durationSecs ?: 0L }
        }
        if (sortDesc && sortMode != TrackSort.DEFAULT) sorted.reversed() else sorted
    }

    val canReorder = isUserPlaylist && filterQuery.isBlank() && sortMode == TrackSort.DEFAULT

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(colors.canvas),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 8.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack, modifier = Modifier.size(48.dp)) {
                Icon(
                    imageVector = Icons.AutoMirrored.Outlined.ArrowBack,
                    contentDescription = strings.back,
                    tint = colors.textPrimary,
                )
            }
            if (isUserPlaylist) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = { onTogglePin(detail.id) }, modifier = Modifier.size(48.dp)) {
                        Icon(
                            imageVector = Icons.Outlined.PushPin,
                            contentDescription = if (detail.isPinned) strings.unpinFromHome else strings.pinToHome,
                            tint = if (detail.isPinned) colors.accent else colors.textSecondary,
                        )
                    }
                    IconButton(
                        onClick = {
                            renameDraft = detail.title
                            showRenameDialog = true
                        },
                        modifier = Modifier.size(48.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.Edit,
                            contentDescription = strings.renamePlaylist,
                            tint = colors.textSecondary,
                        )
                    }
                    IconButton(
                        onClick = {
                            onDeletePlaylist(detail.id)
                            onBack()
                        },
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

        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 164.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            item {
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    if (isLiked) {
                        Box(
                            modifier = Modifier
                                .size(136.dp)
                                .clip(RoundedCornerShape(22.dp))
                                .background(colors.accent),
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(
                                imageVector = Icons.Filled.Favorite,
                                contentDescription = null,
                                tint = colors.accentInk,
                                modifier = Modifier.size(56.dp),
                            )
                        }
                    } else {
                        ArtworkBox(
                            url = detail.thumbnail.ifBlank { detail.songs.firstOrNull()?.thumbnail.orEmpty() },
                            size = 136.dp,
                            cornerRadius = 22.dp,
                        )
                    }

                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        Text(
                            text = detail.title,
                            color = colors.textPrimary,
                            fontSize = 22.sp,
                            fontWeight = FontWeight.Bold,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                        val meta = buildString {
                            append(detail.subtitle)
                            // Counted once every song is here, a number that grows says nothing
                            if (!isLoading && !isLoadingMore) {
                                if (isNotEmpty()) append(" · ")
                                append(strings.songsCount(detail.songs.size))
                            }
                        }
                        // Always takes its line, or the buttons below would move from under the finger
                        Text(
                            text = meta,
                            color = colors.textSecondary,
                            fontSize = 13.sp,
                        )
                    }

                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Button(
                            onClick = {
                                if (displayedSongs.isNotEmpty()) onPlayQueue(displayedSongs, 0, false)
                            },
                            enabled = displayedSongs.isNotEmpty(),
                            colors = ButtonDefaults.buttonColors(
                                containerColor = colors.accent,
                                contentColor = colors.accentInk,
                            ),
                        ) {
                            Icon(Icons.Filled.PlayArrow, contentDescription = null, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(6.dp))
                            Text(strings.playAll)
                        }
                        Button(
                            onClick = {
                                if (displayedSongs.isNotEmpty()) onPlayQueue(displayedSongs, 0, true)
                            },
                            enabled = displayedSongs.isNotEmpty(),
                            colors = ButtonDefaults.buttonColors(
                                containerColor = colors.surfaceHover,
                                contentColor = colors.textPrimary,
                            ),
                        ) {
                            Icon(Icons.Outlined.Shuffle, contentDescription = null, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(6.dp))
                            Text(strings.shuffle)
                        }
                        DownloadAllButton(detail.songs)
                    }
                }
            }

            if (detail.songs.size > 1) {
                item {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(top = 6.dp),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        OutlinedTextField(
                            value = filterQuery,
                            onValueChange = { filterQuery = it },
                            modifier = Modifier.weight(1f),
                            placeholder = { Text(strings.filterTracksPlaceholder, color = colors.textTertiary) },
                            leadingIcon = {
                                Icon(Icons.Outlined.Search, contentDescription = null, tint = colors.textSecondary)
                            },
                            singleLine = true,
                            shape = RoundedCornerShape(14.dp),
                            colors = OutlinedTextFieldDefaults.colors(
                                focusedContainerColor = colors.surface,
                                unfocusedContainerColor = colors.surface,
                                focusedBorderColor = colors.borderGlass,
                                unfocusedBorderColor = colors.borderSubtle,
                                focusedTextColor = colors.textPrimary,
                                unfocusedTextColor = colors.textPrimary,
                                cursorColor = colors.accent,
                            ),
                        )
                        Box {
                            IconButton(
                                onClick = { sortMenuOpen = true },
                                modifier = Modifier
                                    .size(48.dp)
                                    .clip(RoundedCornerShape(12.dp))
                                    .background(colors.surface)
                                    .border(1.dp, colors.borderSubtle, RoundedCornerShape(12.dp)),
                            ) {
                                Icon(Icons.AutoMirrored.Outlined.Sort, contentDescription = null, tint = colors.textPrimary)
                            }
                            DropdownMenu(
                                expanded = sortMenuOpen,
                                onDismissRequest = { sortMenuOpen = false },
                                containerColor = colors.surfaceHover,
                            ) {
                                listOf(
                                    TrackSort.DEFAULT to strings.sortDefault,
                                    TrackSort.TITLE to strings.sortTitle,
                                    TrackSort.ARTIST to strings.sortArtist,
                                    TrackSort.DURATION to strings.sortDuration,
                                ).forEach { (mode, label) ->
                                    DropdownMenuItem(
                                        text = {
                                            val suffix = if (sortMode == mode && mode != TrackSort.DEFAULT) {
                                                if (sortDesc) " ↓" else " ↑"
                                            } else {
                                                ""
                                            }
                                            Text(
                                                text = "$label$suffix",
                                                color = if (sortMode == mode) colors.accent else colors.textPrimary,
                                                fontWeight = if (sortMode == mode) FontWeight.SemiBold else FontWeight.Normal,
                                            )
                                        },
                                        onClick = {
                                            if (sortMode == mode && mode != TrackSort.DEFAULT) {
                                                sortDesc = !sortDesc
                                            } else {
                                                sortMode = mode
                                                sortDesc = false
                                            }
                                            sortMenuOpen = false
                                        },
                                    )
                                }
                            }
                        }
                    }
                    // Show shown/total badge strictly when filtering narrows the list
                    if (displayedSongs.size < detail.songs.size) {
                        Text(
                            text = strings.shownOfTotal(displayedSongs.size, detail.songs.size),
                            style = TextStyle(fontFeatureSettings = "tnum"),
                            color = colors.textTertiary,
                            fontSize = 12.sp,
                            modifier = Modifier.padding(top = 6.dp, start = 4.dp),
                        )
                    }
                }
            }

            if (isLoading) {
                item {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 40.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        CircularProgressIndicator(color = colors.accent, strokeWidth = 2.dp)
                    }
                }
            } else if (error != null) {
                item {
                    SurfaceCard {
                        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                            Text(error, color = colors.errorText, fontSize = 13.sp)
                            Button(
                                onClick = onRetry,
                                colors = ButtonDefaults.buttonColors(
                                    containerColor = colors.accent,
                                    contentColor = colors.accentInk,
                                ),
                            ) {
                                Text(strings.retry)
                            }
                        }
                    }
                }
            } else if (displayedSongs.isEmpty()) {
                item {
                    SurfaceCard {
                        Text(strings.collectionEmpty, color = colors.textSecondary, fontSize = 13.sp)
                    }
                }
            } else {
                itemsIndexed(displayedSongs, key = { idx, t -> "${t.id}-$idx" }) { index, track ->
                    Column {
                        TrackRow(
                            track = track,
                            isActive = track.id == currentTrackId,
                            isLiked = track.id in likedIds,
                            onPlay = { onPlayQueue(displayedSongs, index, false) },
                            onToggleLike = { onToggleLike(track) },
                            onAddToPlaylist = if (!isUserPlaylist) { { onAddToPlaylist(track) } } else null,
                            onPlayNext = { onPlayNext(track) },
                            onAddToQueue = { onAddToQueue(track) },
                        )
                        if (isUserPlaylist) {
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(end = 8.dp),
                                horizontalArrangement = Arrangement.End,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                if (canReorder && index > 0) {
                                    IconButton(
                                        onClick = { onMoveSong(detail.id, index, index - 1) },
                                        modifier = Modifier.size(38.dp),
                                    ) {
                                        Icon(
                                            Icons.Outlined.ArrowUpward,
                                            contentDescription = strings.moveUp,
                                            tint = colors.textTertiary,
                                            modifier = Modifier.size(16.dp),
                                        )
                                    }
                                }
                                if (canReorder && index < displayedSongs.lastIndex) {
                                    IconButton(
                                        onClick = { onMoveSong(detail.id, index, index + 1) },
                                        modifier = Modifier.size(38.dp),
                                    ) {
                                        Icon(
                                            Icons.Outlined.ArrowDownward,
                                            contentDescription = strings.moveDown,
                                            tint = colors.textTertiary,
                                            modifier = Modifier.size(16.dp),
                                        )
                                    }
                                }
                                Row(
                                    modifier = Modifier
                                        .clip(RoundedCornerShape(8.dp))
                                        .clickable { onRemoveSong(detail.id, track.id) }
                                        .padding(horizontal = 8.dp, vertical = 4.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                                ) {
                                    Icon(
                                        Icons.Outlined.RemoveCircleOutline,
                                        contentDescription = null,
                                        tint = colors.textTertiary,
                                        modifier = Modifier.size(15.dp),
                                    )
                                    Text(strings.removeFromPlaylist, color = colors.textTertiary, fontSize = 11.sp)
                                }
                            }
                        }
                    }
                }
                if (detail.more != null) {
                    item(key = "more-songs") {
                        Box(modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp), contentAlignment = Alignment.Center) {
                            if (isLoadingMore) {
                                CircularProgressIndicator(
                                    color = colors.accent,
                                    strokeWidth = 2.dp,
                                    modifier = Modifier.size(20.dp),
                                )
                            } else {
                                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                                    Text(strings.moreSongsError, color = colors.textSecondary, fontSize = 13.sp)
                                    TextButton(onClick = onRetryMore) { Text(strings.retry, color = colors.accent) }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if (showRenameDialog) {
        AlertDialog(
            onDismissRequest = { showRenameDialog = false },
            containerColor = colors.surface,
            title = { Text(strings.renamePlaylist, color = colors.textPrimary) },
            text = {
                OutlinedTextField(
                    value = renameDraft,
                    onValueChange = { renameDraft = it },
                    singleLine = true,
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    onRenamePlaylist(detail.id, renameDraft)
                    showRenameDialog = false
                }) {
                    Text(strings.saveLyrics, color = colors.accent)
                }
            },
            dismissButton = {
                TextButton(onClick = { showRenameDialog = false }) {
                    Text(strings.cancel, color = colors.textSecondary)
                }
            },
        )
    }
}
