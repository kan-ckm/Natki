package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.Track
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

/** What can be done with the chosen songs. Stands in the dock, where the song that plays is otherwise. */
@Composable
fun PickBar(picks: SongPicks, actions: PickActions) {
    val strings = NatkiTheme.strings
    val songs = picks.songs
    BackHandler(onBack = picks::stop)
    Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        GlyphButton(R.drawable.ic_close, strings.close, picks::stop, size = 16.dp)
        Text(
            text = strings.screens.chosen(songs.size),
            color = NatkiTheme.colors.textPrimary,
            fontSize = 14.sp,
            fontWeight = FontWeight.Bold,
            maxLines = 1,
            modifier = Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
        )
        val tool = @Composable { icon: Int, label: String, act: (List<Track>) -> Unit ->
            GlyphButton(icon, label, {
                act(songs)
                picks.stop()
            }, enabled = songs.isNotEmpty())
        }
        tool(R.drawable.ic_heart, strings.like, actions.like)
        tool(R.drawable.ic_playlist_add, strings.addToPlaylist, actions.addToPlaylist)
        tool(R.drawable.ic_queue_music, strings.addToQueue, actions.addToQueue)
        tool(R.drawable.ic_download, strings.downloads.download, actions.download)
    }
}
