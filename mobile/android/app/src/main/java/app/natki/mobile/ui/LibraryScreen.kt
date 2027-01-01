package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.HistoryDay
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.HomeSection
import app.natki.mobile.core.LibraryMatches
import app.natki.mobile.core.LibrarySearch
import app.natki.mobile.core.PlaylistSort
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.core.arranged
import app.natki.mobile.core.historyByDay
import app.natki.mobile.core.offline.OfflineSong
import app.natki.mobile.core.offline.PlayRecord
import app.natki.mobile.core.orderWith
import app.natki.mobile.ui.components.DragHandle
import app.natki.mobile.ui.components.Keyed
import app.natki.mobile.ui.components.NatkiDialog
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.components.UnfoldingPage
import app.natki.mobile.ui.components.draggedRow
import app.natki.mobile.ui.components.rememberRowOrder
import app.natki.mobile.ui.components.rememberUnfoldState
import app.natki.mobile.ui.components.stepsAside
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** What opens over the collection. */
private enum class LibraryPage { HISTORY, DOWNLOADS }

private enum class LibraryFilter { ALL, PLAYLISTS, ALBUMS }

@Immutable
class LibraryActions(
    val playQueue: (List<Track>, Int) -> Unit,
    val playDownloads: (songs: List<Track>, start: Int, shuffle: Boolean) -> Unit,
    val openLiked: () -> Unit,
    val openPlaylist: (UserPlaylist) -> Unit,
    val openCollection: (id: String, kind: CollectionKind, title: String, cover: String) -> Unit,
    val createPlaylist: (String) -> Unit,
    val importLink: () -> Unit,
    val openSearch: () -> Unit,
    val searchOnline: (String) -> Unit,
    val download: (List<Track>) -> Unit,
    val showAsGrid: (Boolean) -> Unit,
    val sort: (PlaylistSort) -> Unit,
    val playlist: PlaylistActions,
)

/** Only what the library shows, compared piece by piece: whatever else happens in the app leaves the page alone. */
@Immutable
data class LibraryUi(
    val playlists: List<UserPlaylist>,
    val likedSongs: List<Track>,
    val history: List<PlayRecord>,
    val offlineSongs: List<OfflineSong>,
    val homeSections: List<HomeSection>,
    val playlistSort: PlaylistSort,
    val libraryAsGrid: Boolean,
    val downloadWifiOnly: Boolean,
)

