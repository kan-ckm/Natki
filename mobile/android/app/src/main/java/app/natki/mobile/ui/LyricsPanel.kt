package app.natki.mobile.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import app.natki.mobile.R
import app.natki.mobile.core.LyricsData
import app.natki.mobile.core.LyricsPrefs
import app.natki.mobile.core.Track
import app.natki.mobile.ui.components.PlanetLoading
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.Swap
import app.natki.mobile.ui.theme.NatkiTheme

data class LyricsUi(
    val lyrics: LyricsData?,
    val isLoading: Boolean,
    val sources: List<String>,
    /** Null while the best one is chosen automatically. */
    val preferredSource: String?,
    val prefs: LyricsPrefs,
)

class LyricsActions(
    val load: (Track) -> Unit,
    val openOptions: (Track) -> Unit,
    val selectSource: (Track, String?) -> Unit,
    val importUrl: (Track, String) -> Unit,
    val saveCustom: (Track, String) -> Unit,
    val adjustOffset: (Track, Long) -> Unit,
    val clearCustom: (Track) -> Unit,
    val importFailed: () -> Unit,
)

@Composable
fun LyricsPanel(
    track: Track,
    ui: LyricsUi,
    actions: LyricsActions,
    isPlaying: Boolean,
    onSeek: (Long) -> Unit,
    modifier: Modifier = Modifier,
) {
    val strings = NatkiTheme.strings
    LaunchedEffect(track.id) { actions.load(track) }
    Swap(
        state = ui,
        modifier = modifier,
        key = { if (it.isLoading) "loading" else if (it.lyrics?.lines.isNullOrEmpty()) "none" else "lyrics of ${it.lyrics?.providerName}" },
        align = Alignment.Center,
    ) {
        if (it.isLoading) {
            PlanetLoading()
        } else if (it.lyrics?.lines.isNullOrEmpty()) {
            PlanetNote(title = strings.noLyricsAvailable) {
                NatkiPill(onClick = { actions.openOptions(track) }, label = strings.screens.lyricsOptions, icon = R.drawable.ic_lyrics)
            }
        } else {
            it.lyrics?.let { found -> SungLyrics(found, it.prefs, isPlaying, onSeek) }
        }
    }
}
