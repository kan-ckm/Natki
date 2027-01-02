package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.FollowedArtist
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
import app.natki.mobile.core.phone.PhoneLibrary
import app.natki.mobile.ui.components.Keyed
import app.natki.mobile.ui.components.LikedCover
import app.natki.mobile.ui.components.MenuDivider
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.NatkiMenu
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.RisesIn
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.components.Swap
import app.natki.mobile.ui.components.UnfoldingPage
import app.natki.mobile.ui.components.rememberUnfoldState
import app.natki.mobile.ui.components.stepsAside
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** What opens over the collection. */
private enum class LibraryPage { PHONE, HISTORY, DOWNLOADS, DELETED }

private enum class LibraryFilter { ALL, PLAYLISTS, ALBUMS }

@Immutable
class LibraryActions(
    val playQueue: (List<Track>, Int) -> Unit,
    val playDownloads: (songs: List<Track>, start: Int, shuffle: Boolean?) -> Unit,
    val openLiked: () -> Unit,
    val openPlaylist: (UserPlaylist) -> Unit,
    val open: OpenItem,
    val createPlaylist: (String) -> Unit,
    val importMusic: () -> Unit,
    val openSearch: () -> Unit,
    val searchOnline: (String) -> Unit,
    val download: (List<Track>) -> Unit,
    val showAsGrid: (Boolean) -> Unit,
    val sort: (PlaylistSort) -> Unit,
    val playlist: PlaylistActions,
    val restore: (UserPlaylist) -> Unit,
    val phone: PhoneActions,
    val syncButton: @Composable () -> Unit,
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
    /** Came from the computer and weren't opened yet. */
    val unopened: Set<String> = emptySet(),
    val deleted: List<UserPlaylist> = emptyList(),
    val followed: List<FollowedArtist> = emptyList(),
    val phone: PhoneLibrary = PhoneLibrary(),
)

/** What the page itself is doing, one further in than the other. */
private enum class LibraryStep { BROWSE, FIND, EDIT }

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
        val step = if (editing) LibraryStep.EDIT else if (query != null) LibraryStep.FIND else LibraryStep.BROWSE
        Swap(step, Modifier.fillMaxSize(), keeps = { it == LibraryStep.BROWSE }, comes = RisesIn) { now ->
            when (now) {
                LibraryStep.EDIT -> EditPlaylists(arranged, shown, isCovered, actions) { editing = false }
                LibraryStep.FIND -> FindInLibrary(query.orEmpty(), { query = it }, { query = null }, state, actions) { menuOf = it }
                LibraryStep.BROWSE -> Column(modifier = Modifier.fillMaxSize()) {
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(start = TEXT_EDGE, end = TEXT_EDGE - DISC_AIR, top = 12.dp, bottom = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        PageTitle(title = strings.libraryTitle, modifier = Modifier.weight(1f))
                        actions.syncButton()
                        GlassDisc(R.drawable.ic_search, strings.screens.findInLibrary, onClick = { query = "" })
                        GlassDisc(R.drawable.ic_plus, strings.screens.addMusic, onClick = { showAdd = true })
                    }
                    Playlists(
                        state = state,
                        playlists = shown,
                        actions = actions,
                        openMenu = { menuOf = it },
                        create = { naming = true },
                        shelves = { Shelves(state, actions) { page = it } },
                        openDeleted = { page = LibraryPage.DELETED },
                        heading = {
                            Column(Modifier.padding(top = 12.dp)) {
                                if (hasBoth) FilterBar(filter) { chosenFilter = it }
                                ListTools(
                                    title = if (hasBoth) null else if (shown.any { it.isAlbum }) strings.searchScopeAlbums else strings.filterPlaylists,
                                    sort = sortLabel(state.playlistSort),
                                    arrange = { showSort = true },
                                    edit = { editing = true },
                                )
                            }
                        },
                    )
                }
            }
        }

        UnfoldingPage(page, rememberUnfoldState(isOpen = page != null)) { open ->
            if (open == LibraryPage.PHONE) {
                PhonePage(state.phone, isCovered, actions.phone) { page = null }
                return@UnfoldingPage
            }
            val title = when (open) {
                LibraryPage.PHONE -> strings.phone.title
                LibraryPage.HISTORY -> strings.filterHistory
                LibraryPage.DOWNLOADS -> strings.downloads.tab
                LibraryPage.DELETED -> strings.screens.deletedLately
            }
            InnerPage(title, back = { page = null }) {
                when (open) {
                    LibraryPage.PHONE -> Unit
                    LibraryPage.HISTORY -> HistoryPage(state, actions)
                    LibraryPage.DOWNLOADS -> if (state.offlineSongs.isEmpty()) {
                        NoDownloads(state.likedSongs, actions)
                    } else {
                        DownloadsPage(state.offlineSongs, state.downloadWifiOnly, isCovered, actions.playDownloads)
                    }
                    LibraryPage.DELETED -> DeletedPage(state.deleted) {
                        actions.restore(it)
                        if (state.deleted.size == 1) page = null
                    }
                }
            }
        }
    }

    if (showAdd) {
        NatkiMenu({ showAdd = false }, title = strings.screens.addMusic) { close ->
            SheetRow(R.drawable.ic_plus, strings.newPlaylist, { close { naming = true } })
            SheetRow(R.drawable.ic_import, strings.accounts.title, { close(actions.importMusic) })
        }
    }
    if (showSort) {
        NatkiMenu({ showSort = false }, title = strings.screens.sortBy) { close ->
            val orders = PlaylistSort.entries.filter { it != PlaylistSort.OWN || state.playlists.any { playlist -> playlist.position >= 0 } }
            orders.forEach { sort -> SheetRow(sortIcon(sort), sortLabel(sort), { close { actions.sort(sort) } }, isOn = sort == state.playlistSort) }
            MenuDivider()
            SheetRow(R.drawable.ic_grid, strings.screens.grid, { close { actions.showAsGrid(true) } }, isOn = state.libraryAsGrid)
            SheetRow(R.drawable.ic_queue, strings.screens.list, { close { actions.showAsGrid(false) } }, isOn = !state.libraryAsGrid)
        }
    }
    menuOf?.let { PlaylistMenu(it, actions.playlist) { menuOf = null } }
    if (naming) NameDialog(strings.newPlaylist, "", strings.create, actions.createPlaylist) { naming = false }
}

