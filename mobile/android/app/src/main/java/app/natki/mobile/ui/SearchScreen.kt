package app.natki.mobile.ui

import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.ScrollableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.graphics.ColorUtils
import app.natki.mobile.R
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.FoundItems
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.Mood
import app.natki.mobile.core.SearchScope
import app.natki.mobile.core.Track
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.PlanetLoading
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.UnfoldingPage
import app.natki.mobile.ui.components.rememberPress
import app.natki.mobile.ui.components.rememberUnfoldState
import app.natki.mobile.ui.theme.NatkiTheme

private val GRID_GAP = 14.dp

@Composable
fun SearchScreen(
    search: SearchModel,
    onPlayQueue: (List<Track>, Int) -> Unit,
    onOpenCollection: (String, CollectionKind, String, String) -> Unit,
) {
    val state by search.state.collectAsState()
    val strings = NatkiTheme.strings
    val focus = LocalFocusManager.current
    val open = remember(onPlayQueue, onOpenCollection) { OpenItem(onPlayQueue, onOpenCollection) }
    val submit: (String) -> Unit = {
        focus.clearFocus()
        search.submit(it)
    }
    LaunchedEffect(Unit) { search.loadMoods() }

    Box(modifier = Modifier.fillMaxSize()) {
        Column(modifier = Modifier.fillMaxSize().imePadding()) {
            Column(
                modifier = Modifier.padding(horizontal = TEXT_EDGE).padding(top = 12.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                PageTitle(strings.navSearch)
                NatkiField(
                    value = state.query,
                    onValueChange = search::type,
                    placeholder = strings.searchPlaceholder,
                    icon = R.drawable.ic_search,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                    keyboardActions = KeyboardActions(onSearch = { submit(state.query) }),
                    trailing = if (state.query.isNotEmpty()) {
                        { GlyphButton(R.drawable.ic_close, strings.clear, { search.type("") }, tint = NatkiTheme.colors.textSecondary, size = 14.dp) }
                    } else {
                        null
                    },
                )
                // There is nothing to choose between before something was searched for
                if (state.page != SearchPage.IDLE && state.page != SearchPage.TYPING) {
                    NatkiDropletSegmentedBar(
                        items = SearchScope.entries,
                        selected = state.scope,
                        onSelect = {
                            focus.clearFocus()
                            search.setScope(it)
                        },
                        label = { scope ->
                            when (scope) {
                                SearchScope.SONGS -> strings.searchScopeSongs
                                SearchScope.PLAYLISTS -> strings.searchScopePlaylists
                                SearchScope.ALBUMS -> strings.searchScopeAlbums
                            }
                        },
                    )
                }
            }

            when (state.page) {
                SearchPage.IDLE -> IdlePage(state, search, submit)
                SearchPage.TYPING -> Hints(state, submit, open)
                SearchPage.LOADING -> PlanetLoading()
                SearchPage.FAILED -> PlanetNote(title = strings.searchErrorFallback) {
                    NatkiPill(onClick = { submit(state.query) }, label = strings.retry, tone = PillTone.MAIN)
                }
                SearchPage.NOTHING -> PlanetNote(title = strings.searchNothingFound)
                // Every list starts at its own top
                SearchPage.RESULTS -> key(state.searched, state.scope) { state.shown?.let { Results(it, state.moreFailed, search::more, open) } }
            }
        }

        UnfoldingPage(state.openMood, rememberUnfoldState(isOpen = state.openMood != null)) { mood ->
            MoodPage(mood, back = search::closeMood, retry = { search.openMood(mood.mood) }, open)
        }
    }
}

/** What a tap on something found does. */
private class OpenItem(val play: (List<Track>, Int) -> Unit, val collection: (String, CollectionKind, String, String) -> Unit) {
    fun collection(item: HomeItem.Collection) = collection(item.id, item.kind, item.title, item.thumbnail)
}

/** The keyboard lies over half of the list, whoever scrolls wants to see it. */
@Composable
private fun PutKeyboardAway(list: ScrollableState) {
    val focus = LocalFocusManager.current
    LaunchedEffect(list.isScrollInProgress) { if (list.isScrollInProgress) focus.clearFocus() }
}

/** Covers in as many columns as there is room for, [side] is how wide one is. */
@Composable
private fun CoverGrid(top: Dp = 14.dp, content: LazyGridScope.(side: Dp) -> Unit) {
    BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val room = maxWidth - TEXT_EDGE * 2
        val columns = ((room + GRID_GAP) / (160.dp + GRID_GAP)).toInt().coerceAtLeast(2)
        val side = (room - GRID_GAP * (columns - 1)) / columns
        val grid = rememberLazyGridState()
        PutKeyboardAway(grid)
        LazyVerticalGrid(
            columns = GridCells.Fixed(columns),
            state = grid,
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(start = TEXT_EDGE, end = TEXT_EDGE, top = top, bottom = DOCK_ROOM),
            horizontalArrangement = Arrangement.spacedBy(GRID_GAP),
        ) { content(side) }
    }
}

