package app.natki.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.HomeSection
import app.natki.mobile.core.PlaylistSort
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.core.arranged
import app.natki.mobile.ui.components.LikedCover
import app.natki.mobile.ui.components.PlanetLoading
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.Swap
import app.natki.mobile.ui.components.stepsAside
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import java.util.Calendar
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.flow.map

class HomeActions(
    val playQueue: (List<Track>, Int) -> Unit,
    val togglePlay: () -> Unit,
    val openLiked: () -> Unit,
    val openUserPlaylist: (UserPlaylist) -> Unit,
    val openCollection: (String, CollectionKind, String, String) -> Unit,
    val refresh: () -> Unit,
)

/** What Home knows about the player. [isCovered] says the player lies over it, so nothing on it needs to move. */
data class Listening(val song: Track?, val isPlaying: Boolean, val isCovered: Boolean)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HomeScreen(state: NatkiUiState, listening: Listening, topInset: Dp, actions: HomeActions) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val openMenu = LocalSongRows.current.openMenu
    val hour = remember { Calendar.getInstance().get(Calendar.HOUR_OF_DAY) }
    val shelves = if (state.homeZenMode) emptyList() else state.homeSections
    val pool = remember(state.likedSongs, state.playlists, state.recentSongs, shelves) {
        (state.likedSongs + state.playlists.flatMap { it.songs } + state.recentSongs + shelves.flatMap { it.items }.filterIsInstance<HomeItem.Song>().map { it.track })
            .distinctBy { it.id }
    }
    val cards = remember(listening.song, state.recentSongs, pool.size >= 4, shelves, strings, state.profile.name) {
        val resume = listening.song?.let { now -> listOf(now) + state.recentSongs.filter { it.id != now.id } } ?: state.recentSongs
        bannerCards(strings.screens, hour, resume, pool, shelves, state.profile.name)
    }
    val list = rememberLazyListState()
    val refreshing = state.isLoadingHome && state.homeSections.isNotEmpty()
    val pull = rememberPullToRefreshState()

    PullToRefreshBox(
        isRefreshing = refreshing,
        onRefresh = actions.refresh,
        modifier = Modifier.fillMaxSize(),
        state = pull,
        indicator = {
            PullToRefreshDefaults.Indicator(pull, refreshing, Modifier.align(Alignment.TopCenter).padding(top = topInset))
        },
    ) {
        LazyColumn(
            state = list,
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(bottom = DOCK_ROOM),
        ) {
            item(key = "top") {
                Column(modifier = Modifier.padding(bottom = SHELF_GAP), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                    Box {
                        if (cards.isNotEmpty()) HomeBanner(cards, pool, listening, state.bannerTurns, bannerHeight(topInset), actions)
                        Text(
                            text = "Natki",
                            style = NatkiTypography.display(20f, colors.textPrimary),
                            modifier = Modifier.padding(top = topInset + 12.dp).padding(horizontal = TEXT_EDGE),
                        )
                    }
                    QuickTiles(state, actions)
                }
            }

            val hasRecent = state.recentSongs.isNotEmpty()
            if (hasRecent) {
                item(key = "recent") {
                    Shelf(index = 1, title = strings.recentlyPlayed) {
                        itemsIndexed(state.recentSongs.take(12)) { index, track ->
                            CoverCard(
                                title = track.title,
                                detail = track.artist.ifBlank { strings.unknownArtist },
                                cover = track.thumbnail,
                                onLongClick = { openMenu(SongMenu(track)) },
                            ) { actions.playQueue(state.recentSongs, index) }
                        }
                    }
                }
            }

            if (state.homeZenMode) return@LazyColumn
            if (state.homeSections.isEmpty()) {
                item(key = "waiting") {
                    Swap(state, Modifier.fillMaxWidth(), key = { it.isLoadingHome }) {
                        if (it.isLoadingHome) {
                            PlanetLoading()
                        } else {
                            PlanetNote(
                                title = if (it.homeError != null) strings.homeLoadErrorTitle else strings.homeEmptyTitle,
                                hint = it.homeError ?: strings.homeEmptyHint,
                            ) { NatkiPill(onClick = actions.refresh, label = strings.retry, tone = PillTone.MAIN) }
                        }
                    }
                }
            }
            state.homeSections.forEachIndexed { index, section -> shelf(index + if (hasRecent) 2 else 1, section, actions) }
        }
        // Once the banner has gone up, the clock doesn't stand on the songs passing under it
        Box(
            Modifier.fillMaxWidth().height(topInset).drawBehind {
                val gone = if (list.firstVisibleItemIndex > 0) 1f else (list.firstVisibleItemScrollOffset / 160.dp.toPx()).coerceAtMost(1f)
                drawRect(colors.canvas, alpha = gone * 0.94f)
            },
        )
    }
}