@Composable
fun LibraryScreen(state: LibraryUi, actions: LibraryActions, isCovered: Boolean) {
    val strings = NatkiTheme.strings
    var page by rememberSaveable { mutableStateOf<LibraryPage?>(null) }
    // Null while nothing is being looked for
    var query by rememberSaveable { mutableStateOf<String?>(null) }
    var showAdd by remember { mutableStateOf(false) }
    var naming by remember { mutableStateOf(false) }
    var showSort by remember { mutableStateOf(false) }
    var editing by remember { mutableStateOf(false) }
    var chosenFilter by rememberSaveable { mutableStateOf(LibraryFilter.ALL) }
    val hasBoth = remember(state.playlists) { state.playlists.any { it.isAlbum } && state.playlists.any { !it.isAlbum } }
    // With one kind left there is nothing to choose between, and no way back from an empty choice
    val filter = if (hasBoth) chosenFilter else LibraryFilter.ALL
    val arranged = remember(state.playlists, state.playlistSort) { state.playlists.arranged(state.playlistSort) }
    val shown = remember(arranged, filter) {
        arranged.filter { filter == LibraryFilter.ALL || it.isAlbum == (filter == LibraryFilter.ALBUMS) }
    }
    var menuOf by remember { mutableStateOf<UserPlaylist?>(null) }
    BackHandler(enabled = !isCovered && (page != null || query != null)) { if (page != null) page = null else query = null }

    Box(Modifier.fillMaxSize()) {
        val typed = query
        if (editing) {
            EditPlaylists(arranged, shown, isCovered, actions) { editing = false }
        } else if (typed != null) {
            FindInLibrary(typed, { query = it }, { query = null }, state, actions) { menuOf = it }
        } else {
            Column(modifier = Modifier.fillMaxSize()) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(horizontal = TEXT_EDGE).padding(top = 12.dp, bottom = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    PageTitle(title = strings.libraryTitle, modifier = Modifier.weight(1f))
                    NatkiPill(onClick = { query = "" }, icon = R.drawable.ic_search, iconLabel = strings.screens.findInLibrary)
                    NatkiPill(onClick = { showAdd = true }, icon = R.drawable.ic_plus, iconLabel = strings.screens.addMusic)
                }
                Playlists(
                    state = state,
                    playlists = shown,
                    actions = actions,
                    openMenu = { menuOf = it },
                    create = { naming = true },
                    shelves = { Shelves(state, actions.openLiked) { page = it } },
                    heading = {
                        Column(Modifier.padding(top = 12.dp)) {
                            if (hasBoth) FilterBar(filter) { chosenFilter = it }
                            PlaylistHeading(
                                title = if (hasBoth) null else if (shown.any { it.isAlbum }) strings.searchScopeAlbums else strings.filterPlaylists,
                                sort = state.playlistSort,
                                arrange = { showSort = true },
                                edit = { editing = true },
                            )
                        }
                    },
                )
            }
        }

        UnfoldingPage(page, rememberUnfoldState(isOpen = page != null)) { open ->
            Column(Modifier.fillMaxSize().background(NatkiTheme.colors.canvas)) {
                Row(Modifier.padding(start = 8.dp, end = TEXT_EDGE, top = 8.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                    GlyphButton(R.drawable.ic_arrow_left, strings.back, { page = null })
                    PageTitle(if (open == LibraryPage.HISTORY) strings.filterHistory else strings.downloads.tab)
                }
                when (open) {
                    LibraryPage.HISTORY -> HistoryPage(state, actions)
                    LibraryPage.DOWNLOADS -> if (state.offlineSongs.isEmpty()) {
                        NoDownloads(state.likedSongs, actions)
                    } else {
                        DownloadsPage(state.offlineSongs, state.downloadWifiOnly, isCovered, actions.playDownloads)
                    }
                }
            }
        }
    }

    if (showAdd) {
        NatkiSheet({ showAdd = false }, title = strings.screens.addMusic) { close ->
            SheetGroup {
                SheetRow(R.drawable.ic_plus, strings.newPlaylist, { close { naming = true } })
                SheetRow(R.drawable.ic_link, strings.importLink.action, { close(actions.importLink) })
            }
        }
    }
    if (showSort) {
        NatkiSheet({ showSort = false }, title = strings.screens.sortBy) { close ->
            SheetGroup {
                val orders = PlaylistSort.entries.filter { it != PlaylistSort.OWN || state.playlists.any { playlist -> playlist.position >= 0 } }
                orders.forEach { sort -> SheetRow(null, sortLabel(sort), { close { actions.sort(sort) } }, isOn = sort == state.playlistSort) }
            }
            Text(strings.screens.layout, style = NatkiTypography.display(17f, NatkiTheme.colors.textPrimary), modifier = Modifier.padding(start = 8.dp).semantics { heading() })
            SheetGroup {
                SheetRow(R.drawable.ic_grid, strings.screens.grid, { close { actions.showAsGrid(true) } }, isOn = state.libraryAsGrid)
                SheetRow(R.drawable.ic_queue, strings.screens.list, { close { actions.showAsGrid(false) } }, isOn = !state.libraryAsGrid)
            }
        }
    }
    menuOf?.let { PlaylistMenu(it, actions.playlist) { menuOf = null } }
    if (naming) NameDialog(strings.newPlaylist, "", strings.create, actions.createPlaylist) { naming = false }
}

