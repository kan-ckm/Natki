package app.natki.mobile.ui

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.unit.dp
import androidx.core.app.ActivityCompat
import app.natki.mobile.R
import app.natki.mobile.core.LibraryMatches
import app.natki.mobile.core.LibrarySearch
import app.natki.mobile.core.Track
import app.natki.mobile.core.phone.PHONE_ALL
import app.natki.mobile.core.phone.PhoneGroup
import app.natki.mobile.core.phone.PhoneLibrary
import app.natki.mobile.core.phone.PhoneMusic
import app.natki.mobile.core.phone.PhoneSong
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.NatkiMenu
import app.natki.mobile.ui.components.PlanetLoading
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.components.Swap
import app.natki.mobile.ui.components.stepsAside
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** What is known of the files on the phone, for every row that shows one of them. */
val LocalPhoneMusic = compositionLocalOf { PhoneLibrary() }

/** The kind of file, in front of the artist. Songs that aren't files of the phone have none. */
@Composable
fun FormatBadge(songId: String) {
    val format = LocalPhoneMusic.current.find(songId)?.format?.takeIf { it.isNotEmpty() } ?: return
    val colors = NatkiTheme.colors
    Box(Modifier.clip(RoundedCornerShape(4.dp)).background(colors.surfaceHover).padding(horizontal = 4.dp, vertical = 1.dp)) {
        Text(format, style = NatkiTypography.mono(9f, colors.textSecondary), maxLines = 1)
    }
}

@Immutable
class PhoneActions(
    val look: () -> Unit,
    val play: (songs: List<Track>, start: Int, shuffle: Boolean?) -> Unit,
    val open: (PhoneGroup) -> Unit,
)

private enum class PhoneTab { SONGS, ALBUMS, ARTISTS, FOLDERS }

/** The way to the files on the phone, or to letting Natki read them. */
@Composable
fun PhoneTile(phone: PhoneLibrary, onClick: () -> Unit) {
    val strings = NatkiTheme.strings
    val colors = NatkiTheme.colors
    val covers = remember(phone) { phone.newest.map { it.track.thumbnail }.distinctBy { it.substringBefore('?') }.take(4) }
    QuickTile(
        title = strings.phone.title,
        detail = if (phone.isAllowed) strings.songsCount(phone.songs.size) else strings.phone.notAllowed,
        modifier = Modifier.fillMaxWidth(),
        onClick = onClick,
        trailing = { Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) { covers.forEach { ArtworkBox(it, 40.dp, 8.dp) } } },
    ) {
        Box(Modifier.size(44.dp).clip(RoundedCornerShape(9.dp)).background(colors.surfaceHover), contentAlignment = Alignment.Center) {
            Glyph(R.drawable.ic_phone, null, colors.textPrimary, 17.dp)
        }
    }
}

