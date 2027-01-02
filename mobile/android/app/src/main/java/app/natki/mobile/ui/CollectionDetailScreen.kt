package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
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
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.IntState
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.withFrameNanos
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.CollectionDetail
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.LibrarySearch
import app.natki.mobile.core.TextFold
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.core.phone.isOnPhone
import app.natki.mobile.ui.components.LikedCover
import app.natki.mobile.ui.components.NatkiDialog
import app.natki.mobile.ui.components.NatkiMenu
import app.natki.mobile.ui.components.PlanetLoading
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.RisesIn
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.components.Swap
import app.natki.mobile.ui.components.coverLandsHere
import app.natki.mobile.ui.components.keyed
import app.natki.mobile.ui.components.stepsAside
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import coil.compose.AsyncImage
import coil.request.ImageRequest
import coil.size.Precision
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What the page is doing, one further in than the other. */
private enum class CollectionStep { BROWSE, FIND, EDIT }

private enum class TrackSort {
    DEFAULT,
    TITLE,
    ARTIST,
    DURATION,
}

@DrawableRes
private fun sortIcon(sort: TrackSort): Int = when (sort) {
    TrackSort.DEFAULT -> R.drawable.ic_queue
    TrackSort.TITLE -> R.drawable.ic_sort_az
    TrackSort.ARTIST -> R.drawable.ic_artist
    TrackSort.DURATION -> R.drawable.ic_clock
}

class CollectionActions(
    val back: () -> Unit,
    val retry: () -> Unit,
    val retryMore: () -> Unit,
    /** Without a word about shuffling it stays as it is, as when a song in the list is touched. */
    val play: (songs: List<Track>, start: Int, shuffle: Boolean?) -> Unit,
    val playlist: PlaylistActions,
    val removeSongs: (List<Track>) -> Unit,
    val download: (List<Track>) -> Unit,
    val openSearch: () -> Unit,
    val moveSong: (Int, Int) -> Unit,
    val playNext: (List<Track>) -> Unit,
    val addToQueue: (List<Track>) -> Unit,
    val openArtist: (id: String, name: String) -> Unit,
    val share: (CollectionDetail) -> Unit,
)