/** What is always there and isn't arranged by anyone, one tap away. */
@Composable
private fun Shelves(state: LibraryUi, openLiked: () -> Unit, open: (LibraryPage) -> Unit) {
    val strings = NatkiTheme.strings
    val lately = remember(state.history) { state.history.asSequence().map { it.track }.distinctBy { it.id }.take(20).toList() }
    val covers = remember(lately) { lately.map { it.thumbnail }.filter { it.isNotBlank() }.distinct().take(4) }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            QuickTile(strings.filterLiked, strings.songsCount(state.likedSongs.size), Modifier.weight(1f), openLiked) { LikedCover(44.dp, 9.dp) }
            DownloadsTile(state.offlineSongs, Modifier.weight(1f)) { open(LibraryPage.DOWNLOADS) }
        }
        QuickTile(
            title = strings.filterHistory,
            detail = lately.firstOrNull()?.title ?: strings.emptyHistoryTitle,
            modifier = Modifier.fillMaxWidth(),
            onClick = { open(LibraryPage.HISTORY) },
            trailing = { Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) { covers.forEach { ArtworkBox(it, 40.dp, 8.dp) } } },
        ) {
            Box(Modifier.size(44.dp).clip(RoundedCornerShape(9.dp)).background(NatkiTheme.colors.surfaceHover), contentAlignment = Alignment.Center) {
                Glyph(R.drawable.ic_clock, null, NatkiTheme.colors.textPrimary, 17.dp)
            }
        }
    }
}

@Composable
private fun HistoryPage(state: LibraryUi, actions: LibraryActions) {
    val days = remember(state.history) { historyByDay(state.history, System.currentTimeMillis()) }
    val nothing = NatkiTheme.strings.emptyHistoryTitle
    SongList(rememberLazyListState()) {
        if (days.isEmpty()) {
            item {
                PlanetNote(title = nothing)
                Suggestions(state.suggested<HomeItem.Song>(), actions)
            }
        }
        historyContent(days, actions.playQueue)
    }
}

@Composable
private fun NoDownloads(liked: List<Track>, actions: LibraryActions) {
    val strings = NatkiTheme.strings
    PlanetNote(title = strings.downloads.emptyDownloadsTitle) {
        if (liked.isEmpty()) {
            NatkiPill(actions.openSearch, label = strings.navSearch, icon = R.drawable.ic_search, tone = PillTone.MAIN)
        } else {
            NatkiPill({ actions.download(liked) }, label = strings.downloads.downloadLiked, icon = R.drawable.ic_heart_filled, tone = PillTone.MAIN)
        }
    }
}

/** Everything of one's own in one list: playlists, and songs liked, downloaded, played or kept in a playlist. */
@Composable
private fun FindInLibrary(
    query: String,
    type: (String) -> Unit,
    leave: () -> Unit,
    state: LibraryUi,
    actions: LibraryActions,
    openMenu: (UserPlaylist) -> Unit,
) {
    val strings = NatkiTheme.strings
    val focus = remember { FocusRequester() }
    val keyboard = LocalFocusManager.current
    LaunchedEffect(Unit) { if (query.isEmpty()) focus.requestFocus() }
    val search by produceState<LibrarySearch?>(null, state.playlists, state.likedSongs, state.offlineSongs, state.history) {
        value = withContext(Dispatchers.Default) {
            LibrarySearch(state.playlists, state.likedSongs + state.offlineSongs.map { it.track } + state.history.map { it.track })
        }
    }
    val found by produceState<LibraryMatches?>(null, search, query) { value = search?.let { withContext(Dispatchers.Default) { it.find(query) } } }

    Column(Modifier.fillMaxSize().imePadding()) {
        Row(Modifier.padding(start = 8.dp, end = TEXT_EDGE, top = 8.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            GlyphButton(R.drawable.ic_arrow_left, strings.back, leave)
            NatkiField(
                value = query,
                onValueChange = type,
                placeholder = strings.screens.findInLibrary,
                modifier = Modifier.weight(1f).focusRequester(focus),
                icon = R.drawable.ic_search,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { keyboard.clearFocus() }),
                trailing = if (query.isEmpty()) null else ({ GlyphButton(R.drawable.ic_close, strings.clear, { type("") }, tint = NatkiTheme.colors.textSecondary, size = 14.dp) }),
            )
        }
        val matches = found ?: return@Column
        if (query.isNotBlank() && matches.isEmpty) {
            PlanetNote(title = strings.screens.notInLibrary) {
                NatkiPill({ actions.searchOnline(query) }, label = strings.screens.findOnline, icon = R.drawable.ic_search, tone = PillTone.MAIN)
            }
            return@Column
        }
        SongList(rememberLazyListState()) {
            if (matches.playlists.isNotEmpty()) {
                item(key = "playlists") { ListHeading(strings.filterPlaylists, isFirst = true) }
                items(matches.playlists, key = { "playlist-${it.id}" }, contentType = { "playlist" }) { playlist ->
                    PlaylistRow(playlist, Modifier, { openMenu(playlist) }) {
                        keyboard.clearFocus()
                        actions.openPlaylist(playlist)
                    }
                }
            }
            if (matches.songs.isNotEmpty()) {
                item(key = "songs") { ListHeading(strings.searchScopeSongs, isFirst = matches.playlists.isEmpty()) }
                itemsIndexed(matches.songs, key = { _, song -> song.id }, contentType = { _, _ -> "song" }) { index, song ->
                    TrackRow(song, onPlay = {
                        keyboard.clearFocus()
                        actions.playQueue(matches.songs, index)
                    })
                }
            }
        }
    }
}

