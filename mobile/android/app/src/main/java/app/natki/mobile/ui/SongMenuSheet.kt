package app.natki.mobile.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import app.natki.mobile.R
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.playback.PlaybackUiState
import app.natki.mobile.playback.SleepTimerOption
import app.natki.mobile.ui.components.NatkiDialog
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.SheetCard
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.formatDurationMs

class SongActions(
    val toggleLike: (Track) -> Unit,
    val playNext: (Track) -> Unit,
    val addToQueue: (Track) -> Unit,
    val addToPlaylist: (Track) -> Unit,
    val openSleepTimer: () -> Unit,
    val openFocus: () -> Unit,
    val openLyricsOptions: (Track) -> Unit,
    /** Null where a song leads nowhere, as in the lessons. */
    val ways: SongWays? = null,
)

/** Where else a song leads. */
class SongWays(
    val startRadio: (Track) -> Unit,
    val openArtist: (Track) -> Unit,
    val openAlbum: (Track) -> Unit,
    val openInfo: (Track) -> Unit,
    val share: (Track) -> Unit,
    val openTuning: (Track) -> Unit,
    val openLab: () -> Unit,
    val chooseSpeaker: () -> Unit,
    val openVersions: (Track) -> Unit,
    val edit: (Track) -> Unit,
    val suggestLess: (Track) -> Unit,
    /** Goes on choosing songs, beginning with this one. */
    val select: (Track) -> Unit,
)

/** Everything a song can do besides playing, the same from every list and from the player. */
@Composable
fun SongMenuSheet(menu: SongMenu, isLiked: Boolean, playback: PlaybackUiState, actions: SongActions, onDismiss: () -> Unit) {
    val track = menu.track
    val shown = track.shown()
    val strings = NatkiTheme.strings
    NatkiSheet(onDismiss) { close ->
        // The player has its own heart
        val heart = @Composable {
            GlyphButton(
                icon = if (isLiked) R.drawable.ic_heart_filled else R.drawable.ic_heart,
                label = if (isLiked) strings.unlike else strings.like,
                onClick = { actions.toggleLike(track) },
                tint = if (isLiked) NatkiTheme.colors.accent else NatkiTheme.colors.textPrimary,
            )
        }
        CoverRow(title = shown.title, detail = shown.artist.ifBlank { strings.unknownArtist }, trailing = heart.takeIf { !menu.fromPlayer }) {
            ArtworkBox(url = shown.thumbnail, size = 52.dp, cornerRadius = 10.dp)
        }
        val ways = actions.ways
        if (menu.fromPlayer && ways != null) {
            Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                DownloadCard(track, close)
                SheetCard(R.drawable.ic_playlist_add, strings.addToPlaylist) { close { actions.addToPlaylist(track) } }
            }
            Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SheetCard(R.drawable.ic_radio, strings.people.startRadio) { close { ways.startRadio(track) } }
                SheetCard(R.drawable.ic_share, strings.people.share) { close { ways.share(track) } }
            }
        } else {
            Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                DownloadCard(track, close)
                if (menu.fromPlayer) {
                    SheetCard(R.drawable.ic_playlist_add, strings.addToPlaylist) { close { actions.addToPlaylist(track) } }
                } else {
                    SheetCard(R.drawable.ic_playlist_play, strings.playNext) { close { actions.playNext(track) } }
                }
            }
        }
        // The song in the player is already in the queue
        if (menu.fromPlayer) {
            SheetGroup {
                menu.openQueue?.let { open -> SheetRow(R.drawable.ic_queue_music, strings.queue, { close(open) }) }
                SheetRow(R.drawable.ic_lyrics, strings.screens.lyricsOptions, { close { actions.openLyricsOptions(track) } })
                val sleepOn = playback.sleepTimerOption != SleepTimerOption.OFF
                val sleepLeft = playback.sleepRemainingMs?.takeIf { it > 0L }?.let(::formatDurationMs) ?: strings.sleepEndOfTrack
                SheetRow(R.drawable.ic_moon, strings.sleepTimer, { close(actions.openSleepTimer) }, sleepLeft.takeIf { sleepOn }, isOn = sleepOn)
                val focus = playback.focusTimer
                SheetRow(
                    icon = R.drawable.ic_hourglass,
                    label = strings.focusTitle,
                    onClick = { close(actions.openFocus) },
                    badge = formatDurationMs(focus.remainingMs).takeIf { focus.isRunning },
                    isOn = focus.isRunning,
                )
            }
        } else {
            SheetGroup {
                SheetRow(R.drawable.ic_playlist_add, strings.addToPlaylist, { close { actions.addToPlaylist(track) } })
                SheetRow(R.drawable.ic_queue_music, strings.addToQueue, { close { actions.addToQueue(track) } })
                actions.ways?.let { SheetRow(R.drawable.ic_select, strings.own.selectSongs, { close { it.select(track) } }) }
            }
        }
        actions.ways?.let { ways ->
            val words = strings.people
            SheetGroup {
                if (!menu.fromPlayer) SheetRow(R.drawable.ic_radio, words.startRadio, { close { ways.startRadio(track) } })
                SheetRow(R.drawable.ic_artist, words.goToArtist, { close { ways.openArtist(track) } })
                // Without a name there is no album either, as with most videos
                if (track.album.isNotBlank()) SheetRow(R.drawable.ic_album, words.goToAlbum, { close { ways.openAlbum(track) } })
                SheetRow(R.drawable.ic_info, words.songInfo, { close { ways.openInfo(track) } })
                if (!menu.fromPlayer) SheetRow(R.drawable.ic_share, words.share, { close { ways.share(track) } })
            }
            SheetGroup {
                val sound = strings.screens.settings.sound
                val tuning = LocalPersonal.current.tuning(track.id).label()
                SheetRow(R.drawable.ic_speed, sound.tuning, { close { ways.openTuning(track) } }, badge = tuning, isOn = tuning != null)
                if (menu.fromPlayer) {
                    SheetRow(R.drawable.ic_equalizer, sound.lab, { close(ways.openLab) })
                    val context = LocalContext.current
                    val speaker = remember { Speakers.current(context) }
                    SheetRow(R.drawable.ic_speaker, strings.own.speaker, { close(ways.chooseSpeaker) }, badge = speaker)
                }
            }
            SheetGroup {
                SheetRow(R.drawable.ic_versions, strings.own.versions, { close { ways.openVersions(track) } })
                SheetRow(R.drawable.ic_edit, strings.own.editSong, { close { ways.edit(track) } })
                SheetRow(R.drawable.ic_dislike, strings.own.suggestLess, { close { ways.suggestLess(track) } })
            }
        }
        DownloadRows(track, close)
        menu.onRemove?.let { remove ->
            SheetGroup {
                SheetRow(R.drawable.ic_trash, strings.screens.removeFromPlaylist, { close(remove) }, danger = true)
            }
        }
    }
}