private fun LazyGridScope.wide(key: String, content: @Composable () -> Unit) =
    item(key = key, span = { GridItemSpan(maxLineSpan) }, contentType = key) { content() }

private fun LazyGridScope.covers(items: List<HomeItem>, side: Dp, open: OpenItem) =
    items(items, key = { it.key }, contentType = { "cover" }) { item ->
        val openMenu = LocalSongRows.current.openMenu
        Box(modifier = Modifier.padding(bottom = 18.dp)) {
            when (item) {
                is HomeItem.Song -> CoverCard(item.track.title, item.track.artist, item.track.thumbnail, side, { openMenu(SongMenu(item.track)) }) {
                    open.play(listOf(item.track), 0)
                }
                is HomeItem.Collection -> CoverCard(item.title, item.subtitle, item.thumbnail, side) { open.collection(item) }
            }
        }
    }

// ---- nothing typed yet

@Composable
private fun IdlePage(state: SearchUiState, search: SearchModel, submit: (String) -> Unit) {
    val moods = state.moods
    if (state.recent.isEmpty() && moods.isNullOrEmpty()) {
        return if (moods == null) PlanetLoading() else PlanetNote(title = NatkiTheme.strings.searchEmptyIdle)
    }
    CoverGrid(top = 8.dp) {
        if (state.recent.isNotEmpty()) wide("recent") { RecentSearches(state.recent, submit, search::forget, search::forgetAll) }
        moods.orEmpty().forEachIndexed { at, group ->
            wide("group-$at") { ShelfTitle(at + 1, group.title, Modifier.padding(top = if (at == 0 && state.recent.isEmpty()) 8.dp else 20.dp, bottom = 12.dp)) }
            items(group.moods, key = { "$at/${it.browseId}/${it.params}" }, contentType = { "mood" }) { MoodTile(it, search) }
        }
    }
}

@Composable
private fun RecentSearches(queries: List<String>, onSearch: (String) -> Unit, onRemove: (String) -> Unit, onClear: () -> Unit) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    Column {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(strings.recentSearchesTitle, color = colors.textSecondary, fontSize = 13.sp, modifier = Modifier.weight(1f))
            TextButton(onClick = onClear) { Text(strings.clear, color = colors.textSecondary, fontSize = 13.sp) }
        }
        // One line of them, the moods below stay in sight
        LazyRow(Modifier.toTheEdges(), contentPadding = PaddingValues(horizontal = TEXT_EDGE), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            items(queries, key = { it }) { query ->
                Row(
                    modifier = Modifier
                        .animateItem()
                        .height(44.dp)
                        .clip(CircleShape)
                        .background(colors.surface)
                        .border(1.dp, colors.borderSubtle, CircleShape)
                        .clickable { onSearch(query) }
                        .padding(start = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(query, color = colors.textPrimary, fontSize = 13.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 200.dp))
                    Box(modifier = Modifier.size(44.dp).clickable { onRemove(query) }, contentAlignment = Alignment.Center) {
                        Glyph(R.drawable.ic_close, "${strings.delete} $query", colors.textTertiary, 11.dp)
                    }
                }
            }
        }
    }
}

/** Out over the grid's own margins, a shelf runs to the edge of the screen. */
private fun Modifier.toTheEdges() = layout { measurable, constraints ->
    val edge = TEXT_EDGE.roundToPx()
    val row = measurable.measure(constraints.copy(minWidth = constraints.maxWidth + edge * 2, maxWidth = constraints.maxWidth + edge * 2))
    layout(constraints.maxWidth, row.height) { row.place(-edge, 0) }
}

/** The desktop's desaturate_dark in native/src/pages/search.rs: YouTube's colours are far too loud for a page of them. */
private fun calm(color: Color): Color {
    val hsl = FloatArray(3)
    ColorUtils.colorToHSL(color.toArgb(), hsl)
    hsl[1] = hsl[1].coerceAtMost(0.32f)
    hsl[2] = hsl[2].coerceIn(0.10f, 0.22f)
    return Color(ColorUtils.HSLToColor(hsl))
}

@Composable
private fun MoodTile(mood: Mood, search: SearchModel) {
    val colors = NatkiTheme.colors
    val shape = RoundedCornerShape(14.dp)
    val press = rememberPress(0.97f)
    val own = mood.color?.let(::Color) ?: colors.surfaceHover
    val ground = remember(own) { Brush.horizontalGradient(listOf(calm(own), colors.surface)) }
    val cover by produceState(search.knownCover(mood), mood) { value = search.cover(mood) }
    Box(
        modifier = Modifier
            .padding(bottom = GRID_GAP)
            .fillMaxWidth()
            .then(press.modifier)
            .height(76.dp)
            .clip(shape)
            .drawBehind {
                drawRect(ground)
                drawRect(own, size = Size(3.dp.toPx(), size.height))
            }
            .border(1.dp, colors.borderSubtle, shape)
            .clickable(press.source, LocalIndication.current) { search.openMood(mood) },
    ) {
        // Stands in the corner and is cut off there, like on the desktop's tiles
        cover?.let { ArtworkBox(it, 58.dp, 10.dp, Modifier.align(Alignment.BottomEnd).offset(x = 6.dp, y = 10.dp)) }
        Text(
            text = mood.title,
            color = colors.textPrimary,
            fontSize = 14.sp,
            lineHeight = 18.sp,
            fontWeight = FontWeight.Bold,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.align(Alignment.CenterStart).padding(start = 16.dp, end = 60.dp),
        )
    }
}