@Composable
private fun PlaylistRow(playlist: UserPlaylist, modifier: Modifier, openMenu: () -> Unit, open: () -> Unit) {
    CoverRow(
        title = playlist.name,
        detail = playlist.detail(),
        modifier = modifier,
        pinned = playlist.isPinned,
        onClick = open,
        onLongClick = openMenu,
    ) { PlaylistCover(playlist, 54.dp, 10.dp) }
}

private fun LazyListScope.historyContent(days: List<Pair<HistoryDay, List<Track>>>, onPlayQueue: (List<Track>, Int) -> Unit) {
    days.forEachIndexed { at, (day, songs) ->
        item(key = day.name, contentType = "day") { ListHeading(dayLabel(day), isFirst = at == 0) }
        itemsIndexed(songs, key = { _, track -> "${day.name}/${track.id}" }, contentType = { _, _ -> "song" }) { index, track ->
            TrackRow(
                track = track,
                // On from there into the days before it
                onPlay = { onPlayQueue(days.drop(at).flatMap { it.second }.distinctBy { it.id }, index) },
                modifier = stepsAside(),
            )
        }
    }
}

@Composable
private fun dayLabel(day: HistoryDay): String {
    val strings = NatkiTheme.strings.screens
    return when (day) {
        HistoryDay.TODAY -> strings.today
        HistoryDay.YESTERDAY -> strings.yesterday
        HistoryDay.THIS_WEEK -> strings.thisWeek
        HistoryDay.EARLIER -> strings.earlier
    }
}

@Composable
fun ListHeading(title: String, isFirst: Boolean) {
    Text(
        text = title,
        style = NatkiTypography.display(17f, NatkiTheme.colors.textPrimary),
        modifier = Modifier.padding(start = TEXT_EDGE - PAGE_EDGE, top = if (isFirst) 10.dp else 24.dp, bottom = 8.dp).semantics { heading() },
    )
}

@Composable
fun SongList(state: LazyListState, content: LazyListScope.() -> Unit) {
    LazyColumn(
        state = state,
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = PAGE_EDGE, end = PAGE_EDGE, bottom = DOCK_ROOM),
        verticalArrangement = Arrangement.spacedBy(2.dp),
        content = content,
    )
}