@Composable
fun CollectionDetailScreen(
    detail: CollectionDetail,
    isLoading: Boolean,
    isLoadingMore: Boolean,
    error: String?,
    isCovered: Boolean,
    isSaved: Boolean,
    actions: CollectionActions,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val isUserPlaylist = detail.kind == CollectionKind.USER_PLAYLIST
    val picks = LocalSongPicks.current

    var sortMode by remember(detail.id) { mutableStateOf(TrackSort.DEFAULT) }
    var sortDesc by remember(detail.id) { mutableStateOf(false) }
    var showSort by remember { mutableStateOf(false) }
    var showMenu by remember { mutableStateOf(false) }
    // Null while nothing is being looked for
    var query by remember(detail.id) { mutableStateOf<String?>(null) }
    var editing by remember(detail.id) { mutableStateOf(false) }

    val songs = remember(detail.songs, sortMode, sortDesc) {
        val sorted = when (sortMode) {
            TrackSort.DEFAULT -> detail.songs
            TrackSort.TITLE -> detail.songs.sortedBy { TextFold.normalizeVi(it.title) }
            TrackSort.ARTIST -> detail.songs.sortedBy { TextFold.normalizeVi(it.artist) }
            TrackSort.DURATION -> detail.songs.sortedBy { it.durationSecs ?: 0L }
        }
        if (sortDesc && sortMode != TrackSort.DEFAULT) sorted.reversed() else sorted
    }
    val numbers = remember(detail.songs, detail.kind) {
        if (detail.kind == CollectionKind.YT_ALBUM) detail.songs.withIndex().associate { (at, song) -> song.id to at + 1 } else emptyMap()
    }
    val list = rememberLazyListState()
    val ready = rememberFilling(list, detail.songs.size)
    val cover = detail.thumbnail.ifBlank { detail.songs.firstOrNull()?.thumbnail.orEmpty() }
    // Opened after the player was put together it would be asked before it, even when the player lies on top
    BackHandler(enabled = !isCovered) { if (query != null) query = null else actions.back() }

    // Autoplay goes on from a playlist with songs that aren't on it
    val playingId = LocalSongRows.current.currentId
    val isOnPage = remember(detail.songs, playingId) { detail.songs.any { it.id == playingId } }
    val play = playPart(detail.id.takeIf { isOnPage }) { actions.play(songs, 0, false) }

    val step = if (editing) CollectionStep.EDIT else if (query != null) CollectionStep.FIND else CollectionStep.BROWSE
    Swap(step, Modifier.fillMaxSize(), comes = RisesIn) { now ->
        when (now) {
            // Every song in its own order, moving one within a sorted list would land it somewhere else
            CollectionStep.EDIT -> EditSongs(detail.songs, isCovered, actions) { editing = false }
            CollectionStep.FIND -> FindSongs(query.orEmpty(), { query = it }, { query = null }, songs, actions)
            CollectionStep.BROWSE -> Box(modifier = Modifier.fillMaxSize()) {
                if (detail.kind != CollectionKind.LIKED_SONGS) CoverWash(cover, list)
                Column(modifier = Modifier.fillMaxSize()) {
                    PageTop(
                        title = detail.title,
                        list = list,
                        back = actions.back,
                        cover = { CollectionCover(detail, it, 7.dp) },
                        play = if (songs.isEmpty()) null else ({ PlayPartDisc(play, strings.playAll, R.drawable.ic_play) }),
                        rest = {
                            if (detail.kind != CollectionKind.LIKED_SONGS && detail.id.isNotEmpty()) GlassDisc(R.drawable.ic_more, strings.moreOptions, { showMenu = true })
                        },
                    ) { if (detail.songs.size > 1) GlassDisc(R.drawable.ic_search, strings.filterTracksPlaceholder, { query = "" }) }
                    LazyColumn(
                        state = list,
                        modifier = Modifier.fillMaxSize(),
                        contentPadding = PaddingValues(start = PAGE_EDGE, end = PAGE_EDGE, bottom = DOCK_ROOM),
                        verticalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        item(key = "header") {
                            CollectionHeader(
                                detail = detail,
                                // Counted once every song is here, a number that grows says nothing
                                isWhole = !isLoading && !isLoadingMore && detail.more == null,
                            ) { if (isLoading || songs.isNotEmpty()) HeaderButtons(detail, songs, play, isSaved, actions) }
                        }
                        if (isLoading) {
                            item { PlanetLoading() }
                        } else if (error != null) {
                            item {
                                PlanetNote(title = error) { NatkiPill(onClick = actions.retry, label = strings.retry, tone = PillTone.MAIN) }
                            }
                        } else if (songs.isEmpty()) {
                            item {
                                PlanetNote(title = if (detail.kind == CollectionKind.LIKED_SONGS) strings.emptyLikedHint else strings.collectionEmpty) {
                                    NatkiPill(actions.openSearch, label = strings.navSearch, icon = R.drawable.ic_search, tone = PillTone.MAIN)
                                }
                            }
                        } else {
                            if (songs.size > 1) {
                                item(key = "tools") {
                                    Box(Modifier.padding(horizontal = TEXT_EDGE - PAGE_EDGE)) {
                                        ListTools(
                                            title = null,
                                            sort = sortLabel(sortMode),
                                            arrange = { showSort = true },
                                            editLabel = if (isUserPlaylist) strings.screens.edit else strings.own.select,
                                            edit = { if (isUserPlaylist) editing = true else picks.start() },
                                        )
                                    }
                                }
                            }
                            itemsIndexed(if (ready.intValue < songs.size) songs.subList(0, ready.intValue) else songs, key = { idx, t -> "${t.id}-$idx" }, contentType = { _, _ -> "song" }) { index, track ->
                                TrackRow(
                                    track = track,
                                    onPlay = { actions.play(songs, index, null) },
                                    modifier = stepsAside(),
                                    number = numbers[track.id],
                                    onRemove = if (isUserPlaylist) ({ actions.removeSongs(listOf(track)) }) else null,
                                )
                            }
                            if (detail.more != null && ready.intValue >= songs.size) {
                                item(key = "more-songs") { MoreRow(isLoadingMore, strings.moreSongsError, actions.retryMore) }
                            }
                        }
                    }
                }
            }
        }
    }

    if (showSort) {
        NatkiMenu({ showSort = false }, title = strings.screens.sortBy) { close ->
            TrackSort.entries.forEach { mode ->
                val isOn = mode == sortMode
                SheetRow(
                    icon = sortIcon(mode),
                    label = sortLabel(mode),
                    // Asking for the same order again turns it around
                    onClick = {
                        close {
                            sortDesc = isOn && !sortDesc
                            sortMode = mode
                        }
                    },
                    isOn = isOn,
                    isDown = sortDesc.takeIf { mode != TrackSort.DEFAULT },
                )
            }
        }
    }
    if (showMenu) {
        if (isUserPlaylist) {
            val playlist = UserPlaylist(detail.id, detail.title, detail.songs.size, detail.songs, detail.isPinned)
            PlaylistMenu(playlist, actions.playlist, onPage = true) { showMenu = false }
        } else {
            FoundMenu(detail, actions) { showMenu = false }
        }
    }
}