/** Which playlist a song goes to, or a new one that starts with it. */
@Composable
fun PlaylistPickerSheet(playlists: List<UserPlaylist>, onPick: (UserPlaylist) -> Unit, onNew: () -> Unit, onDismiss: () -> Unit) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    NatkiSheet(onDismiss, title = strings.addToPlaylist) { close ->
        CoverRow(
            title = strings.newPlaylist,
            detail = strings.screens.newPlaylistWithSong,
            onClick = { close(onNew) },
        ) {
            Box(
                modifier = Modifier.size(48.dp).clip(RoundedCornerShape(10.dp)).background(colors.surfaceHover),
                contentAlignment = Alignment.Center,
            ) {
                Glyph(R.drawable.ic_plus, null, colors.textPrimary, 18.dp)
            }
        }
        // An album stays as it was made
        playlists.filter { it.saved == null }.forEach { playlist ->
            CoverRow(
                title = playlist.name,
                detail = strings.songsCount(playlist.songCount),
                pinned = playlist.isPinned,
                onClick = { close { onPick(playlist) } },
            ) {
                PlaylistCover(playlist, 48.dp, 10.dp)
            }
        }
    }
}

/** A playlist gets its name here, whether it is new, renamed or made from the queue. */
@Composable
fun NameDialog(
    title: String,
    initial: String,
    confirm: String,
    onConfirm: (String) -> Unit,
    placeholder: String = NatkiTheme.strings.playlistNamePlaceholder,
    mayBeEmpty: Boolean = false,
    onDismiss: () -> Unit,
) {
    var name by remember { mutableStateOf(initial) }
    val focus = remember { FocusRequester() }
    val done = {
        if (mayBeEmpty || name.isNotBlank()) {
            onConfirm(name)
            onDismiss()
        }
    }
    NatkiDialog(title = title, onDismiss = onDismiss, confirm = confirm, onConfirm = done, confirmEnabled = mayBeEmpty || name.isNotBlank()) {
        LaunchedEffect(Unit) { focus.requestFocus() }
        NatkiField(
            value = name,
            onValueChange = { name = it },
            placeholder = placeholder,
            modifier = Modifier.focusRequester(focus),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { done() }),
        )
    }
}
