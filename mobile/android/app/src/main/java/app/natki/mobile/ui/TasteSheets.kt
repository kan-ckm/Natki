package app.natki.mobile.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.Personal
import app.natki.mobile.core.Track
import app.natki.mobile.core.artistNames
import app.natki.mobile.ui.components.NatkiDialog
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.PlanetLoading
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.components.glassButton
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.formatDurationMs

val LocalPersonal = compositionLocalOf { Personal() }

/** With the name and cover the listener gave it. Only for drawing: what is played, kept or sent is the track itself. */
@Composable
fun Track.shown(): Track = LocalPersonal.current.shown(this)

/** Which recording plays when this song is chosen. YouTube often has several, and the one that came up can be the wrong one. */
@Composable
fun VersionsSheet(track: Track, find: suspend (Track) -> List<Track>?, use: (videoId: String) -> Unit, onDismiss: () -> Unit) {
    val strings = NatkiTheme.strings
    val words = strings.own
    val chosen = LocalPersonal.current.playId(track.id)
    var found by remember(track.id) { mutableStateOf<List<Track>?>(null) }
    var isSearching by remember(track.id) { mutableStateOf(true) }
    LaunchedEffect(track.id) {
        found = find(track)
        isSearching = false
    }
    NatkiSheet(onDismiss, title = words.versions) { close ->
        val row = @Composable { version: Track, name: String ->
            CoverRow(
                title = version.title,
                detail = listOfNotNull(name, version.durationSecs?.takeIf { it > 0 }?.let { formatDurationMs(it * 1000) }).joinToString(" · "),
                onClick = { close { use(version.id) } },
                trailing = { if (version.id == chosen) Glyph(R.drawable.ic_check, strings.screens.nowPlaying, NatkiTheme.colors.accent, 18.dp, Modifier.padding(end = 8.dp)) },
            ) { ArtworkBox(version.thumbnail, 46.dp, 8.dp) }
        }
        row(track, words.original)
        val others = found.orEmpty().filter { it.id != track.id }
        others.forEach { row(it, it.artist) }
        when {
            isSearching -> PlanetLoading()
            found == null -> PlanetNote(title = strings.searchErrorFallback)
            others.isEmpty() -> PlanetNote(title = words.noVersions)
        }
    }
}

/** How a song is called and looks here. An empty field goes back to what YouTube says. */
@Composable
fun EditSongDialog(track: Track, save: (title: String, artist: String, picture: String?) -> Unit, reset: () -> Unit, onDismiss: () -> Unit) {
    val strings = NatkiTheme.strings
    val words = strings.own
    val personal = LocalPersonal.current
    val shown = remember(track.id) { personal.shown(track) }
    var title by remember(track.id) { mutableStateOf(shown.title) }
    var artist by remember(track.id) { mutableStateOf(shown.artist) }
    var picture by remember(track.id) { mutableStateOf<String?>(null) }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { if (it != null) picture = it.toString() }
    NatkiDialog(
        title = words.editSong,
        onDismiss = onDismiss,
        buttons = {
            if (shown != track) {
                NatkiPill({
                    reset()
                    onDismiss()
                }, label = words.resetNames)
            }
            NatkiPill(onDismiss, label = strings.cancel)
            NatkiPill({
                save(title, artist, picture)
                onDismiss()
            }, label = strings.screens.save, tone = PillTone.MAIN)
        },
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(
                modifier = Modifier
                    .size(96.dp)
                    .clip(RoundedCornerShape(14.dp))
                    .clickable(onClickLabel = words.chooseCover, role = Role.Button) { picker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) },
                contentAlignment = Alignment.BottomEnd,
            ) {
                ArtworkBox(picture ?: shown.thumbnail, 96.dp, 14.dp)
                Box(Modifier.padding(6.dp).size(28.dp).glassButton(RoundedCornerShape(14.dp)), contentAlignment = Alignment.Center) {
                    Glyph(R.drawable.ic_image, words.chooseCover, NatkiTheme.colors.textPrimary, 14.dp)
                }
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                NatkiField(title, { title = it }, placeholder = track.title.ifBlank { words.songName })
                NatkiField(artist, { artist = it }, placeholder = track.artist.ifBlank { words.artistName })
            }
        }
    }
}

/** Whether it is this one song, or everything by one of its artists. */
@Composable
fun SuggestLessSheet(track: Track, setUnwanted: (Track, Boolean) -> Unit, setBlocked: (String, Boolean) -> Unit, onDismiss: () -> Unit) {
    val words = NatkiTheme.strings.own
    val unwanted = LocalPersonal.current.unwanted
    NatkiSheet(onDismiss, title = words.suggestLess) { close ->
        SheetGroup {
            val isOn = unwanted.hasSong(track.id)
            SheetRow(R.drawable.ic_dislike, words.thisSong, { close { setUnwanted(track, !isOn) } }, isOn = isOn)
            track.artistNames().forEach { name ->
                val isBlocked = unwanted.hasArtist(name)
                SheetRow(R.drawable.ic_block, name, { close { setBlocked(name, !isBlocked) } }, isOn = isBlocked)
            }
        }
    }
}

/** Everything that isn't suggested any more, with the way back. */
@Composable
fun HiddenSheet(setUnwanted: (Track, Boolean) -> Unit, setBlocked: (String, Boolean) -> Unit, onDismiss: () -> Unit) {
    val words = NatkiTheme.strings.own
    val unwanted = LocalPersonal.current.unwanted
    NatkiSheet(onDismiss, title = words.hidden) {
        if (unwanted.isEmpty) Text(words.nothingHidden, color = NatkiTheme.colors.textSecondary, fontSize = 14.sp, modifier = Modifier.padding(8.dp))
        unwanted.artists.forEach { name ->
            CoverRow(name, NatkiTheme.strings.people.artist, trailing = { NatkiPill({ setBlocked(name, false) }, label = words.suggestAgain) }) { ArtistPhoto("", 46.dp) }
        }
        unwanted.songs.forEach { track ->
            val song = track.shown()
            CoverRow(song.title, song.artist, trailing = { NatkiPill({ setUnwanted(track, false) }, label = words.suggestAgain) }) { ArtworkBox(song.thumbnail, 46.dp, 8.dp) }
        }
    }
}
