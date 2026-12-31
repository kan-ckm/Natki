package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.CollectionDetail
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.MoreSongs
import app.natki.mobile.core.TextFold
import app.natki.mobile.core.Track
import app.natki.mobile.ui.components.NatkiDialog
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.PlanetLoading
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.components.editRows
import app.natki.mobile.ui.components.rememberRowOrder
import app.natki.mobile.ui.components.stepsAside
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import coil.compose.AsyncImage
import coil.request.ImageRequest
import coil.size.Precision

private enum class TrackSort {
    DEFAULT,
    TITLE,
    ARTIST,
    DURATION,
}

class CollectionActions(
    val back: () -> Unit,
    val retry: () -> Unit,
    val retryMore: () -> Unit,
    val play: (songs: List<Track>, start: Int, shuffle: Boolean) -> Unit,
    val rename: (String) -> Unit,
    val togglePin: () -> Unit,
    val delete: () -> Unit,
    val removeSong: (Track) -> Unit,
    val moveSong: (Int, Int) -> Unit,
)

@Composable
fun CollectionDetailScreen(
    detail: CollectionDetail,
    isLoading: Boolean,
    isLoadingMore: Boolean,
    error: String?,
    actions: CollectionActions,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val isUserPlaylist = detail.kind == CollectionKind.USER_PLAYLIST

    var filterQuery by remember(detail.id) { mutableStateOf("") }
    var sortMode by remember(detail.id) { mutableStateOf(TrackSort.DEFAULT) }
    var sortDesc by remember(detail.id) { mutableStateOf(false) }
    var showSort by remember { mutableStateOf(false) }
    var showMenu by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf(false) }
    var confirmDelete by remember(detail.id) { mutableStateOf(false) }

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

    // Every song in its own order, moving one within a filtered or sorted list would land it somewhere else
    var editing by remember(detail.id) { mutableStateOf(false) }
    val list = rememberLazyListState()
    val order = rememberRowOrder(detail.songs, list, actions.moveSong)
    BackHandler { if (editing) editing = false else actions.back() }
    val cover = detail.thumbnail.ifBlank { detail.songs.firstOrNull()?.thumbnail.orEmpty() }

    Box(modifier = Modifier.fillMaxSize()) {
        if (detail.kind != CollectionKind.LIKED_SONGS) CoverWash(cover, list)
        Column(modifier = Modifier.fillMaxSize()) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                GlyphButton(R.drawable.ic_arrow_left, strings.back, { if (editing) editing = false else actions.back() })
                Spacer(Modifier.weight(1f))
                if (isUserPlaylist && detail.songs.isNotEmpty()) {
                    NatkiPill(
                        onClick = { editing = !editing },
                        label = if (editing) strings.screens.done else strings.screens.edit,
                        tone = if (editing) PillTone.MAIN else PillTone.QUIET,
                    )
                }
                if (isUserPlaylist && !editing) GlyphButton(R.drawable.ic_more, strings.moreOptions, { showMenu = true })
            }

            LazyColumn(
                state = list,
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(start = PAGE_EDGE, end = PAGE_EDGE, bottom = DOCK_ROOM),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                item(key = "header") {
                    // Counted once every song is here, a number that grows says nothing
                    CollectionHeader(detail, cover, songCount = detail.songs.size.takeIf { !isLoading && !isLoadingMore })
                }
                if (!editing) {
                    item(key = "actions") {
                        Row(
                            modifier = stepsAside().padding(horizontal = 8.dp, vertical = 10.dp),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            val canPlay = displayedSongs.isNotEmpty()
                            NatkiPill(
                                onClick = { actions.play(displayedSongs, 0, false) },
                                label = strings.playAll,
                                icon = R.drawable.ic_play,
                                tone = PillTone.MAIN,
                                enabled = canPlay,
                            )
                            NatkiPill(
                                onClick = { actions.play(displayedSongs, 0, true) },
                                label = strings.shuffle,
                                icon = R.drawable.ic_shuffle,
                                enabled = canPlay,
                            )
                            DownloadAllButton(detail.songs)
                        }
                    }
                }
                if (detail.songs.size > 1 && !editing) {
                    item(key = "find") {
                        Row(
                            modifier = stepsAside().padding(horizontal = 8.dp).padding(bottom = 8.dp),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            NatkiField(
                                value = filterQuery,
                                onValueChange = { filterQuery = it },
                                placeholder = strings.filterTracksPlaceholder,
                                modifier = Modifier.weight(1f),
                                icon = R.drawable.ic_search,
                                trailing = if (displayedSongs.size < detail.songs.size) {
                                    {
                                        Text(
                                            text = strings.shownOfTotal(displayedSongs.size, detail.songs.size),
                                            style = NatkiTypography.mono(11f, colors.textTertiary),
                                            modifier = Modifier.padding(end = 16.dp),
                                        )
                                    }
                                } else {
                                    null
                                },
                            )
                            NatkiPill(
                                onClick = { showSort = true },
                                label = sortLabel(sortMode).takeIf { sortMode != TrackSort.DEFAULT },
                                icon = R.drawable.ic_list,
                                iconLabel = strings.screens.sortBy,
                            )
                        }
                    }
                }

                if (isLoading) {
                    item { PlanetLoading() }
                } else if (error != null) {
                    item {
                        PlanetNote(title = error) { NatkiPill(onClick = actions.retry, label = strings.retry, tone = PillTone.MAIN) }
                    }
                } else if (displayedSongs.isEmpty()) {
                    item { PlanetNote(title = if (detail.songs.isEmpty() && detail.kind == CollectionKind.LIKED_SONGS) strings.emptyLikedHint else strings.collectionEmpty) }
                } else if (editing) {
                    editRows(order) { _, track -> actions.removeSong(track) }
                } else {
                    itemsIndexed(displayedSongs, key = { idx, t -> "${t.id}-$idx" }) { index, track ->
                        TrackRow(
                            track = track,
                            onPlay = { actions.play(displayedSongs, index, false) },
                            modifier = stepsAside(),
                            onRemove = if (isUserPlaylist) ({ actions.removeSong(track) }) else null,
                        )
                    }
                    if (detail.more != null) {
                        item(key = "more-songs") { MoreSongs(isLoadingMore, actions.retryMore) }
                    }
                }
            }
        }
    }

    if (showSort) {
        NatkiSheet({ showSort = false }, title = strings.screens.sortBy) { close ->
            SheetGroup {
                TrackSort.entries.forEach { mode ->
                    val isOn = mode == sortMode
                    SheetRow(
                        icon = null,
                        label = sortLabel(mode),
                        // Asking for the same order again turns it around
                        onClick = {
                            close {
                                sortDesc = isOn && !sortDesc
                                sortMode = mode
                            }
                        },
                        badge = (if (sortDesc) "↓" else "↑").takeIf { isOn && mode != TrackSort.DEFAULT },
                        isOn = isOn,
                    )
                }
            }
        }
    }
    if (showMenu) {
        NatkiSheet({ showMenu = false }, title = detail.title) { close ->
            SheetGroup {
                SheetRow(R.drawable.ic_pin, if (detail.isPinned) strings.unpinFromHome else strings.pinToHome, { close(actions.togglePin) })
                SheetRow(R.drawable.ic_edit, strings.renamePlaylist, { close { renaming = true } })
            }
            SheetGroup {
                SheetRow(R.drawable.ic_close, strings.deletePlaylistAction, { close { confirmDelete = true } }, danger = true)
            }
        }
    }
    if (renaming) {
        NameDialog(strings.renamePlaylist, detail.title, strings.saveLyrics, actions.rename) { renaming = false }
    }
    if (confirmDelete) {
        NatkiDialog(
            title = strings.screens.deletePlaylistTitle,
            onDismiss = { confirmDelete = false },
            confirm = strings.delete,
            onConfirm = {
                confirmDelete = false
                actions.delete()
            },
            danger = true,
            dismiss = strings.screens.keepIt,
        ) {
            Text(strings.screens.deletePlaylistNote(detail.title), color = colors.textSecondary, fontSize = 14.sp, lineHeight = 20.sp)
        }
    }
}