@Composable
private fun MoodPage(open: OpenMood, back: () -> Unit, retry: () -> Unit, openItem: OpenItem) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val wash = remember(open.mood) { open.mood.color?.let { calm(Color(it)) } ?: colors.canvas }
    val clock = WindowInsets.statusBars.getTop(LocalDensity.current).toFloat()
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(colors.canvas)
            // Up behind the clock too, the page itself starts under it
            .drawBehind {
                val end = 220.dp.toPx()
                drawRect(Brush.verticalGradient(listOf(wash, colors.canvas), -clock, end), Offset(0f, -clock), Size(size.width, clock + end))
            },
    ) {
        Box(modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp)) { GlyphButton(R.drawable.ic_arrow_left, strings.back, back) }
        val items = open.items
        if (items.isNullOrEmpty()) {
            PageTitle(open.mood.title, Modifier.padding(horizontal = TEXT_EDGE))
            if (items == null && !open.failed) PlanetLoading() else PlanetNote(title = strings.collectionLoadError) {
                NatkiPill(onClick = retry, label = strings.retry, tone = PillTone.MAIN)
            }
        } else {
            CoverGrid(top = 0.dp) { side ->
                wide("title") { PageTitle(open.mood.title, Modifier.padding(bottom = 18.dp)) }
                covers(items, side, openItem)
            }
        }
    }
}

// ---- typing

@Composable
private fun Hints(state: SearchUiState, submit: (String) -> Unit, open: OpenItem) {
    val colors = NatkiTheme.colors
    val typed = state.query.trim()
    // What was typed stands first, whether YouTube has anything to add or not
    val queries = remember(typed, state.hints) { listOf(typed) + state.hints?.queries.orEmpty().filter { !it.equals(typed, ignoreCase = true) } }
    val list = rememberLazyListState()
    PutKeyboardAway(list)
    LazyColumn(
        state = list,
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = PAGE_EDGE, end = PAGE_EDGE, top = 10.dp, bottom = DOCK_ROOM),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        items(queries, contentType = { "query" }) { query ->
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(48.dp)
                    .clip(RoundedCornerShape(12.dp))
                    .clickable { submit(query) }
                    .padding(horizontal = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Glyph(R.drawable.ic_search, null, colors.textTertiary, 15.dp)
                Text(query, color = colors.textPrimary, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        items(state.hints?.items.orEmpty(), key = { it.key }, contentType = { "item" }) { FoundRow(it, open) { song -> open.play(listOf(song), 0) } }
    }
}

// ---- found

@Composable
private fun FoundRow(item: HomeItem, open: OpenItem, play: (Track) -> Unit) {
    when (item) {
        is HomeItem.Song -> TrackRow(track = item.track, onPlay = { play(item.track) })
        is HomeItem.Collection -> CoverRow(title = item.title, detail = item.subtitle, onClick = { open.collection(item) }) {
            ArtworkBox(url = item.thumbnail, size = 54.dp, cornerRadius = 10.dp)
        }
    }
}

@Composable
private fun Results(found: FoundItems, moreFailed: Boolean, more: () -> Unit, open: OpenItem) {
    val songs = remember(found.items) { found.items.filterIsInstance<HomeItem.Song>().map { it.track } }
    if (songs.isEmpty()) {
        return CoverGrid { side ->
            covers(found.items, side, open)
            if (found.more != null) wide("more") { MoreFound(found.more, moreFailed, more) }
        }
    }
    val list = rememberLazyListState()
    PutKeyboardAway(list)
    LazyColumn(
        state = list,
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = PAGE_EDGE, end = PAGE_EDGE, top = 10.dp, bottom = DOCK_ROOM),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        items(found.items, key = { it.key }, contentType = { "item" }) { item ->
            FoundRow(item, open) { song -> open.play(songs, songs.indexOf(song)) }
        }
        if (found.more != null) item(key = "more") { MoreFound(found.more, moreFailed, more) }
    }
}

/** Stands at the end of what is there, and coming into sight is what asks for more. */
@Composable
private fun MoreFound(token: String, failed: Boolean, more: () -> Unit) {
    LaunchedEffect(token) { more() }
    MoreRow(isLoading = !failed, error = NatkiTheme.strings.searchMoreError, onRetry = more)
}
