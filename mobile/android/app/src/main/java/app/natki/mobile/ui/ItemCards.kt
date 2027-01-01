package app.natki.mobile.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.Track
import app.natki.mobile.core.portrait
import app.natki.mobile.ui.theme.NatkiTheme

/** What a tap on something found or suggested does. */
@Stable
class OpenItem(
    val play: (List<Track>, Int) -> Unit,
    val collection: (id: String, kind: CollectionKind, title: String, cover: String) -> Unit,
    val artist: (id: String, name: String, photo: String) -> Unit,
) {
    fun collection(item: HomeItem.Collection) = collection(item.id, item.kind, item.title, item.thumbnail)

    fun artist(item: HomeItem.Artist) = artist(item.id, item.name, item.photo)
}

/** Whatever YouTube offers as a card: a song plays, everything else opens its page. */
@Composable
fun ItemCard(item: HomeItem, open: OpenItem, side: Dp = 136.dp) {
    val openMenu = LocalSongRows.current.openMenu
    when (item) {
        is HomeItem.Song -> CoverCard(item.track.title, item.track.artist, item.track.thumbnail, side, { openMenu(SongMenu(item.track)) }) {
            open.play(listOf(item.track), 0)
        }
        is HomeItem.Collection -> CoverCard(item.title, item.subtitle, item.thumbnail, side) { open.collection(item) }
        is HomeItem.Artist -> CoverCard(item.name, item.detail, side, onClick = { open.artist(item) }) { ArtistPhoto(item.photo, side) }
    }
}

/** People are round, everything else is square. */
@Composable
fun ArtistPhoto(url: String, side: Dp) = ArtworkBox(portrait(url, if (side > 80.dp) 480 else 160), side, side / 2, without = R.drawable.ic_artist)

/** [onAll] opens the whole of it. */
@Composable
fun ShelfHead(index: Int, title: String, modifier: Modifier = Modifier, onAll: (() -> Unit)? = null) {
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.Bottom) {
        ShelfTitle(index, title, Modifier.weight(1f))
        if (onAll != null) {
            Box(
                modifier = Modifier.clickable(remember { MutableInteractionSource() }, indication = null, role = Role.Button, onClick = onAll).heightIn(min = 48.dp).padding(start = 14.dp),
                contentAlignment = Alignment.BottomEnd,
            ) {
                Text(NatkiTheme.strings.people.showAll, color = NatkiTheme.colors.textSecondary, fontSize = 13.sp, modifier = Modifier.padding(bottom = 4.dp))
            }
        }
    }
}

val SHELF_GAP = 26.dp

@Composable
fun Shelf(index: Int, title: String, last: Boolean = true, onAll: (() -> Unit)? = null, cards: LazyListScope.() -> Unit) {
    Column(modifier = Modifier.padding(bottom = if (last) SHELF_GAP else 8.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        ShelfHead(index, title, Modifier.padding(horizontal = TEXT_EDGE), onAll)
        // Runs to the edge of the screen, a card cut off there says there are more
        LazyRow(
            contentPadding = PaddingValues(horizontal = TEXT_EDGE),
            horizontalArrangement = Arrangement.spacedBy(14.dp),
            content = cards,
        )
    }
}
