package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import app.natki.mobile.R
import app.natki.mobile.core.SongToCheck
import app.natki.mobile.core.Track
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.PlanetLoading
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.stepsAside
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.formatDurationMs

/** The songs imports weren't sure of, each leading to what else it may be. */
@Composable
fun SongsToCheckPage(model: AccountsModel, songs: List<SongToCheck>, hear: (Track) -> Unit) {
    val words = NatkiTheme.strings.importLink
    var open by remember { mutableStateOf<SongToCheck?>(null) }
    val (found, missing) = remember(songs) { songs.partition { it.found != null } }
    BackHandler(onBack = model::closeCheck)
    Box(Modifier.fillMaxSize().background(NatkiTheme.colors.canvas).safeDrawingPadding()) {
        InnerPage(words.toCheck, back = model::closeCheck) {
            SongList(rememberLazyListState()) {
                group(missing, isFirst = true, heading = { words.missing(missing.size) }) { open = it }
                group(found, isFirst = missing.isEmpty(), heading = { words.doubtful(found.size) }) { open = it }
                item(key = "forget") {
                    Box(Modifier.fillMaxWidth().padding(top = 18.dp), contentAlignment = Alignment.Center) { NatkiPill(model::forgetWhatToCheck, label = words.keepAsIs) }
                }
            }
        }
    }
    open?.let { check -> CandidatesSheet(check, model::candidates, hear, choose = { model.chooseMatch(check, it) }) { open = null } }
}

private fun LazyListScope.group(songs: List<SongToCheck>, isFirst: Boolean, heading: () -> String, open: (SongToCheck) -> Unit) {
    if (songs.isEmpty()) return
    item(key = "heading-$isFirst") { ListHeading(heading(), isFirst) }
    items(songs, key = { it.key }, contentType = { "song" }) { check ->
        CoverRow(check.wanted.title, check.wanted.artist, stepsAside(), onClick = { open(check) }, trailing = { Glyph(R.drawable.ic_chevron, null, NatkiTheme.colors.textTertiary, 16.dp) }) {
            ArtworkBox(check.found?.thumbnail.orEmpty(), 46.dp, 8.dp, without = R.drawable.ic_search)
        }
    }
}

/** What the song from the other service may be here. One can be heard before it is chosen. */
@Composable
private fun CandidatesSheet(check: SongToCheck, find: suspend (SongToCheck) -> List<Track>?, hear: (Track) -> Unit, choose: (Track) -> Unit, onDismiss: () -> Unit) {
    val strings = NatkiTheme.strings
    val colors = NatkiTheme.colors
    val wanted = check.wanted
    var tries by remember(check.key) { mutableIntStateOf(0) }
    var found by remember(check.key) { mutableStateOf<List<Track>?>(null) }
    var isSearching by remember(check.key) { mutableStateOf(true) }
    LaunchedEffect(check.key, tries) {
        isSearching = true
        found = find(check)
        isSearching = false
    }
    NatkiSheet(onDismiss, title = strings.importLink.chooseVersion) { close ->
        CoverRow(wanted.title, detailOf(wanted.artist, wanted.durationMs)) { ArtworkBox("", 46.dp, 8.dp, without = R.drawable.ic_import) }
        val all = (listOfNotNull(check.found) + found.orEmpty()).distinctBy { it.id }
        all.forEach { song ->
            CoverRow(
                title = song.title,
                detail = detailOf(song.artist, (song.durationSecs ?: 0L) * 1000),
                onClick = { close { choose(song) } },
                trailing = {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        if (song.id == check.found?.id) Glyph(R.drawable.ic_check, strings.importLink.inUse, colors.accent, 18.dp)
                        GlyphButton(R.drawable.ic_play, strings.play, { hear(song) }, tint = colors.textSecondary, size = 16.dp)
                    }
                },
            ) { ArtworkBox(song.thumbnail, 46.dp, 8.dp) }
        }
        when {
            isSearching -> PlanetLoading()
            found == null -> PlanetNote(title = strings.searchErrorFallback) { NatkiPill({ tries++ }, label = strings.retry) }
            all.isEmpty() -> PlanetNote(title = strings.own.noVersions)
        }
    }
}

private fun detailOf(artist: String, lengthMs: Long) = listOfNotNull(artist, lengthMs.takeIf { it > 0 }?.let(::formatDurationMs)).joinToString(" · ")