/** What is always there and isn't arranged by anyone, one tap away. */
@Composable
private fun Shelves(state: LibraryUi, actions: LibraryActions, open: (LibraryPage) -> Unit) {
    val strings = NatkiTheme.strings
    val lately = remember(state.history) { state.history.asSequence().map { it.track }.distinctBy { it.id }.take(20).toList() }
    val covers = remember(lately) { lately.map { it.thumbnail }.filter { it.isNotBlank() }.distinct().take(4) }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            QuickTile(strings.filterLiked, strings.songsCount(state.likedSongs.size), Modifier.weight(1f), actions.openLiked) { LikedCover(state.likedSongs, 44.dp, 9.dp) }
            DownloadsTile(state.offlineSongs, Modifier.weight(1f)) { open(LibraryPage.DOWNLOADS) }
        }
        PhoneTile(state.phone) { open(LibraryPage.PHONE) }
        QuickTile(
            title = strings.filterHistory,
            detail = lately.firstOrNull()?.shown()?.title ?: strings.emptyHistoryTitle,
            modifier = Modifier.fillMaxWidth(),
            onClick = { open(LibraryPage.HISTORY) },
            trailing = { Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) { covers.forEach { ArtworkBox(it, 40.dp, 8.dp) } } },
        ) {
            Box(Modifier.size(44.dp).clip(RoundedCornerShape(9.dp)).background(NatkiTheme.colors.surfaceHover), contentAlignment = Alignment.Center) {
                Glyph(R.drawable.ic_clock, null, NatkiTheme.colors.textPrimary, 17.dp)
            }
        }
        if (state.followed.isNotEmpty()) Followed(state.followed, actions.open)
    }
}

