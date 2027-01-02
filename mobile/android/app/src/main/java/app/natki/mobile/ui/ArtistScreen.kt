package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.BiasAlignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.natki.mobile.R
import app.natki.mobile.core.ArtistShelf
import app.natki.mobile.core.FollowedArtist
import app.natki.mobile.core.Mix
import app.natki.mobile.core.Track
import app.natki.mobile.core.WholeShelf
import app.natki.mobile.core.portrait
import app.natki.mobile.core.songsBy
import app.natki.mobile.ui.components.PlanetLoading
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import coil.compose.AsyncImage
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

class ArtistActions(
    val back: () -> Unit,
    val retry: (OpenPage) -> Unit,
    val open: OpenItem,
    val shuffle: (OpenArtist) -> Unit,
    val startMix: (OpenArtist, Mix) -> Unit,
    val openShelf: (title: String, whole: WholeShelf, cover: String) -> Unit,
    val share: (OpenArtist) -> Unit,
    val setFollowing: (FollowedArtist, Boolean) -> Unit,
    val setBlocked: (name: String, Boolean) -> Unit,
)

private const val TOP_SONGS = 5
private const val PHOTO_PIXELS = 1080

/** An artist: the photo melts into the page, and below it is all that YouTube has of them. */
@Composable
fun ArtistScreen(page: OpenArtist, own: List<Track>, isCovered: Boolean, topInset: Dp, actions: ArtistActions) {
    val strings = NatkiTheme.strings
    val colors = NatkiTheme.colors
    val list = rememberLazyListState()
    val mine by produceState(emptyList<Track>(), own, page.name) { value = withContext(Dispatchers.Default) { songsBy(page.name, own) } }
    val before = if (mine.isEmpty()) 0 else 1
    BackHandler(enabled = !isCovered, onBack = actions.back)
    Box(Modifier.fillMaxSize().background(colors.canvas)) {
        LazyColumn(state = list, modifier = Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = DOCK_ROOM)) {
            item(key = "photo", contentType = "photo") { ArtistHeader(page, list, topInset, actions) }
            // Here at once, before YouTube has answered
            if (mine.isNotEmpty()) {
                item(key = "mine", contentType = "shelf") {
                    Shelf(1, strings.own.inYourLibrary) { itemsIndexed(mine, key = { _, song -> song.id }) { at, song -> SongCard(song, 116.dp) { actions.open.play(mine, at) } } }
                }
            }
            val detail = page.detail
            when {
                page.error != null -> item(key = "error") {
                    PlanetNote(title = page.error) { NatkiPill(onClick = { actions.retry(page) }, label = strings.retry, tone = PillTone.MAIN) }
                }
                detail == null -> item(key = "waiting") { PlanetLoading() }
                else -> {
                    val topSongs = detail.shelves.indexOfFirst { it.songs.size == it.items.size }
                    detail.shelves.forEachIndexed { at, shelf -> artistShelf(at + before, shelf, isTopSongs = at == topSongs, actions) }
                    if (detail.about.isNotBlank()) {
                        item(key = "about") {
                            Column(Modifier.padding(horizontal = PAGE_EDGE), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                                ShelfTitle(detail.shelves.size + before + 1, strings.people.about, Modifier.padding(horizontal = TEXT_EDGE - PAGE_EDGE))
                                LongText(detail.about)
                            }
                        }
                    }
                }
            }
        }
        // Once the photo has gone up, the buttons don't stand on the songs passing under them
        Box(
            Modifier.fillMaxWidth().drawBehind {
                val gone = if (list.firstVisibleItemIndex > 0) 1f else (list.firstVisibleItemScrollOffset / 260.dp.toPx()).coerceAtMost(1f)
                drawRect(Brush.verticalGradient(0.75f to colors.canvas, 1f to colors.canvas.copy(alpha = 0f)), alpha = gone)
            }.padding(top = topInset, bottom = 16.dp),
        ) {
            val play = playPart(page.id) { actions.shuffle(page) }
            PageTop(
                title = page.name,
                list = list,
                back = actions.back,
                cover = { ArtistPhoto(page.detail?.photo?.ifBlank { null } ?: page.photo, it) },
                play = if (page.detail == null || page.isStarting) null else ({ PlayPartDisc(play, strings.shuffle, R.drawable.ic_shuffle) }),
                rest = { if (page.id != null) GlassDisc(R.drawable.ic_share, strings.people.share, { actions.share(page) }) },
                hides = topInset + 64.dp,
            )
        }
    }
}

