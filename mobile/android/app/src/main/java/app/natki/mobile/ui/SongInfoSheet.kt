package app.natki.mobile.ui

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.AboutText
import app.natki.mobile.core.Credit
import app.natki.mobile.core.CreditedArtist
import app.natki.mobile.core.SongCredits
import app.natki.mobile.core.SongInfo
import app.natki.mobile.core.Track
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import app.natki.mobile.ui.theme.formatDurationMs
import app.natki.mobile.update.formatBytesMb
import java.time.LocalDate
import java.time.Year
import java.time.YearMonth
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.catch

class SongInfoActions(
    val find: (Track) -> Flow<SongInfo>,
    val openArtist: (CreditedArtist) -> Unit,
    val openAlbum: (album: Credit, cover: String) -> Unit,
    val openLink: (String) -> Unit,
)

/** How the song sounds here: known while it plays, and for good once it is on the phone. */
class SongSound(val format: String, val downloadedBytes: Long?)

/** Everything there is to know about a song, on one page. It fills in while the sources answer. */
@Composable
fun SongInfoSheet(track: Track, sound: SongSound?, actions: SongInfoActions, onDismiss: () -> Unit) {
    val words = NatkiTheme.strings.people
    var isSearching by remember(track.id) { mutableStateOf(true) }
    var info by remember(track.id) { mutableStateOf<SongInfo?>(null) }
    LaunchedEffect(track.id) {
        // What was found until then still stands when the connection goes
        actions.find(track).catch {}.collect { info = it }
        isSearching = false
    }
    val known = info
    NatkiSheet(onDismiss) { close ->
        SongHead(track)
        val sections = buildList<Pair<String, @Composable () -> Unit>> {
            add(words.facts to { SongFacts(track, known, isSearching) { album -> close { actions.openAlbum(album, track.thumbnail) } } })
            if (known != null && known.artists.isNotEmpty()) add(words.artists to { Makers(known.artists) { close { actions.openArtist(it) } } })
            if (sound != null) add(words.sound to { Sound(sound) })
            // Goes last, it can be as long as it likes there
            if (known != null && known.about.isNotEmpty()) add(words.aboutSong to { About(known.about, actions.openLink) })
        }
        sections.forEachIndexed { at, (title, content) ->
            key(title) {
                ShelfTitle(at + 1, title, Modifier.padding(horizontal = 8.dp).padding(top = 14.dp, bottom = 2.dp))
                content()
            }
        }
    }
}

@Composable
private fun SongHead(given: Track) {
    val track = given.shown()
    val strings = NatkiTheme.strings
    val colors = NatkiTheme.colors
    Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        ArtworkBox(track.thumbnail, 104.dp, 16.dp)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(track.title, style = NatkiTypography.display(22f, colors.textPrimary), maxLines = 3, overflow = TextOverflow.Ellipsis)
            Text(track.artist.ifBlank { strings.unknownArtist }, color = colors.textSecondary, fontSize = 14.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}

private class Fact(val name: String, val value: String?, val open: (() -> Unit)? = null)

/** Short ones stand in pairs, names of people get the whole width. */
@Composable
private fun SongFacts(track: Track, info: SongInfo?, isSearching: Boolean, openAlbum: (Credit) -> Unit) {
    val words = NatkiTheme.strings.people
    val length = track.durationSecs?.takeIf { it > 0 } ?: info?.lengthSecs
    val album = info?.album ?: track.album.takeIf { it.isNotBlank() }?.let { Credit(it) }
    // Most songs have these, so their place is kept while they are looked for
    val short = listOf(
        Fact(words.released, info?.released?.let { releaseDate(it, words.locale) }),
        Fact(words.genre, info?.genre),
        Fact(words.length, length?.let { formatDurationMs(it * 1000) }),
        Fact(words.label, info?.label),
    ).filter { isSearching || it.value != null }
    val long = listOf(
        Fact(words.album, album?.name, album?.takeIf { it.id != null }?.let { { openAlbum(it) } }),
        Fact(words.writtenBy, info?.writtenBy),
        Fact(words.producedBy, info?.producedBy),
    ).filter { it.value != null }
    val grows = if (NatkiTheme.reduceMotion) Modifier else Modifier.animateContentSize(NatkiMotion.makeRoom())
    FactTiles(short.chunked(2) + long.map { listOf(it) }, grows)
}

@Composable
private fun Sound(sound: SongSound) {
    val words = NatkiTheme.strings.people
    val from = sound.downloadedBytes?.let { listOf(words.thisPhone, formatBytesMb(it)).filter(String::isNotBlank).joinToString(" · ") } ?: "YouTube"
    FactTiles(listOf(listOfNotNull(Fact(words.format, sound.format).takeIf { sound.format.isNotBlank() }, Fact(words.playsFrom, from))))
}

@Composable
private fun FactTiles(rows: List<List<Fact>>, modifier: Modifier = Modifier) {
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        rows.forEach { row ->
            Row(Modifier.height(IntrinsicSize.Max), horizontalArrangement = Arrangement.spacedBy(8.dp)) { row.forEach { FactTile(it, Modifier.weight(1f).fillMaxHeight()) } }
        }
    }
}