@Composable
private fun Playlists(
    state: LibraryUi,
    playlists: List<UserPlaylist>,
    actions: LibraryActions,
    openMenu: (UserPlaylist) -> Unit,
    create: () -> Unit,
    shelves: @Composable () -> Unit,
    heading: @Composable () -> Unit,
) {
    val strings = NatkiTheme.strings
    val grid = rememberLazyGridState()
    val list = rememberLazyListState()
    // With nothing to lay out the list has room for what there is to do
    if (state.libraryAsGrid && playlists.isNotEmpty()) {
        CoverGrid(grid, top = 0.dp) { side ->
            wide("shelves") { Box(Modifier.toTheEdges(TEXT_EDGE - PAGE_EDGE)) { shelves() } }
            wide("heading") { heading() }
            items(playlists, key = { it.id }, contentType = { "cover" }) { playlist ->
                Box(stepsAside().padding(bottom = 18.dp)) {
                    CoverCard(playlist.name, playlist.detail(), side, playlist.isPinned, { openMenu(playlist) }, { actions.openPlaylist(playlist) }) {
                        PlaylistCover(playlist, side, CARD_CORNER)
                    }
                }
            }
        }
    } else {
        SongList(list) {
            item(key = "shelves") { shelves() }
            if (playlists.isNotEmpty()) item(key = "heading") { Box(Modifier.padding(horizontal = TEXT_EDGE - PAGE_EDGE)) { heading() } }
            items(playlists, key = { it.id }, contentType = { "playlist" }) { playlist ->
                PlaylistRow(playlist, stepsAside(), { openMenu(playlist) }) { actions.openPlaylist(playlist) }
            }
            if (playlists.isEmpty()) {
                item(key = "none") {
                    PlanetNote(title = strings.emptyPlaylistsTitle) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            NatkiPill(onClick = create, label = strings.newPlaylist, icon = R.drawable.ic_plus, tone = PillTone.MAIN)
                            NatkiPill(onClick = actions.importLink, label = strings.importLink.action, icon = R.drawable.ic_link)
                        }
                    }
                    Suggestions(state.suggested<HomeItem.Collection>(), actions)
                }
            }
        }
    }
}

private inline fun <reified T : HomeItem> LibraryUi.suggested(): List<T> =
    homeSections.flatMap { it.items }.filterIsInstance<T>().distinctBy { it.key }.take(8)

/** What Home suggests, so an empty list has something to start with. */
@Composable
private fun Suggestions(items: List<HomeItem>, actions: LibraryActions) {
    if (items.isEmpty()) return
    val openMenu = LocalSongRows.current.openMenu
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(
            text = NatkiTheme.strings.screens.startWith,
            style = NatkiTypography.display(17f, NatkiTheme.colors.textPrimary),
            modifier = Modifier.padding(start = TEXT_EDGE - PAGE_EDGE).semantics { heading() },
        )
        LazyRow(Modifier.toTheEdges(PAGE_EDGE), contentPadding = PaddingValues(horizontal = TEXT_EDGE), horizontalArrangement = Arrangement.spacedBy(GRID_GAP)) {
            items(items, key = { it.key }) { item ->
                when (item) {
                    is HomeItem.Song -> CoverCard(item.track.title, item.track.artist, item.track.thumbnail, onLongClick = { openMenu(SongMenu(item.track)) }) {
                        actions.playQueue(listOf(item.track), 0)
                    }
                    is HomeItem.Collection -> CoverCard(item.title, item.subtitle, item.thumbnail) {
                        actions.openCollection(item.id, item.kind, item.title, item.thumbnail)
                    }
                }
            }
        }
    }
}

@Composable
private fun sortLabel(sort: PlaylistSort): String {
    val strings = NatkiTheme.strings.screens
    return when (sort) {
        PlaylistSort.RECENT -> strings.sortRecent
        PlaylistSort.NAME -> strings.sortName
        PlaylistSort.NEWEST -> strings.sortNewest
        PlaylistSort.OWN -> strings.sortOwn
    }
}

/** The sorting and the layout are behind one button, they are chosen once and then left alone. */
@Composable
private fun PlaylistHeading(title: String?, sort: PlaylistSort, arrange: () -> Unit, edit: () -> Unit) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        if (title != null) {
            Text(title, style = NatkiTypography.display(17f, colors.textPrimary), modifier = Modifier.weight(1f).semantics { heading() })
        }
        Row(
            modifier = Modifier
                .height(48.dp)
                .clip(CircleShape)
                .clickable(onClickLabel = strings.screens.sortBy, role = Role.Button, onClick = arrange)
                .padding(start = if (title == null) 0.dp else 12.dp, end = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Text(sortLabel(sort), color = colors.textSecondary, fontSize = 14.sp)
            Glyph(R.drawable.ic_chevron, null, colors.textTertiary, 14.dp, Modifier.rotate(90f))
        }
        if (title == null) Spacer(Modifier.weight(1f))
        Box(
            Modifier.height(48.dp).clip(CircleShape).clickable(role = Role.Button, onClick = edit).padding(start = 12.dp),
            contentAlignment = Alignment.Center,
        ) { Text(strings.screens.edit, color = colors.textSecondary, fontSize = 14.sp) }
    }
}

