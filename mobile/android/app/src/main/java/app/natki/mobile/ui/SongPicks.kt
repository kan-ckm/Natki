package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import app.natki.mobile.R
import app.natki.mobile.core.Track
import app.natki.mobile.core.phone.isOnPhone
import app.natki.mobile.ui.theme.NatkiTheme

/** Songs being chosen, in every list at once: one can go on choosing on another page. */
@Stable
class SongPicks {
    /** In the order they were chosen. Null while nothing is being chosen. */
    private var picked by mutableStateOf<List<Track>?>(null)
    private val ids by derivedStateOf { picked.orEmpty().mapTo(HashSet()) { it.id } }

    val songs: List<Track> get() = picked.orEmpty()
    val isOn: Boolean get() = picked != null

    fun has(track: Track) = track.id in ids

    fun start(first: Track? = null) {
        picked = listOfNotNull(first)
    }

    fun toggle(track: Track) {
        picked = if (has(track)) songs.filter { it.id != track.id } else songs + track
    }

    fun stop() {
        picked = null
    }
}

val LocalSongPicks = staticCompositionLocalOf { SongPicks() }

class PickActions(
    val like: (List<Track>) -> Unit,
    val addToPlaylist: (List<Track>) -> Unit,
    val addToQueue: (List<Track>) -> Unit,
    val download: (List<Track>) -> Unit,
)

/** What can be done with the chosen songs. */
@Composable
fun PickBar(picks: SongPicks, actions: PickActions, modifier: Modifier = Modifier) {
    val strings = NatkiTheme.strings
    val songs = picks.songs
    BackHandler(onBack = picks::stop)
    val tool = { icon: Int, label: String, act: (List<Track>) -> Unit ->
        ChosenTool(icon, label, enabled = songs.isNotEmpty()) {
            act(songs)
            picks.stop()
        }
    }
    ChosenBar(
        count = songs.size,
        tools = listOf(
            tool(R.drawable.ic_heart, strings.like, actions.like),
            tool(R.drawable.ic_playlist_add, strings.addToPlaylist, actions.addToPlaylist),
            tool(R.drawable.ic_queue_music, strings.addToQueue, actions.addToQueue),
            ChosenTool(R.drawable.ic_download, strings.downloads.download, enabled = songs.any { !isOnPhone(it.id) }) {
                actions.download(songs)
                picks.stop()
            },
        ),
        isEditing = false,
        modifier = modifier,
        leave = picks::stop,
    )
}
