package app.natki.mobile.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.SearchScope
import app.natki.mobile.core.Track
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.PlanetLoading
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.theme.NatkiTheme
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.flow.map

@Composable
fun SearchScreen(
    state: NatkiUiState,
    onQueryChange: (String) -> Unit,
    onScopeChange: (SearchScope) -> Unit,
    onSubmitSearch: (String?) -> Unit,
    onRemoveRecentSearch: (String) -> Unit,
    onClearRecentSearches: () -> Unit,
    onPlayQueue: (List<Track>, Int) -> Unit,
    onOpenCollection: (String, CollectionKind, String, String) -> Unit,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings

    Column(modifier = Modifier.fillMaxSize().imePadding()) {
        Column(
            modifier = Modifier.padding(horizontal = TEXT_EDGE).padding(top = 12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            PageTitle(strings.navSearch)
            NatkiField(
                value = state.searchQuery,
                onValueChange = onQueryChange,
                placeholder = strings.searchPlaceholder,
                icon = R.drawable.ic_search,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { onSubmitSearch(null) }),
                trailing = if (state.searchQuery.isNotEmpty()) {
                    { GlyphButton(R.drawable.ic_close, strings.clear, { onQueryChange("") }, tint = colors.textSecondary, size = 14.dp) }
                } else {
                    null
                },
            )
            NatkiDropletSegmentedBar(
                items = SearchScope.entries,
                selected = state.searchScope,
                onSelect = onScopeChange,
                label = { scope ->
                    when (scope) {
                        SearchScope.SONGS -> strings.searchScopeSongs
                        SearchScope.PLAYLISTS -> strings.searchScopePlaylists
                        SearchScope.ALBUMS -> strings.searchScopeAlbums
                    }
                },
            )
        }

        when {
            state.isSearching -> PlanetLoading()
            state.searchError != null -> PlanetNote(title = state.searchError) {
                NatkiPill(onClick = { onSubmitSearch(null) }, label = strings.retry, tone = PillTone.MAIN)
            }
            state.searchItems.isNotEmpty() -> SearchResults(state.searchItems, onPlayQueue, onOpenCollection)
            state.searchQuery.isBlank() && state.recentSearches.isNotEmpty() ->
                RecentSearches(state.recentSearches, { onSubmitSearch(it) }, onRemoveRecentSearch, onClearRecentSearches)
            else -> PlanetNote(title = if (state.searchQuery.isBlank()) strings.searchEmptyIdle else strings.searchEmptyReady)
        }
    }
}

@Composable
private fun SearchResults(
    items: List<HomeItem>,
    onPlayQueue: (List<Track>, Int) -> Unit,
    onOpenCollection: (String, CollectionKind, String, String) -> Unit,
) {
    val songPool = remember(items) { items.filterIsInstance<HomeItem.Song>().map { it.track } }
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = PAGE_EDGE, end = PAGE_EDGE, top = 10.dp, bottom = DOCK_ROOM),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        itemsIndexed(items, key = { idx, item -> "${item.key}-$idx" }) { _, item ->
            when (item) {
                is HomeItem.Song -> TrackRow(
                    track = item.track,
                    onPlay = { onPlayQueue(songPool, songPool.indexOfFirst { it.id == item.track.id }.coerceAtLeast(0)) },
                )
                is HomeItem.Collection -> CoverRow(
                    title = item.title,
                    detail = item.subtitle,
                    onClick = { onOpenCollection(item.id, item.kind, item.title, item.thumbnail) },
                ) { ArtworkBox(url = item.thumbnail, size = 54.dp, cornerRadius = 10.dp) }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun RecentSearches(queries: List<String>, onSearch: (String) -> Unit, onRemove: (String) -> Unit, onClear: () -> Unit) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = TEXT_EDGE)
            .padding(top = 10.dp, bottom = DOCK_ROOM),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(strings.recentSearchesTitle, color = colors.textSecondary, fontSize = 13.sp, modifier = Modifier.weight(1f))
            TextButton(onClick = onClear) { Text(strings.clear, color = colors.textSecondary, fontSize = 13.sp) }
        }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            queries.forEach { query ->
                Row(
                    modifier = Modifier
                        .height(40.dp)
                        .clip(CircleShape)
                        .background(colors.surface)
                        .border(1.dp, colors.borderSubtle, CircleShape)
                        .clickable { onSearch(query) }
                        .padding(start = 14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Glyph(R.drawable.ic_clock, null, colors.textTertiary, 13.dp)
                    Text(
                        text = query,
                        color = colors.textPrimary,
                        fontSize = 13.5.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false).padding(start = 8.dp),
                    )
                    Box(modifier = Modifier.size(40.dp).clickable { onRemove(query) }, contentAlignment = Alignment.Center) {
                        Glyph(R.drawable.ic_close, "${strings.delete} $query", colors.textTertiary, 11.dp)
                    }
                }
            }
        }
    }
}