@Composable
private fun FilterBar(filter: LibraryFilter, choose: (LibraryFilter) -> Unit) {
    val strings = NatkiTheme.strings
    NatkiDropletSegmentedBar(
        items = LibraryFilter.entries,
        selected = filter,
        onSelect = choose,
        label = {
            when (it) {
                LibraryFilter.ALL -> strings.screens.filterAll
                LibraryFilter.PLAYLISTS -> strings.searchScopePlaylists
                LibraryFilter.ALBUMS -> strings.searchScopeAlbums
            }
        },
    )
}

/** Several at once, and any of them to another place: the rest of the page is away meanwhile. */
@Composable
private fun EditPlaylists(all: List<UserPlaylist>, shown: List<UserPlaylist>, isCovered: Boolean, actions: LibraryActions, done: () -> Unit) {
    val strings = NatkiTheme.strings
    val words = strings.screens
    var picked by remember { mutableStateOf(emptySet<String>()) }
    var removing by remember { mutableStateOf(false) }
    val chosen = shown.filter { it.id in picked }
    val list = rememberLazyListState()
    val order = rememberRowOrder(shown, { rows -> rows.map { Keyed(it.id, it) } }, list) { from, to ->
        val moved = shown.map { it.id }.toMutableList().apply { add(to, removeAt(from)) }
        // The ones a filter hides keep their places
        actions.playlist.arrange(orderWith(all.map { it.id }, moved))
    }
    BackHandler(enabled = !isCovered, onBack = done)
    LaunchedEffect(shown.isEmpty()) { if (shown.isEmpty()) done() }

    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = TEXT_EDGE, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            PageTitle(if (chosen.isEmpty()) words.edit else words.chosen(chosen.size), Modifier.weight(1f))
            NatkiPill(done, label = words.done, tone = PillTone.MAIN)
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = TEXT_EDGE).padding(bottom = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val isAll = chosen.size == shown.size
            val any = chosen.isNotEmpty()
            val allPinned = any && chosen.all { it.isPinned }
            NatkiPill({ picked = if (isAll) emptySet() else shown.mapTo(HashSet()) { it.id } }, label = if (isAll) strings.downloads.selectNone else strings.downloads.selectAll)
            Spacer(Modifier.weight(1f))
            NatkiPill(
                onClick = {
                    actions.playlist.pinAll(chosen, !allPinned)
                    done()
                },
                icon = R.drawable.ic_pin,
                iconLabel = if (allPinned) strings.unpinFromHome else words.pinChosen,
                enabled = any,
            )
            NatkiPill(
                onClick = {
                    actions.download(chosen.flatMap { it.songs }.distinctBy { it.id })
                    done()
                },
                icon = R.drawable.ic_download,
                iconLabel = strings.downloads.download,
                enabled = chosen.any { it.songs.isNotEmpty() },
            )
            NatkiPill({ removing = true }, label = strings.delete, tone = PillTone.DANGER, enabled = any)
        }
        SongList(list) {
            items(order.rows, key = { it.key }) { row ->
                val playlist = row.item
                val isPicked = row.key in picked
                CoverRow(
                    title = playlist.name,
                    detail = playlist.detail(),
                    modifier = draggedRow(order, row.key).picks(isPicked),
                    pinned = playlist.isPinned,
                    onClick = { picked = if (isPicked) picked - row.key else picked + row.key },
                    trailing = {
                        PickMark(isPicked)
                        DragHandle(order, row.key)
                    },
                ) { PlaylistCover(playlist, 54.dp, 10.dp) }
            }
        }
    }
    if (removing) {
        NatkiDialog(
            title = words.removeChosenTitle(chosen.size),
            onDismiss = { removing = false },
            confirm = strings.delete,
            onConfirm = {
                removing = false
                actions.playlist.deleteAll(chosen.mapTo(HashSet()) { it.id })
                done()
            },
            danger = true,
            dismiss = words.keepIt,
        ) {
            if (chosen.any { it.saved == null }) Text(words.removeChosenNote, color = NatkiTheme.colors.textSecondary, fontSize = 14.sp, lineHeight = 20.sp)
        }
    }
}