@Composable
private fun FactTile(fact: Fact, modifier: Modifier) {
    val colors = NatkiTheme.colors
    val words = NatkiTheme.strings.people
    Row(
        modifier = modifier
            .clip(RoundedCornerShape(18.dp))
            .background(colors.onGlass)
            .then(if (fact.open != null) Modifier.clickable(role = Role.Button, onClick = fact.open) else Modifier)
            .semantics(mergeDescendants = true) {}
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(5.dp)) {
            Text(fact.name, style = NatkiTypography.mono(11f, colors.textSecondary))
            if (fact.value != null) {
                Text(fact.value, color = colors.textPrimary, fontSize = 14.5.sp, lineHeight = 20.sp)
            } else {
                Box(Modifier.height(20.dp).semantics { contentDescription = words.searching }, contentAlignment = Alignment.CenterStart) {
                    Box(Modifier.size(width = 64.dp, height = 10.dp).clip(CircleShape).background(colors.surfaceHover))
                }
            }
        }
        if (fact.open != null) Glyph(R.drawable.ic_chevron, null, colors.textTertiary, 16.dp)
    }
}

@Composable
private fun Makers(artists: List<CreditedArtist>, open: (CreditedArtist) -> Unit) {
    val colors = NatkiTheme.colors
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp), horizontalArrangement = Arrangement.spacedBy(18.dp)) {
        artists.forEach { artist ->
            Column(
                modifier = Modifier.width(92.dp).clickable(remember { MutableInteractionSource() }, indication = null, enabled = artist.id != null, role = Role.Button) { open(artist) },
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                ArtistPhoto(artist.photo, 92.dp)
                Text(artist.name, color = colors.textPrimary, fontSize = 13.sp, lineHeight = 17.sp, maxLines = 2, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center)
            }
        }
    }
}

@Composable
private fun About(texts: List<AboutText>, openLink: (String) -> Unit) {
    val colors = NatkiTheme.colors
    // By name: more sources may join while someone is reading
    var picked by remember { mutableStateOf(texts.first().source) }
    val about = texts.firstOrNull { it.source == picked } ?: texts.first()
    if (texts.size > 1) NatkiDropletSegmentedBar(items = texts.map { it.source }, selected = about.source, onSelect = { picked = it }, label = { it })
    Column(
        modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(18.dp)).background(colors.onGlass).padding(horizontal = 16.dp).padding(top = 16.dp, bottom = if (about.url == null) 16.dp else 4.dp),
    ) {
        Text(about.text, color = colors.textPrimary.copy(alpha = 0.88f), fontSize = 14.sp, lineHeight = 21.sp)
        // Wikipedia asks to be named with a way to the page, and the others deserve it too
        about.url?.let { url ->
            Box(Modifier.heightIn(min = 48.dp).clickable(role = Role.Button) { openLink(url) }, contentAlignment = Alignment.CenterStart) {
                Text(about.source, style = NatkiTypography.mono(11.5f, colors.accent))
            }
        }
    }
}

private const val SHORT_LINES = 5

/** Only its beginning until someone wants the rest. */
@Composable
fun LongText(text: String) {
    val colors = NatkiTheme.colors
    val words = NatkiTheme.strings.people
    var isWhole by remember(text) { mutableStateOf(false) }
    var isCut by remember(text) { mutableStateOf(false) }
    val grows = if (NatkiTheme.reduceMotion) Modifier else Modifier.animateContentSize(NatkiMotion.makeRoom())
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(18.dp))
            .background(colors.onGlass)
            .clickable(enabled = isCut || isWhole, role = Role.Button) { isWhole = !isWhole }
            .then(grows)
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            text = text,
            color = colors.textPrimary.copy(alpha = 0.88f),
            fontSize = 14.sp,
            lineHeight = 21.sp,
            maxLines = if (isWhole) Int.MAX_VALUE else SHORT_LINES,
            overflow = TextOverflow.Ellipsis,
            onTextLayout = { if (!isWhole) isCut = it.hasVisualOverflow },
        )
        if (isCut || isWhole) Text(if (isWhole) words.showLess else words.showMore, color = colors.accent, fontSize = 13.sp)
    }
}

/** For a song of several artists: their names are there at once, and get right when YouTube tells them apart. */
@Composable
fun ArtistChoice(track: Track, credits: suspend (Track) -> SongCredits?, onPick: (String) -> Unit, onDismiss: () -> Unit) {
    val words = NatkiTheme.strings.people
    val names by produceState(track.artist.split(", ").map { it.trim() }.filter { it.isNotEmpty() }, track) {
        credits(track)?.artists?.map { it.name }?.takeIf { it.isNotEmpty() }?.let { value = it }
    }
    NatkiSheet(onDismiss, title = words.chooseArtist) { close ->
        names.forEach { name -> CoverRow(name, words.artist, onClick = { close { onPick(name) } }) { ArtistPhoto("", 46.dp) } }
    }
}

/** As much of the date as the source knew, the way it is written here. */
internal fun releaseDate(date: String, locale: Locale): String? = runCatching {
    when (date.length) {
        4 -> Year.parse(date).toString()
        7 -> YearMonth.parse(date).format(DateTimeFormatter.ofPattern("MMM yyyy", locale))
        else -> LocalDate.parse(date.take(10)).format(DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(locale))
    }
}.getOrNull()
