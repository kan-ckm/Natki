package app.natki.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.ArtistDetail
import app.natki.mobile.core.CollectionDetail
import app.natki.mobile.core.FollowedArtist
import app.natki.mobile.core.HomeItem
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.SheetCard
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.theme.NatkiTheme

class CardActions(
    val peek: suspend (HomeItem.Collection) -> CollectionDetail?,
    val play: (CollectionDetail, shuffle: Boolean) -> Unit,
    val playNext: (CollectionDetail) -> Unit,
    val addToQueue: (CollectionDetail) -> Unit,
    val download: (CollectionDetail) -> Unit,
    val toggleSaved: (CollectionDetail) -> Unit,
    val share: (CollectionDetail) -> Unit,
    val peekArtist: suspend (id: String) -> ArtistDetail?,
    val artist: ArtistActions,
)

/** What a card leads to without being opened first. It is looked up while the menu is already there. */
@Composable
fun CardMenu(card: HomeItem, isSaved: Boolean, actions: CardActions, onDismiss: () -> Unit) = when (card) {
    is HomeItem.Collection -> CollectionMenu(card, isSaved, actions, onDismiss)
    is HomeItem.Artist -> ArtistMenu(card, actions, onDismiss)
    // Has a menu of its own
    is HomeItem.Song -> Unit
}

@Composable
private fun CollectionMenu(card: HomeItem.Collection, isSaved: Boolean, actions: CardActions, onDismiss: () -> Unit) {
    val strings = NatkiTheme.strings
    var found by remember(card) { mutableStateOf<CollectionDetail?>(null) }
    var failed by remember(card) { mutableStateOf(false) }
    LaunchedEffect(card) {
        found = actions.peek(card)
        failed = found == null
    }
    val isReady = found?.songs?.isNotEmpty() == true
    NatkiSheet(onDismiss) { close ->
        val with = { act: (CollectionDetail) -> Unit -> found?.let { close { act(it) } } ?: Unit }
        CoverRow(card.title, card.subtitle) { ArtworkBox(card.thumbnail, 52.dp, 10.dp) }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            SheetCard(R.drawable.ic_play, strings.play, isReady) { with { actions.play(it, false) } }
            SheetCard(R.drawable.ic_shuffle, strings.shuffle, isReady) { with { actions.play(it, true) } }
        }
        if (failed) Text(strings.collectionLoadError, color = NatkiTheme.colors.errorText, fontSize = 13.sp, modifier = Modifier.padding(horizontal = 8.dp))
        SheetGroup {
            SheetRow(R.drawable.ic_playlist_play, strings.playNext, { with(actions.playNext) }, enabled = isReady)
            SheetRow(R.drawable.ic_queue_music, strings.addToQueue, { with(actions.addToQueue) }, enabled = isReady)
            SheetRow(R.drawable.ic_download, strings.downloads.download, { with(actions.download) }, enabled = isReady)
            SheetRow(
                icon = if (isSaved) R.drawable.ic_library_filled else R.drawable.ic_library,
                label = if (isSaved) strings.screens.removeFromLibrary else strings.screens.addMusic,
                onClick = { with(actions.toggleSaved) },
                enabled = isReady,
            )
        }
        SheetGroup {
            SheetRow(R.drawable.ic_share, strings.people.share, { close { actions.share(CollectionDetail(card.id, card.title, card.subtitle, card.thumbnail, card.kind, emptyList())) } })
        }
    }
}

@Composable
private fun ArtistMenu(card: HomeItem.Artist, actions: CardActions, onDismiss: () -> Unit) {
    val strings = NatkiTheme.strings
    val personal = LocalPersonal.current
    var found by remember(card) { mutableStateOf<ArtistDetail?>(null) }
    LaunchedEffect(card) { found = actions.peekArtist(card.id) }
    // As if its page were open, the buttons there do the same
    val page = OpenArtist(NO_PAGE, card.name, card.photo, card.id, detail = found)
    NatkiSheet(onDismiss) { close ->
        CoverRow(card.name, card.detail.ifBlank { strings.people.artist }) { ArtistPhoto(card.photo, 52.dp) }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            SheetCard(R.drawable.ic_shuffle, strings.shuffle, found != null) { close { actions.artist.shuffle(page) } }
            val radio = found?.radio
            SheetCard(R.drawable.ic_radio, strings.people.radio, radio != null) { radio?.let { close { actions.artist.startMix(page, it) } } }
        }
        SheetGroup {
            val isFollowed = personal.isFollowing(card.id)
            SheetRow(
                icon = if (isFollowed) R.drawable.ic_following else R.drawable.ic_follow,
                label = if (isFollowed) strings.own.following else strings.own.follow,
                onClick = { close { actions.artist.setFollowing(FollowedArtist(card.id, card.name, card.photo), !isFollowed) } },
                isOn = isFollowed,
            )
            val isBlocked = personal.unwanted.hasArtist(card.name)
            SheetRow(R.drawable.ic_block, strings.own.suggestLess, { close { actions.artist.setBlocked(card.name, !isBlocked) } }, isOn = isBlocked)
            SheetRow(R.drawable.ic_share, strings.people.share, { close { actions.artist.share(page) } })
        }
    }
}

/** No page has this key, so nothing on one changes. */
private const val NO_PAGE = -1L