@Composable
private fun sortLabel(mode: TrackSort): String {
    val strings = NatkiTheme.strings
    return when (mode) {
        TrackSort.DEFAULT -> strings.sortDefault
        TrackSort.TITLE -> strings.sortTitle
        TrackSort.ARTIST -> strings.sortArtist
        TrackSort.DURATION -> strings.sortDuration
    }
}

@Composable
private fun CollectionHeader(detail: CollectionDetail, cover: String, songCount: Int?) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp).padding(top = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (detail.kind == CollectionKind.LIKED_SONGS) {
            LikedCover(size = 116.dp, cornerRadius = 16.dp)
        } else {
            ArtworkBox(url = cover, size = 116.dp, cornerRadius = 16.dp)
        }
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(5.dp)) {
            val kind = if (detail.kind == CollectionKind.YT_ALBUM) strings.screens.albumKind else strings.screens.playlistKind
            Text(kind, style = NatkiTypography.mono(10.5f, colors.textSecondary))
            Text(
                text = detail.title,
                style = NatkiTypography.display(23f, colors.textPrimary),
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
            if (detail.subtitle.isNotBlank()) {
                Text(detail.subtitle, color = colors.textSecondary, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            // Always takes its line, or the buttons below would move from under the finger
            Text(songCount?.let(strings.songsCount).orEmpty(), style = NatkiTypography.mono(12f, colors.textTertiary))
        }
    }
}

/** The cover's own colours behind the top of the page: the picture at a few pixels, stretched until only the colour is left. */
@Composable
private fun CoverWash(url: String, list: LazyListState) {
    if (url.isBlank()) return
    val canvas = NatkiTheme.colors.canvas
    val context = LocalContext.current
    val request = remember(url) {
        ImageRequest.Builder(context).data(url).size(WASH_PIXELS).precision(Precision.EXACT).build()
    }
    val statusBar = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    AsyncImage(
        model = request,
        contentDescription = null,
        contentScale = ContentScale.FillBounds,
        filterQuality = FilterQuality.High,
        modifier = Modifier
            .offset(y = -statusBar)
            .fillMaxWidth()
            .height(statusBar + WASH_HEIGHT)
            .graphicsLayer {
                val gone = if (list.firstVisibleItemIndex > 0) 1f else list.firstVisibleItemScrollOffset / 140.dp.toPx()
                alpha = 0.5f * (1f - gone.coerceIn(0f, 1f))
            }
            .drawWithContent {
                drawContent()
                drawRect(Brush.verticalGradient(0f to canvas.copy(alpha = 0.15f), 1f to canvas))
            },
    )
}

private const val WASH_PIXELS = 5
private val WASH_HEIGHT = 260.dp

@Composable
private fun MoreSongs(isLoading: Boolean, onRetry: () -> Unit) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    Column(
        modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (isLoading) {
            CircularProgressIndicator(color = colors.accent, strokeWidth = 2.dp, modifier = Modifier.size(20.dp))
        } else {
            Text(strings.moreSongsError, color = colors.textSecondary, fontSize = 13.sp)
            NatkiPill(onClick = onRetry, label = strings.retry)
        }
    }
}