/** What can be done with an album or a playlist from YouTube. Playing, saving and downloading have their buttons on the page. */
@Composable
private fun FoundMenu(detail: CollectionDetail, actions: CollectionActions, onDismiss: () -> Unit) {
    val strings = NatkiTheme.strings
    NatkiMenu(onDismiss, title = detail.title) { close ->
        if (detail.songs.isNotEmpty()) {
            SheetRow(R.drawable.ic_playlist_play, strings.playNext, { close { actions.playNext(detail.songs) } })
            SheetRow(R.drawable.ic_queue_music, strings.addToQueue, { close { actions.addToQueue(detail.songs) } })
        }
        detail.artists.forEach { artist ->
            val id = artist.id ?: return@forEach
            val label = if (detail.artists.size == 1) strings.people.goToArtist else artist.name
            SheetRow(R.drawable.ic_artist, label, { close { actions.openArtist(id, artist.name) } })
        }
        if (detail.kind != CollectionKind.PHONE) SheetRow(R.drawable.ic_share, strings.people.share, { close { actions.share(detail) } })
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

/**
 * How many songs are on the page so far. All the rows of a screen put together in one go hold up the page before it even
 * starts to open, a few with every picture are there just as soon as they can be seen.
 */
@Composable
private fun rememberFilling(list: LazyListState, count: Int): IntState {
    val calm = NatkiTheme.reduceMotion
    // A page that comes back is where it was scrolled to, and needs its rows for that
    val ready = remember { mutableIntStateOf(if (calm || list.firstVisibleItemIndex > 0 || count <= ROWS_AT_ONCE) Int.MAX_VALUE else 0) }
    LaunchedEffect(Unit) {
        while (ready.intValue < ROWS_ON_SCREEN) {
            withFrameNanos {}
            ready.intValue += ROWS_AT_ONCE
        }
        ready.intValue = Int.MAX_VALUE
    }
    return ready
}

private const val ROWS_AT_ONCE = 2
private const val ROWS_ON_SCREEN = 12

/** What starts the songs of a page, and stops them once they are what is being heard. */
class PlayPart(val isHeard: Boolean, val isPlaying: Boolean, val press: () -> Unit)

/**
 * Its name and its [cover] come up here once the large ones have gone off the top, and lead back to them. Then [play] is
 * here as well, where [rest] was: two buttons are all there is room for.
 */
@Composable
fun PageTop(
    title: String,
    list: LazyListState,
    back: () -> Unit,
    cover: @Composable (Dp) -> Unit,
    play: (@Composable () -> Unit)?,
    rest: @Composable () -> Unit,
    /** How much of the list lies under this, where it stands over the list. */
    hides: Dp = 0.dp,
    buttons: @Composable () -> Unit = {},
) {
    val hidden = with(LocalDensity.current) { hides.toPx() }
    val isPast by remember(list, hidden) {
        derivedStateOf { list.firstVisibleItemIndex > 0 || hidden > 0f && list.layoutInfo.visibleItemsInfo.firstOrNull()?.let { it.offset + it.size < hidden } == true }
    }
    val calm = NatkiTheme.reduceMotion
    val scope = rememberCoroutineScope()
    val shown by animateFloatAsState(if (isPast) 1f else 0f, tween(if (calm) 0 else NatkiMotion.TOGGLE_MS), label = "title")
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlassDisc(R.drawable.ic_arrow_left, NatkiTheme.strings.back, back)
        Row(
            modifier = Modifier
                .weight(1f)
                .height(48.dp)
                .padding(horizontal = 4.dp)
                .graphicsLayer { alpha = shown }
                .clickable(remember { MutableInteractionSource() }, indication = null, enabled = isPast) {
                    scope.launch { if (calm) list.scrollToItem(0) else list.animateScrollToItem(0) }
                }
                // The same words are right below while it can't be seen
                .clearAndSetSemantics {},
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            cover(34.dp)
            Text(
                text = title,
                style = NatkiTypography.display(17f, NatkiTheme.colors.textPrimary),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        buttons()
        Swap(isPast && play != null, align = Alignment.Center) { plays -> if (plays) play?.invoke() else rest() }
    }
}

/** [start] is only asked for while the songs of [source] aren't the ones being heard, from there on it is a pause button. */
@Composable
fun playPart(source: String?, start: () -> Unit): PlayPart {
    val heard = LocalHeard.current
    val isHeard = source != null && heard.source == source
    return PlayPart(isHeard, isHeard && heard.isPlaying, if (isHeard) heard.toggle else start)
}

/** [icon] and [label] are for what it does while nothing of the page is being heard. */
@Composable
fun PlayPartDisc(play: PlayPart, label: String, @DrawableRes icon: Int) {
    val strings = NatkiTheme.strings
    GlassDisc(
        icon = if (play.isPlaying) R.drawable.ic_pause else if (play.isHeard) R.drawable.ic_play else icon,
        label = if (play.isPlaying) strings.pause else if (play.isHeard) strings.play else label,
        onClick = play.press,
        tint = NatkiTheme.colors.accent,
    )
}

/** Large, but a screen on its side is hardly higher than that. */
@Composable
fun headerCoverSize(): Dp {
    val screen = LocalConfiguration.current
    return if (screen.screenHeightDp < 480) 116.dp else (screen.screenWidthDp.dp * 0.54f).coerceAtMost(240.dp)
}

@Composable
fun CollectionCover(detail: CollectionDetail, size: Dp, corner: Dp = size * 0.085f) {
    when (detail.kind) {
        CollectionKind.LIKED_SONGS -> LikedCover(detail.songs, size, corner)
        CollectionKind.USER_PLAYLIST -> if (detail.cover.isEmpty()) PlaylistCover(detail.songs, size, corner) else ArtworkBox(detail.cover, size, corner)
        else -> ArtworkBox(detail.thumbnail.ifBlank { detail.songs.firstOrNull()?.thumbnail.orEmpty() }, size, corner)
    }
}

@Composable
private fun CollectionHeader(detail: CollectionDetail, isWhole: Boolean, buttons: @Composable () -> Unit) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val side = headerCoverSize()
    val isLow = LocalConfiguration.current.screenHeightDp < 480
    val minutes = detail.songs.sumOf { it.durationSecs ?: 0L } / 60
    val facts = listOfNotNull(
        detail.subtitle.takeIf { it.isNotBlank() },
        strings.songsCount(detail.songs.size).takeIf { isWhole && detail.songs.isNotEmpty() },
        strings.screens.totalTime(minutes).takeIf { isWhole && minutes > 0 },
    ).joinToString(" · ")
    val words = @Composable { align: TextAlign ->
        Text(
            text = detail.title,
            style = NatkiTypography.display(24f, colors.textPrimary),
            textAlign = align,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.semantics { heading() },
        )
        // Always takes its line, or the buttons below would move from under the finger
        Text(facts, color = colors.textSecondary, fontSize = 13.sp, textAlign = align, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
    if (isLow) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(20.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.coverLandsHere()) { CollectionCover(detail, side) }
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                words(TextAlign.Start)
                buttons()
            }
        }
    } else {
        Column(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp).padding(top = 4.dp, bottom = 6.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Box(Modifier.padding(bottom = 10.dp).coverLandsHere()) { CollectionCover(detail, side) }
            words(TextAlign.Center)
            Box(Modifier.padding(top = 8.dp)) { buttons() }
        }
    }
}

@Composable
private fun HeaderButtons(detail: CollectionDetail, songs: List<Track>, play: PlayPart, isSaved: Boolean, actions: CollectionActions) {
    val strings = NatkiTheme.strings
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally),
    ) {
        val canPlay = songs.isNotEmpty()
        HeroPill(
            label = if (play.isPlaying) strings.pause else strings.playAll,
            icon = if (play.isPlaying) R.drawable.ic_pause else R.drawable.ic_play,
            onClick = play.press,
            enabled = canPlay,
            modifier = Modifier.widthIn(min = 148.dp),
        )
        CircleAction(
            icon = R.drawable.ic_shuffle,
            label = strings.shuffle,
            onClick = { actions.play(songs, 0, true) },
            enabled = canPlay,
        )
        DownloadAllButton(detail.songs)
        if (detail.kind == CollectionKind.YT_ALBUM || detail.kind == CollectionKind.YT_PLAYLIST) {
            CircleAction(
                icon = if (isSaved) R.drawable.ic_library_filled else R.drawable.ic_library,
                label = if (isSaved) strings.screens.removeFromLibrary else strings.screens.save,
                onClick = { actions.playlist.toggleSaved(detail) },
                isActive = isSaved,
                enabled = isSaved || (detail.songs.isNotEmpty() && detail.more == null),
            )
        }
    }
}