/** The artists one follows, the newest first. Their menu lets go of them again. */
@Composable
private fun Followed(artists: List<FollowedArtist>, open: OpenItem) {
    Column {
        ListHeading(NatkiTheme.strings.own.following, isFirst = true)
        LazyRow(Modifier.toTheEdges(PAGE_EDGE), contentPadding = PaddingValues(horizontal = TEXT_EDGE), horizontalArrangement = Arrangement.spacedBy(GRID_GAP)) {
            items(artists, key = { it.id }) { Box(Modifier.animateItem()) { ItemCard(HomeItem.Artist(it.id, it.name, detail = "", it.photo), open, side = 92.dp) } }
        }
    }
}

/** At the very end, for whoever goes looking for it. */
@Composable
private fun DeletedRow(deleted: List<UserPlaylist>, open: () -> Unit) {
    val colors = NatkiTheme.colors
    CoverRow(NatkiTheme.strings.screens.deletedLately, deleted.first().name, Modifier.padding(top = 8.dp), onClick = open) {
        Box(Modifier.size(54.dp).clip(RoundedCornerShape(10.dp)).background(colors.surfaceHover), contentAlignment = Alignment.Center) {
            Glyph(R.drawable.ic_trash, null, colors.textSecondary, 18.dp)
        }
    }
}