/** The music files on the phone: every song, and by album, artist and folder. */
@Composable
fun PhonePage(phone: PhoneLibrary, isCovered: Boolean, actions: PhoneActions, back: () -> Unit) {
    val strings = NatkiTheme.strings
    var tab by rememberSaveable { mutableStateOf(PhoneTab.SONGS) }
    // Null while nothing is being looked for
    var query by rememberSaveable { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) { actions.look() }
    BackHandler(enabled = !isCovered && query != null) { query = null }
    Column(Modifier.fillMaxSize().background(NatkiTheme.colors.canvas)) {
        query?.let { text ->
            FindOnPhone(phone, text, { query = it }, { query = null }, actions)
            return@Column
        }
        Row(Modifier.padding(start = 8.dp, end = TEXT_EDGE - DISC_AIR, top = 8.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            GlassDisc(R.drawable.ic_arrow_left, strings.back, back, Modifier.padding(end = 6.dp))
            PageTitle(strings.phone.title, Modifier.weight(1f))
            if (phone.songs.size > 1) GlassDisc(R.drawable.ic_search, strings.filterTracksPlaceholder, { query = "" })
        }
        when {
            !phone.isAllowed -> AskToRead(actions.look)
            !phone.isRead -> PlanetLoading()
            phone.songs.isEmpty() -> PlanetNote(title = strings.phone.nothing)
            else -> {
                Box(Modifier.padding(horizontal = TEXT_EDGE, vertical = 6.dp)) {
                    NatkiDropletSegmentedBar(
                        items = PhoneTab.entries,
                        selected = tab,
                        onSelect = { tab = it },
                        label = {
                            when (it) {
                                PhoneTab.SONGS -> strings.searchScopeSongs
                                PhoneTab.ALBUMS -> strings.searchScopeAlbums
                                PhoneTab.ARTISTS -> strings.people.artists
                                PhoneTab.FOLDERS -> strings.phone.folders
                            }
                        },
                    )
                }
                Swap(tab, Modifier.fillMaxSize()) { now ->
                    when (now) {
                        PhoneTab.SONGS -> Songs(phone, actions)
                        PhoneTab.ALBUMS -> Albums(phone.albums, actions.open)
                        PhoneTab.ARTISTS -> Artists(phone.artists, actions.open)
                        PhoneTab.FOLDERS -> Folders(phone.folders, actions.open)
                    }
                }
            }
        }
    }
}

@Composable
private fun AskToRead(look: () -> Unit) {
    val context = LocalContext.current
    val words = NatkiTheme.strings.phone
    // Android shows its question twice at most, after that only its settings can change the answer
    var isRefused by remember { mutableStateOf(false) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { yes ->
        isRefused = !yes && context is Activity && !ActivityCompat.shouldShowRequestPermissionRationale(context, PhoneMusic.PERMISSION)
        look()
    }
    PlanetNote(title = words.allowNote) {
        if (isRefused) {
            NatkiPill(context::openAppSettings, label = words.openSettings, icon = R.drawable.ic_settings, tone = PillTone.MAIN)
        } else {
            NatkiPill({ ask.launch(PhoneMusic.PERMISSION) }, label = words.allow, icon = R.drawable.ic_folder, tone = PillTone.MAIN)
        }
    }
}

private fun Context.openAppSettings() = startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", packageName, null)))

@Composable
private fun Songs(phone: PhoneLibrary, actions: PhoneActions) {
    val strings = NatkiTheme.strings
    var byName by rememberSaveable { mutableStateOf(false) }
    var showSort by remember { mutableStateOf(false) }
    val songs = remember(phone, byName) { (if (byName) phone.byName else phone.newest).map(PhoneSong::track) }
    val play = playPart(PHONE_ALL) { actions.play(songs, 0, false) }
    SongList(rememberLazyListState()) {
        item(key = "play") {
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = TEXT_EDGE - PAGE_EDGE, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                HeroPill(
                    label = if (play.isPlaying) strings.pause else strings.playAll,
                    icon = if (play.isPlaying) R.drawable.ic_pause else R.drawable.ic_play,
                    onClick = play.press,
                    modifier = Modifier.widthIn(min = 132.dp),
                )
                CircleAction(R.drawable.ic_shuffle, strings.shuffle, { actions.play(songs, 0, true) })
                Spacer(Modifier.weight(1f))
                ToolChip(R.drawable.ic_swap, if (byName) strings.screens.sortName else strings.phone.recentlyAdded, strings.screens.sortBy) { showSort = true }
            }
        }
        itemsIndexed(songs, key = { _, song -> song.id }, contentType = { _, _ -> "song" }) { index, song ->
            TrackRow(song, onPlay = { actions.play(songs, index, null) }, modifier = stepsAside())
        }
    }
    if (showSort) {
        NatkiMenu({ showSort = false }, title = strings.screens.sortBy) { close ->
            SheetRow(R.drawable.ic_clock, strings.phone.recentlyAdded, { close { byName = false } }, isOn = !byName)
            SheetRow(R.drawable.ic_sort_az, strings.screens.sortName, { close { byName = true } }, isOn = byName)
        }
    }
}

@Composable
private fun Albums(albums: List<PhoneGroup>, open: (PhoneGroup) -> Unit) {
    val strings = NatkiTheme.strings
    if (albums.isEmpty()) return PlanetNote(title = strings.searchNothingFound)
    CoverGrid(rememberLazyGridState()) { side ->
        items(albums, key = { it.id }, contentType = { "album" }) { album ->
            Box(stepsAside().padding(bottom = 18.dp)) { CoverCard(album.name, album.detail.ifEmpty { strings.songsCount(album.songs.size) }, album.cover, side) { open(album) } }
        }
    }
}

@Composable
private fun Artists(artists: List<PhoneGroup>, open: (PhoneGroup) -> Unit) {
    val strings = NatkiTheme.strings
    if (artists.isEmpty()) return PlanetNote(title = strings.searchNothingFound)
    SongList(rememberLazyListState()) {
        items(artists, key = { it.id }, contentType = { "artist" }) { artist ->
            CoverRow(artist.name, strings.songsCount(artist.songs.size), stepsAside(), onClick = { open(artist) }) { ArtworkBox(artist.cover, 50.dp, 25.dp, without = R.drawable.ic_artist) }
        }
    }
}

/** Two to a row, as many phones have just a few. */
@Composable
private fun Folders(folders: List<PhoneGroup>, open: (PhoneGroup) -> Unit) {
    val strings = NatkiTheme.strings
    CoverGrid(rememberLazyGridState()) {
        items(folders, key = { it.id }, contentType = { "folder" }) { folder ->
            QuickTile(folderTitle(folder, strings.phone.storage), strings.songsCount(folder.songs.size), stepsAside().fillMaxWidth().padding(bottom = 10.dp), { open(folder) }) { ArtworkBox(folder.cover, 44.dp, 9.dp, without = R.drawable.ic_folder) }
        }
    }
}

/** Music right at the top of the phone's storage lies in a folder Android calls 0. */
fun folderTitle(folder: PhoneGroup, storage: String): String = if (!folder.isAlbum && folder.name.all { it.isDigit() } && folder.detail.startsWith("/")) storage else folder.name

@Composable
private fun FindOnPhone(phone: PhoneLibrary, query: String, type: (String) -> Unit, leave: () -> Unit, actions: PhoneActions) {
    val strings = NatkiTheme.strings
    val keyboard = LocalFocusManager.current
    val search by produceState<LibrarySearch?>(null, phone) { value = withContext(Dispatchers.Default) { LibrarySearch(emptyList(), phone.byName.map { it.track }) } }
    val found by produceState<LibraryMatches?>(null, search, query) { value = search?.let { withContext(Dispatchers.Default) { it.find(query) } } }
    Column(Modifier.fillMaxSize().imePadding()) {
        FindBar(query, type, strings.filterTracksPlaceholder, leave)
        val songs = found?.songs ?: return@Column
        if (query.isNotBlank() && songs.isEmpty()) PlanetNote(title = strings.searchNothingFound)
        SongList(rememberLazyListState()) {
            itemsIndexed(songs, key = { _, song -> song.id }, contentType = { _, _ -> "song" }) { index, song ->
                TrackRow(song, onPlay = {
                    keyboard.clearFocus()
                    actions.play(songs, index, null)
                })
            }
        }
    }
}