@Composable
private fun EditSongs(songs: List<Track>, isCovered: Boolean, actions: CollectionActions, done: () -> Unit) {
    val strings = NatkiTheme.strings
    var removing by remember { mutableStateOf<List<Track>?>(null) }
    EditPage(
        items = songs,
        keyed = ::keyed,
        isCovered = isCovered,
        done = done,
        move = actions.moveSong,
        tools = { chosen ->
            listOf(
                ChosenTool(R.drawable.ic_download, strings.downloads.download, enabled = chosen.any { !isOnPhone(it.id) }) {
                    actions.download(chosen)
                    done()
                },
                ChosenTool(R.drawable.ic_trash, strings.delete, enabled = chosen.isNotEmpty(), isDanger = true) { removing = chosen },
            )
        },
    ) { own, modifier, pick, trailing ->
        val track = own.shown()
        CoverRow(track.title, track.artist.ifBlank { strings.unknownArtist }, modifier, onClick = pick, trailing = trailing) { ArtworkBox(track.thumbnail, 46.dp, 8.dp) }
    }
    removing?.let { chosen ->
        NatkiDialog(
            title = strings.screens.removeSongsTitle(chosen.size),
            onDismiss = { removing = null },
            confirm = strings.delete,
            onConfirm = {
                removing = null
                actions.removeSongs(chosen)
                done()
            },
            danger = true,
            dismiss = strings.screens.keepIt,
        ) {}
    }
}