@Composable
private fun DeletedPage(deleted: List<UserPlaylist>, restore: (UserPlaylist) -> Unit) {
    val words = NatkiTheme.strings.screens
    SongList(rememberLazyListState()) {
        item(key = "note") { Text(words.deletedNote, color = NatkiTheme.colors.textSecondary, fontSize = 14.sp, modifier = Modifier.padding(start = TEXT_EDGE - PAGE_EDGE, bottom = 8.dp)) }
        items(deleted, key = { it.id }) { playlist ->
            CoverRow(playlist.name, playlist.detail(), stepsAside(), trailing = { NatkiPill({ restore(playlist) }, label = words.bringBack) }) { PlaylistCover(playlist, 54.dp, 10.dp) }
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
    val keyboard = LocalFocusManager.current
    val search by produceState<LibrarySearch?>(null, state.playlists, state.likedSongs, state.offlineSongs, state.history, state.phone) {
        value = withContext(Dispatchers.Default) {
            LibrarySearch(state.playlists, state.likedSongs + state.offlineSongs.map { it.track } + state.history.map { it.track } + state.phone.songs.map { it.track })
        }
    }
    val found by produceState<LibraryMatches?>(null, search, query) { value = search?.let { withContext(Dispatchers.Default) { it.find(query) } } }

    Column(Modifier.fillMaxSize().imePadding()) {
        FindBar(query, type, strings.screens.findInLibrary, leave)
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
private fun PlaylistRow(playlist: UserPlaylist, modifier: Modifier, openMenu: () -> Unit, isNew: Boolean = false, open: () -> Unit) {
    CoverRow(
        title = playlist.name,
        detail = playlist.detail(),
        modifier = modifier,
        pinned = playlist.isPinned,
        onClick = open,
        onLongClick = openMenu,
    ) {
        Box {
            PlaylistCover(playlist, 54.dp, 10.dp)
            if (isNew) NewMark()
        }
    }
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
    openDeleted: () -> Unit,
    heading: @Composable () -> Unit,
) {
    val strings = NatkiTheme.strings
    val grid = rememberLazyGridState()
    val list = rememberLazyListState()
    // With nothing to lay out the list has room for what there is to do
    Swap(state.libraryAsGrid && playlists.isNotEmpty(), Modifier.fillMaxSize()) { asGrid ->
        if (asGrid) {
            CoverGrid(grid, top = 0.dp) { side ->
                wide("shelves") { Box(Modifier.toTheEdges(TEXT_EDGE - PAGE_EDGE)) { shelves() } }
                wide("heading") { heading() }
                items(playlists, key = { it.id }, contentType = { "cover" }) { playlist ->
                    Box(stepsAside().padding(bottom = 18.dp)) {
                        CoverCard(playlist.name, playlist.detail(), side, playlist.isPinned, { openMenu(playlist) }, { actions.openPlaylist(playlist) }) {
                            Box {
                                PlaylistCover(playlist, side, CARD_CORNER)
                                if (playlist.id in state.unopened) NewMark()
                            }
                        }
                    }
                }
                if (state.deleted.isNotEmpty()) wide("deleted") { DeletedRow(state.deleted, openDeleted) }
            }
        } else {
            SongList(list) {
                item(key = "shelves") { shelves() }
                if (playlists.isNotEmpty()) item(key = "heading") { Box(Modifier.padding(horizontal = TEXT_EDGE - PAGE_EDGE)) { heading() } }
                items(playlists, key = { it.id }, contentType = { "playlist" }) { playlist ->
                    PlaylistRow(playlist, stepsAside(), { openMenu(playlist) }, playlist.id in state.unopened) { actions.openPlaylist(playlist) }
                }
                if (playlists.isEmpty()) {
                    item(key = "none") {
                        PlanetNote(title = strings.emptyPlaylistsTitle) {
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                NatkiPill(onClick = create, label = strings.newPlaylist, icon = R.drawable.ic_plus, tone = PillTone.MAIN)
                                NatkiPill(onClick = actions.importMusic, label = strings.accounts.title, icon = R.drawable.ic_import)
                            }
                        }
                        Suggestions(state.suggested<HomeItem.Collection>(), actions)
                    }
                }
                if (state.deleted.isNotEmpty()) item(key = "deleted") { DeletedRow(state.deleted, openDeleted) }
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
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(
            text = NatkiTheme.strings.screens.startWith,
            style = NatkiTypography.display(17f, NatkiTheme.colors.textPrimary),
            modifier = Modifier.padding(start = TEXT_EDGE - PAGE_EDGE).semantics { heading() },
        )
        LazyRow(Modifier.toTheEdges(PAGE_EDGE), contentPadding = PaddingValues(horizontal = TEXT_EDGE), horizontalArrangement = Arrangement.spacedBy(GRID_GAP)) {
            items(items, key = { it.key }) { item ->
                ItemCard(item, actions.open)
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
    var removing by remember { mutableStateOf<List<UserPlaylist>?>(null) }
    EditPage(
        items = shown,
        keyed = { rows -> rows.map { Keyed(it.id, it) } },
        isCovered = isCovered,
        done = done,
        move = { from, to ->
            val moved = shown.map { it.id }.toMutableList().apply { add(to, removeAt(from)) }
            // The ones a filter hides keep their places
            actions.playlist.arrange(orderWith(all.map { it.id }, moved))
        },
        tools = { chosen ->
            val allPinned = chosen.isNotEmpty() && chosen.all { it.isPinned }
            listOf(
                ChosenTool(R.drawable.ic_pin, if (allPinned) strings.unpinFromHome else words.pinChosen, enabled = chosen.isNotEmpty()) {
                    actions.playlist.pinAll(chosen, !allPinned)
                    done()
                },
                ChosenTool(R.drawable.ic_download, strings.downloads.download, enabled = chosen.any { it.songs.isNotEmpty() }) {
                    actions.download(chosen.flatMap { it.songs }.distinctBy { it.id })
                    done()
                },
                ChosenTool(R.drawable.ic_trash, strings.delete, enabled = chosen.isNotEmpty(), isDanger = true) { removing = chosen },
            )
        },
    ) { playlist, modifier, pick, trailing ->
        CoverRow(playlist.name, playlist.detail(), modifier, playlist.isPinned, onClick = pick, trailing = trailing) { PlaylistCover(playlist, 54.dp, 10.dp) }
    }
    removing?.let { chosen ->
        val hasOwn = chosen.any { it.saved == null }
        DeletePlaylistsDialog(
            title = words.removeChosenTitle(chosen.size),
            note = words.removeChosenNote.takeIf { hasOwn },
            isShared = hasOwn && actions.playlist.isShared(),
            delete = { everywhere ->
                removing = null
                actions.playlist.deleteAll(chosen.mapTo(HashSet()) { it.id }, everywhere)
                done()
            },
            onDismiss = { removing = null },
        )
    }
}

@DrawableRes
private fun sortIcon(sort: PlaylistSort): Int = when (sort) {
    PlaylistSort.RECENT -> R.drawable.ic_clock
    PlaylistSort.NAME -> R.drawable.ic_sort_az
    PlaylistSort.NEWEST -> R.drawable.ic_calendar
    PlaylistSort.OWN -> R.drawable.ic_list
}
