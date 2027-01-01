package app.natki.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.CollectionDetail
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.ui.components.MenuDivider
import app.natki.mobile.ui.components.NatkiDialog
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.NatkiMenu
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.SheetCard
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.theme.NatkiTheme

@Immutable
class PlaylistActions(
    val play: (playlist: UserPlaylist, shuffle: Boolean) -> Unit,
    val rename: (id: String, name: String) -> Unit,
    val togglePin: (id: String) -> Unit,
    /** Whether the computer has one's playlists too, so that it matters where one is deleted. */
    val isShared: () -> Boolean,
    val delete: (id: String, everywhere: Boolean) -> Unit,
    /** Keeps an album or a playlist of someone else, or lets it go again. */
    val toggleSaved: (CollectionDetail) -> Unit,
    val pinAll: (playlists: List<UserPlaylist>, pinned: Boolean) -> Unit,
    val deleteAll: (ids: Set<String>, everywhere: Boolean) -> Unit,
    val arrange: (ids: List<String>) -> Unit,
)

private enum class MenuStep { MENU, RENAME, DELETE, REMOVE_DOWNLOADS }

/** What can be done with a playlist of one's own, the same from the library and from its page. [onPage] has the play and download buttons itself. */
@Composable
fun PlaylistMenu(playlist: UserPlaylist, actions: PlaylistActions, onPage: Boolean = false, onDismiss: () -> Unit) {
    val strings = NatkiTheme.strings
    var step by remember { mutableStateOf(MenuStep.MENU) }
    when (step) {
        MenuStep.MENU -> if (onPage) {
            NatkiMenu({ if (step == MenuStep.MENU) onDismiss() }, title = playlist.name) { close ->
                OwnRows(playlist, actions, close) { step = it }
                MenuDivider()
                LastRow(playlist, actions, close) { step = it }
            }
        } else {
            NatkiSheet({ if (step == MenuStep.MENU) onDismiss() }) { close ->
                CoverRow(playlist.name, playlist.detail(), pinned = playlist.isPinned) { PlaylistCover(playlist, 52.dp, 10.dp) }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    val hasSongs = playlist.songs.isNotEmpty()
                    SheetCard(R.drawable.ic_play, strings.play, hasSongs) { close { actions.play(playlist, false) } }
                    SheetCard(R.drawable.ic_shuffle, strings.shuffle, hasSongs) { close { actions.play(playlist, true) } }
                }
                SheetGroup {
                    OwnRows(playlist, actions, close) { step = it }
                    DownloadAllRow(playlist.songs, close) { step = MenuStep.REMOVE_DOWNLOADS }
                }
                SheetGroup { LastRow(playlist, actions, close) { step = it } }
            }
        }
        MenuStep.REMOVE_DOWNLOADS -> LocalOfflineUi.current?.let { offline ->
            RemoveDialog(playlist.songs.mapNotNull { offline.songs[it.id] }, offline.actions.onRemove, onDismiss)
        }
        MenuStep.RENAME -> NameDialog(strings.renamePlaylist, playlist.name, strings.saveLyrics, { actions.rename(playlist.id, it) }, onDismiss = onDismiss)
        MenuStep.DELETE -> DeletePlaylistsDialog(
            title = strings.screens.deletePlaylistTitle,
            note = strings.screens.deletePlaylistNote(playlist.name),
            isShared = actions.isShared(),
            delete = { everywhere ->
                onDismiss()
                actions.delete(playlist.id, everywhere)
            },
            onDismiss = onDismiss,
        )
    }
}

/** With a computer that has the same playlists it also asks whether they go there as well. */
@Composable
fun DeletePlaylistsDialog(title: String, note: String?, isShared: Boolean, delete: (everywhere: Boolean) -> Unit, onDismiss: () -> Unit) {
    val strings = NatkiTheme.strings
    var everywhere by remember { mutableStateOf(false) }
    NatkiDialog(
        title = title,
        onDismiss = onDismiss,
        confirm = strings.delete,
        onConfirm = { delete(everywhere) },
        danger = true,
        dismiss = strings.screens.keepIt,
    ) {
        if (note != null) Text(note, color = NatkiTheme.colors.textSecondary, fontSize = 14.sp, lineHeight = 20.sp)
        if (isShared) {
            NatkiDropletSegmentedBar(
                items = listOf(false, true),
                selected = everywhere,
                onSelect = { everywhere = it },
                label = { if (it) strings.devices.everywhere else strings.devices.onlyHere },
            )
        }
    }
}

@Composable
private fun OwnRows(playlist: UserPlaylist, actions: PlaylistActions, close: (() -> Unit) -> Unit, goTo: (MenuStep) -> Unit) {
    val strings = NatkiTheme.strings
    SheetRow(R.drawable.ic_pin, if (playlist.isPinned) strings.unpinFromHome else strings.pinToHome, { close { actions.togglePin(playlist.id) } })
    if (playlist.saved == null) SheetRow(R.drawable.ic_edit, strings.renamePlaylist, { close { goTo(MenuStep.RENAME) } })
}

@Composable
private fun LastRow(playlist: UserPlaylist, actions: PlaylistActions, close: (() -> Unit) -> Unit, goTo: (MenuStep) -> Unit) {
    val strings = NatkiTheme.strings
    if (playlist.saved == null) {
        SheetRow(R.drawable.ic_trash, strings.deletePlaylistAction, { close { goTo(MenuStep.DELETE) } }, danger = true)
    } else {
        // Nothing is lost that one tap on its page wouldn't bring back
        SheetRow(R.drawable.ic_minus_circle, strings.screens.removeFromLibrary, { close { actions.deleteAll(setOf(playlist.id), false) } })
    }
}