@Composable
private fun FindSongs(query: String, type: (String) -> Unit, leave: () -> Unit, songs: List<Track>, actions: CollectionActions) {
    val strings = NatkiTheme.strings
    val keyboard = LocalFocusManager.current
    val search by produceState<LibrarySearch?>(null, songs) { value = withContext(Dispatchers.Default) { LibrarySearch(emptyList(), songs) } }
    val found by produceState(songs, search, query) {
        value = if (query.isBlank()) songs else search?.let { withContext(Dispatchers.Default) { it.find(query).songs } } ?: return@produceState
    }
    Column(Modifier.fillMaxSize().imePadding()) {
        FindBar(query, type, strings.filterTracksPlaceholder, leave)
        if (found.isEmpty()) PlanetNote(title = strings.searchNothingFound)
        SongList(rememberLazyListState()) {
            itemsIndexed(found, key = { at, song -> "${song.id}-$at" }, contentType = { _, _ -> "song" }) { index, song ->
                TrackRow(song, onPlay = {
                    keyboard.clearFocus()
                    actions.play(found, index, null)
                })
            }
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
                val gone = if (list.firstVisibleItemIndex > 0) 1f else list.firstVisibleItemScrollOffset / 260.dp.toPx()
                alpha = 0.5f * (1f - gone.coerceIn(0f, 1f))
            }
            .drawWithContent {
                drawContent()
                drawRect(Brush.verticalGradient(0f to canvas.copy(alpha = 0.15f), 1f to canvas))
            },
    )
}

private const val WASH_PIXELS = 5
private val WASH_HEIGHT = 380.dp