private fun LazyListScope.artistShelf(at: Int, shelf: ArtistShelf, isTopSongs: Boolean, actions: ArtistActions) {
    val openAll = shelf.whole?.let { whole -> { actions.openShelf(shelf.title, whole, shelf.items.first().picture) } }
    if (!isTopSongs) {
        item(key = "shelf-$at", contentType = "shelf") {
            Shelf(at + 1, shelf.title, onAll = openAll) { items(shelf.items, key = { it.key }) { ItemCard(it, actions.open) } }
        }
        return
    }
    item(key = "shelf-$at", contentType = "title") { ShelfHead(at + 1, shelf.title, Modifier.padding(horizontal = TEXT_EDGE).padding(bottom = 8.dp), openAll) }
    val songs = shelf.songs
    val rows = songs.take(TOP_SONGS)
    itemsIndexed(rows, key = { row, song -> "$at/$row/${song.id}" }, contentType = { _, _ -> "song" }) { row, song ->
        TrackRow(
            track = song,
            onPlay = { actions.open.play(songs, row) },
            modifier = Modifier.padding(horizontal = PAGE_EDGE).padding(bottom = if (row == rows.lastIndex) SHELF_GAP else 2.dp),
        )
    }
}

@Composable
private fun ArtistHeader(page: OpenArtist, list: LazyListState, topInset: Dp, actions: ArtistActions) {
    val strings = NatkiTheme.strings
    val colors = NatkiTheme.colors
    val screen = LocalConfiguration.current
    val height = (screen.screenHeightDp.dp * 0.46f).coerceIn(210.dp, 420.dp) + topInset
    val photo = page.detail?.photo?.ifBlank { null } ?: page.photo
    Box(Modifier.fillMaxWidth().height(height).padding(bottom = 18.dp)) {
        if (photo.isNotBlank()) {
            AsyncImage(
                model = portrait(photo, PHOTO_PIXELS),
                contentDescription = null,
                contentScale = ContentScale.Crop,
                // On a wide screen only a strip of it fits, and the face is in the upper part
                alignment = BiasAlignment(0f, -0.65f),
                modifier = Modifier
                    .fillMaxSize()
                    // Goes up slower than the page, as if it lay behind it
                    .graphicsLayer { if (list.firstVisibleItemIndex == 0) translationY = list.firstVisibleItemScrollOffset * 0.35f }
                    .drawWithContent {
                        drawContent()
                        drawRect(Brush.verticalGradient(0f to colors.canvas.copy(alpha = 0.35f), 0.3f to colors.canvas.copy(alpha = 0f), 0.55f to colors.canvas.copy(alpha = 0.2f), 1f to colors.canvas))
                    },
            )
        }
        Column(Modifier.align(Alignment.BottomStart).padding(horizontal = TEXT_EDGE), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                text = page.name,
                style = NatkiTypography.display(34f, colors.textPrimary),
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.semantics { heading() },
            )
            // Always takes its line, or the buttons would move from under the finger
            Text(page.detail?.audience.orEmpty(), style = NatkiTypography.mono(12f, colors.textPrimary.copy(alpha = 0.72f)), maxLines = 1, overflow = TextOverflow.Ellipsis)
            Row(
                Modifier.padding(top = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val isReady = page.detail != null && !page.isStarting
                HeroPill(strings.shuffle, R.drawable.ic_shuffle, { actions.shuffle(page) }, enabled = isReady)
                val radio = page.detail?.radio
                if (page.detail == null || radio != null) {
                    CircleAction(R.drawable.ic_radio, strings.people.radio, { radio?.let { actions.startMix(page, it) } }, enabled = isReady)
                }
                val isFollowed = LocalPersonal.current.isFollowing(page.id)
                HeroPill(
                    label = if (isFollowed) strings.own.following else strings.own.follow,
                    icon = if (isFollowed) R.drawable.ic_following else R.drawable.ic_follow,
                    onClick = { page.id?.let { actions.setFollowing(FollowedArtist(it, page.name, photo), !isFollowed) } },
                    tone = PillTone.QUIET,
                    isActive = isFollowed,
                    enabled = page.id != null,
                )
            }
        }
    }
}

/** All of what a shelf only began with. */
@Composable
fun ShelfScreen(page: OpenShelf, isCovered: Boolean, topInset: Dp, actions: ArtistActions) {
    val strings = NatkiTheme.strings
    BackHandler(enabled = !isCovered, onBack = actions.back)
    Column(Modifier.fillMaxSize().background(NatkiTheme.colors.canvas).padding(top = topInset)) {
        Box(Modifier.padding(horizontal = 8.dp, vertical = 4.dp)) { GlassDisc(R.drawable.ic_arrow_left, strings.back, actions.back) }
        val items = page.items
        if (items == null) {
            PageTitle(page.title, Modifier.padding(horizontal = TEXT_EDGE))
            if (page.error == null) PlanetLoading() else PlanetNote(title = page.error) {
                NatkiPill(onClick = { actions.retry(page) }, label = strings.retry, tone = PillTone.MAIN)
            }
        } else {
            CoverGrid(rememberLazyGridState(), top = 0.dp) { side ->
                wide("title") { PageTitle(page.title, Modifier.padding(bottom = 18.dp)) }
                items(items, key = { it.key }, contentType = { "cover" }) { Box(Modifier.padding(bottom = 18.dp)) { ItemCard(it, actions.open, side) } }
            }
        }
    }
}
