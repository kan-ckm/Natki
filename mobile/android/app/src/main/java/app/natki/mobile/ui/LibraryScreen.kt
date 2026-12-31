package app.natki.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import app.natki.mobile.R
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.theme.NatkiTheme

private enum class LibraryFilter {
    PLAYLISTS,
    RECENT,
    DOWNLOADS,
}

@Composable
fun LibraryScreen(
    state: NatkiUiState,
    onPlayQueue: (List<Track>, Int) -> Unit,
    onOpenLiked: () -> Unit,
    onOpenPlaylist: (UserPlaylist) -> Unit,
    onCreatePlaylist: (String) -> Unit,
    onImportLink: () -> Unit,
) {
    val strings = NatkiTheme.strings
    var filter by rememberSaveable { mutableStateOf(LibraryFilter.PLAYLISTS) }
    var showAdd by remember { mutableStateOf(false) }
    var naming by remember { mutableStateOf(false) }

    Column(modifier = Modifier.fillMaxSize()) {
        Row(modifier = Modifier.fillMaxWidth().padding(horizontal = TEXT_EDGE).padding(top = 12.dp), verticalAlignment = Alignment.Top) {
            PageTitle(
                title = strings.libraryTitle,
                modifier = Modifier.weight(1f),
                summary = strings.screens.librarySummary(state.playlists.size, state.likedSongs.size),
            )
            NatkiPill(onClick = { showAdd = true }, icon = R.drawable.ic_plus, iconLabel = strings.screens.addMusic)
        }
        NatkiDropletSegmentedBar(
            items = LibraryFilter.entries,
            selected = filter,
            onSelect = { filter = it },
            label = { entry ->
                when (entry) {
                    LibraryFilter.PLAYLISTS -> strings.filterPlaylists
                    LibraryFilter.RECENT -> strings.filterHistory
                    LibraryFilter.DOWNLOADS -> strings.downloads.tab
                }
            },
            modifier = Modifier.padding(horizontal = TEXT_EDGE, vertical = 12.dp),
        )

        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(start = PAGE_EDGE, end = PAGE_EDGE, bottom = DOCK_ROOM),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            when (filter) {
                LibraryFilter.PLAYLISTS -> {
                    item(key = "liked") {
                        CoverRow(title = strings.filterLiked, detail = strings.songsCount(state.likedSongs.size), onClick = onOpenLiked) {
                            LikedCover(size = 54.dp, cornerRadius = 10.dp)
                        }
                    }
                    items(state.playlists, key = { it.id }) { playlist ->
                        CoverRow(
                            title = playlist.name,
                            detail = strings.songsCount(playlist.songCount),
                            pinned = playlist.isPinned,
                            onClick = { onOpenPlaylist(playlist) },
                        ) {
                            ArtworkBox(url = playlist.songs.firstOrNull()?.thumbnail.orEmpty(), size = 54.dp, cornerRadius = 10.dp)
                        }
                    }
                    if (state.playlists.isEmpty()) {
                        item(key = "none") {
                            PlanetNote(title = strings.emptyPlaylistsTitle, hint = strings.emptyPlaylistsHint) {
                                NatkiPill(onClick = { naming = true }, label = strings.newPlaylist, icon = R.drawable.ic_plus, tone = PillTone.MAIN)
                            }
                        }
                    }
                }
                LibraryFilter.RECENT -> {
                    if (state.recentSongs.isEmpty()) {
                        item { PlanetNote(title = strings.emptyHistoryHint) }
                    } else {
                        itemsIndexed(state.recentSongs, key = { idx, t -> "${t.id}-$idx" }) { index, track ->
                            TrackRow(track, onPlay = { onPlayQueue(state.recentSongs, index) })
                        }
                    }
                }
                LibraryFilter.DOWNLOADS -> downloadsContent(state.offlineSongs, state.downloadWifiOnly, onPlayQueue)
            }
        }
    }

    if (showAdd) {
        NatkiSheet({ showAdd = false }, title = strings.screens.addMusic) { close ->
            SheetGroup {
                SheetRow(R.drawable.ic_plus, strings.newPlaylist, { close { naming = true } })
                SheetRow(R.drawable.ic_link, strings.importLink.action, { close(onImportLink) })
            }
        }
    }
    if (naming) NameDialog(strings.newPlaylist, "", strings.create, onCreatePlaylist) { naming = false }
}