/** Under half the screen, so the way back to one's own music is always in sight below it. */
@Composable
private fun bannerHeight(topInset: Dp): Dp = (LocalConfiguration.current.screenHeightDp.dp * 0.42f).coerceIn(230.dp, 330.dp) + topInset

private val SHELF_GAP = 26.dp

/** Every song is a row of the page itself, a shelf put together in one go would hold up the scrolling. */
private fun LazyListScope.shelf(number: Int, section: HomeSection, actions: HomeActions) {
    val collections = section.items.filterIsInstance<HomeItem.Collection>()
    val songs = section.items.filterIsInstance<HomeItem.Song>().map { it.track }
    val rows = songs.take(6)
    item(key = section.id, contentType = if (collections.isEmpty()) "title" else "shelf") {
        Box(stepsAside()) {
            if (collections.isEmpty()) {
                ShelfTitle(number, section.title, Modifier.padding(horizontal = TEXT_EDGE).padding(bottom = 8.dp))
            } else {
                Shelf(number, section.title, last = rows.isEmpty()) {
                    items(collections, key = { it.key }) { item ->
                        CoverCard(item.title, item.subtitle, item.thumbnail) { actions.openCollection(item.id, item.kind, item.title, item.thumbnail) }
                    }
                }
            }
        }
    }
    itemsIndexed(rows, key = { at, track -> "${section.id}/$at/${track.id}" }, contentType = { _, _ -> "song" }) { at, track ->
        TrackRow(
            track = track,
            onPlay = { actions.playQueue(songs, at) },
            modifier = stepsAside().padding(horizontal = PAGE_EDGE).padding(bottom = if (at == rows.lastIndex) SHELF_GAP else 2.dp),
        )
    }
}

@Composable
private fun Shelf(index: Int, title: String, last: Boolean = true, cards: LazyListScope.() -> Unit) {
    Column(modifier = Modifier.padding(bottom = if (last) SHELF_GAP else 8.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        ShelfTitle(index, title, Modifier.padding(horizontal = TEXT_EDGE))
        // Runs to the edge of the screen, a card cut off there says there are more
        LazyRow(
            contentPadding = PaddingValues(horizontal = TEXT_EDGE),
            horizontalArrangement = Arrangement.spacedBy(14.dp),
            content = cards,
        )
    }
}

/** The way back to one's own music: liked songs and playlists, two in a row, and one left over takes a row to itself. */
@Composable
private fun QuickTiles(state: NatkiUiState, actions: HomeActions) {
    val strings = NatkiTheme.strings
    val playlists = remember(state.playlists) { state.playlists.arranged(PlaylistSort.RECENT).take(3) }
    val tiles = buildList<@Composable (Modifier) -> Unit> {
        add { modifier ->
            QuickTile(strings.filterLiked, strings.songsCount(state.likedSongs.size), modifier, actions.openLiked) { LikedCover(state.likedSongs, 44.dp, 9.dp) }
        }
        playlists.forEach { playlist ->
            add { modifier ->
                QuickTile(playlist.name, playlist.detail(), modifier, { actions.openUserPlaylist(playlist) }) {
                    PlaylistCover(playlist, 44.dp, 9.dp)
                }
            }
        }
    }
    Column(modifier = Modifier.padding(horizontal = PAGE_EDGE), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        tiles.chunked(2).forEach { pair ->
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { pair.forEach { tile -> tile(Modifier.weight(1f)) } }
        }
    }
}
