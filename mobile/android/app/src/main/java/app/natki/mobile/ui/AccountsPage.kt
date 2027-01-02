package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.AccountList
import app.natki.mobile.core.AccountSong
import app.natki.mobile.core.MusicAccount
import app.natki.mobile.core.MusicService
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.i18n.NatkiStrings
import app.natki.mobile.importer.ImportPhase
import app.natki.mobile.importer.ImportState
import app.natki.mobile.ui.components.NatkiDialog
import app.natki.mobile.ui.components.NatkiMenu
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.PlanetLoading
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.components.UnfoldingPage
import app.natki.mobile.ui.components.fadeEdges
import app.natki.mobile.ui.components.rememberUnfoldState
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography

/** Whether songs are asked for as the YouTube Music account, which only its own page speaks of. */
@Immutable
class PlaysWithAccount(val isOn: Boolean, val set: (Boolean) -> Unit)

/** An account's page, the service's page to sign in on, and the choice between all of them: over whatever asked for it. */
@Composable
fun AccountsHost(model: AccountsModel, state: AccountsUi, import: ImportState, playlists: List<UserPlaylist>, playing: PlaysWithAccount, hear: (Track) -> Unit, importLink: () -> Unit) {
    val here = remember(playlists) { playlists.mapTo(HashSet()) { it.id } }
    UnfoldingPage(state.open, rememberUnfoldState(isOpen = state.open != null)) { AccountPage(it, model, state, import, here, playing) }
    UnfoldingPage(state.openList, rememberUnfoldState(isOpen = state.openList != null)) { ListSongsPage(it, model, state) }
    UnfoldingPage(state.signingIn, rememberUnfoldState(isOpen = state.signingIn != null)) { session ->
        // Folding away it has nothing more to say
        if (state.signingIn == session) SignInPage(session, done = { model.signedIn(session) }, close = model::stopSignIn)
    }
    UnfoldingPage(Unit.takeIf { state.isCheckOpen }, rememberUnfoldState(isOpen = state.isCheckOpen)) { SongsToCheckPage(model, state.toCheck, hear) }
    if (state.areSourcesOpen) {
        NatkiSheet(onDismiss = model::closeSources, title = NatkiTheme.strings.accounts.title) { close ->
            SheetGroup { musicSources(state, model::open, model::openCheck) { close(importLink) }.forEach { it() } }
        }
    }
}

/** Every place music can be brought from, one row each. */
internal fun musicSources(state: AccountsUi, open: (MusicService) -> Unit, check: () -> Unit, importLink: () -> Unit): List<@Composable () -> Unit> =
    MusicService.entries.map<MusicService, @Composable () -> Unit> { service ->
        {
            val account = state.account(service)
            val colors = NatkiTheme.colors
            Source(service.icon, service.label, accountNote(account, NatkiTheme.strings), if (account.hasExpired) colors.warnText else colors.textSecondary) { open(service) }
        }
    } + listOfNotNull(
        { Source(R.drawable.ic_link, NatkiTheme.strings.importLink.action, null, NatkiTheme.colors.textSecondary, importLink) },
        state.toCheck.size.takeIf { it > 0 }?.let { count ->
            { Source(R.drawable.ic_versions, NatkiTheme.strings.importLink.toCheck, NatkiTheme.strings.songsCount(count), NatkiTheme.colors.warnText, check) }
        },
    )

@Composable
private fun Source(icon: Int, title: String, note: String?, noteColor: Color, open: () -> Unit) =
    SettingRow(icon, title, Modifier.clickable(onClick = open), note, noteColor) { Glyph(R.drawable.ic_chevron, null, NatkiTheme.colors.textTertiary, 16.dp) }

internal fun accountNote(account: MusicAccount, strings: NatkiStrings): String = when {
    account.hasExpired -> strings.accounts.expired
    account.isConnected -> account.name
    else -> strings.accounts.signedOut
}

private fun listTitle(list: AccountList, service: MusicService, strings: NatkiStrings): String = when {
    list.isArtists -> strings.accounts.artists
    !list.isLiked -> list.title
    service == MusicService.APPLE_MUSIC -> strings.accounts.librarySongs
    else -> strings.filterLiked
}

@Composable
private fun AccountPage(service: MusicService, model: AccountsModel, state: AccountsUi, import: ImportState, here: Set<String>, playing: PlaysWithAccount) {
    val strings = NatkiTheme.strings
    val words = strings.accounts
    val account = state.account(service)
    BackHandler(onBack = model::close)
    Box(Modifier.fillMaxSize().background(NatkiTheme.colors.canvas).safeDrawingPadding()) {
        InnerPage(service.label, back = model::close) {
            when {
                state.isChecking -> PlanetNote(words.checking)
                account.isConnected -> ConnectedAccount(account, model, state, import, here, playing)
                else -> {
                    val why = if (account.hasExpired) words.expired else if (state.signInFailed) words.signInFailed else words.signedOut
                    PlanetNote(why) { NatkiPill({ model.signIn(service) }, label = words.signIn, icon = service.icon, tone = PillTone.MAIN) }
                }
            }
        }
    }
}

@Composable
private fun ConnectedAccount(account: MusicAccount, model: AccountsModel, state: AccountsUi, import: ImportState, here: Set<String>, playing: PlaysWithAccount) {
    val strings = NatkiTheme.strings
    val words = strings.accounts
    val ownImport = import.takeIf { it.account?.service == account.service }
    Column(Modifier.fillMaxSize()) {
        LazyColumn(
            modifier = Modifier.weight(1f).fadeEdges(10.dp),
            contentPadding = PaddingValues(start = PAGE_EDGE, end = PAGE_EDGE, top = 8.dp, bottom = 20.dp),
        ) {
            item(key = "account") { AccountRows(account, model, state, isImporting = ownImport?.isRunning == true, playing) }
            item(key = "heading") {
                Row(verticalAlignment = Alignment.Bottom) {
                    Box(Modifier.weight(1f)) { ListHeading(words.lists, isFirst = false) }
                    if (account.lists.size > 1) {
                        val isAll = account.lists.all { it.id in state.chosen }
                        ToolChip(R.drawable.ic_select, if (isAll) strings.downloads.selectNone else strings.downloads.selectAll) { model.chooseAll(!isAll) }
                    }
                }
            }
            items(account.lists, key = { it.id }, contentType = { "list" }) { list ->
                AccountListRow(list, listTitle(list, account.service, strings), isHere = list.playlistId in here && !list.isNew, isChosen = list.id in state.chosen, { model.choose(list.id) }) { model.openList(list) }
            }
            if (state.isReading && account.lists.size <= 1) item(key = "reading") { PlanetLoading() }
            if (state.readFailed) {
                item(key = "failed") {
                    PlanetNote(strings.importLink.accountFailed) { NatkiPill(model::readAgain, label = strings.retry, icon = R.drawable.ic_update) }
                }
            }
        }
        Column(Modifier.fillMaxWidth().padding(horizontal = TEXT_EDGE).padding(top = 8.dp, bottom = 12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            if (ownImport?.isRunning == true) {
                Bringing(ownImport, account, model::stop)
            } else {
                if (ownImport != null && ownImport.phase != ImportPhase.IDLE) Brought(ownImport, canCheck = state.toCheck.isNotEmpty(), model::openCheck)
                val count = state.chosen.size
                NatkiPill(
                    onClick = model::bring,
                    modifier = Modifier.fillMaxWidth(),
                    label = if (count == 0) words.chooseSome else words.bring(count),
                    icon = R.drawable.ic_import,
                    tone = PillTone.MAIN,
                    enabled = count > 0 && !import.isRunning,
                )
            }
        }
    }
}

@Composable
private fun AccountRows(account: MusicAccount, model: AccountsModel, state: AccountsUi, isImporting: Boolean, playing: PlaysWithAccount) {
    val strings = NatkiTheme.strings
    val words = strings.accounts
    var isMenuOpen by remember { mutableStateOf(false) }
    var isUndoing by remember { mutableStateOf(false) }
    var isLeaving by remember { mutableStateOf(false) }
    val note = if (state.wasUndone) words.undone else account.importedAtMs?.let { words.importedAt(shortTime(it)) } ?: words.neverImported
    val rows = listOfNotNull<@Composable () -> Unit>(
        {
            SettingRow(account.service.icon, account.name.ifBlank { account.service.label }, note = note) {
                GlyphButton(R.drawable.ic_more, strings.moreOptions, { isMenuOpen = true })
            }
        },
        { SettingToggleRow(R.drawable.ic_update, words.autoImport, null, account.autoImport, model::setAutoImport) },
        if (account.service != MusicService.YOUTUBE_MUSIC) null else ({ SettingToggleRow(R.drawable.ic_play, words.playWith, words.playWithNote, playing.isOn, playing.set) }),
    )
    SettingsGroup(*rows.toTypedArray())
    if (isMenuOpen) {
        NatkiMenu({ isMenuOpen = false }, title = account.service.label) { close ->
            SheetRow(R.drawable.ic_update, words.readAgain, { close(model::readAgain) }, enabled = !state.isReading)
            if (account.canUndo) SheetRow(R.drawable.ic_undo, words.undo, { close { isUndoing = true } }, enabled = !isImporting)
            SheetRow(R.drawable.ic_sign_out, words.signOut, { close { isLeaving = true } }, danger = true)
        }
    }
    if (isUndoing) Sure("${words.undo}?", words.undoNote, words.undo, { isUndoing = false }, model::undo)
    if (isLeaving) Sure(words.signOutTitle(account.service.label), words.signOutNote, words.signOut, { isLeaving = false }, model::signOut)
}

@Composable
private fun Sure(title: String, note: String, yes: String, close: () -> Unit, act: () -> Unit) {
    NatkiDialog(
        title = title,
        onDismiss = close,
        confirm = yes,
        onConfirm = {
            close()
            act()
        },
        danger = true,
    ) { Text(note, color = NatkiTheme.colors.textSecondary, fontSize = 14.sp, lineHeight = 20.sp) }
}

@Composable
private fun AccountListRow(list: AccountList, title: String, isHere: Boolean, isChosen: Boolean, choose: () -> Unit, open: () -> Unit) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val note = listOfNotNull(
        list.songs.takeIf { it > 0 }?.let { strings.songsCount(it) },
        strings.accounts.isHere.takeIf { isHere },
    ).joinToString(" · ")
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .clickable(onClick = choose)
            .picks(isChosen)
            .heightIn(min = 68.dp)
            .padding(horizontal = 8.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ArtworkBox(list.cover, 52.dp, without = if (list.isLiked) R.drawable.ic_heart_filled else if (list.isArtists) R.drawable.ic_following else R.drawable.ic_music)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, color = colors.textPrimary, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (note.isNotEmpty()) Text(note, color = colors.textSecondary, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        PickMark(isChosen)
        if (list.isArtists) Spacer(Modifier.width(48.dp)) else GlyphButton(R.drawable.ic_chevron, strings.accounts.chooseSongs, open, size = 16.dp)
    }
}

/** The songs of one list, for leaving some of them out. What is chosen counts once the page is closed. */
@Composable
private fun ListSongsPage(list: AccountList, model: AccountsModel, state: AccountsUi) {
    val strings = NatkiTheme.strings
    BackHandler(onBack = model::closeList)
    Box(Modifier.fillMaxSize().background(NatkiTheme.colors.canvas).safeDrawingPadding()) {
        InnerPage(listTitle(list, state.open ?: MusicService.SPOTIFY, strings), back = model::closeList) {
            val songs = state.songs
            when {
                state.songsFailed -> PlanetNote(strings.importLink.accountFailed) { NatkiPill(model::readSongs, label = strings.retry, icon = R.drawable.ic_update) }
                songs == null -> PlanetLoading()
                else -> LazyColumn(contentPadding = PaddingValues(start = PAGE_EDGE, end = PAGE_EDGE, top = 8.dp, bottom = 20.dp)) {
                    item(key = "all") {
                        val isAll = state.leftOut.isEmpty()
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Box(Modifier.weight(1f)) { ListHeading(strings.accounts.chosenSongs(songs.size - state.leftOut.size, songs.size), isFirst = true) }
                            if (songs.isNotEmpty()) ToolChip(R.drawable.ic_select, if (isAll) strings.downloads.selectNone else strings.downloads.selectAll) { model.chooseAllSongs(!isAll) }
                        }
                    }
                    // A list may have the same song twice
                    items(songs.size, contentType = { "song" }) { at -> songs[at].let { song -> AccountSongRow(song, isChosen = song.id !in state.leftOut) { model.chooseSong(song.id) } } }
                }
            }
        }
    }
}

@Composable
private fun AccountSongRow(song: AccountSong, isChosen: Boolean, choose: () -> Unit) {
    val colors = NatkiTheme.colors
    Row(
        modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).clickable(onClick = choose).picks(isChosen).heightIn(min = 60.dp).padding(8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ArtworkBox(song.cover, 44.dp)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(song.title, color = if (isChosen) colors.textPrimary else colors.textSecondary, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(song.artist, color = colors.textSecondary, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        PickMark(isChosen)
    }
}

/** Which list is on, and how far it is. */
@Composable
private fun ColumnScope.Bringing(import: ImportState, account: MusicAccount, stop: () -> Unit) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val list = import.title.ifEmpty { account.lists.firstOrNull { it.id == import.key }?.let { listTitle(it, account.service, strings) }.orEmpty() }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            val title = if (import.lists == 0) strings.accounts.title else list
            Text(title, color = colors.textPrimary, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            val at = strings.accounts.listOf(import.list, import.lists).takeIf { import.lists > 1 && import.waitingSecs == null }
            Text(
                listOfNotNull(at, import.progressText(strings.importLink)).joinToString(" · "),
                style = NatkiTypography.mono(12f, colors.textSecondary),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        NatkiPill(stop, label = strings.importLink.stop, tone = PillTone.DANGER)
    }
    LinearProgressIndicator(
        progress = { if (import.total > 0) import.done.toFloat() / import.total else 0f },
        modifier = Modifier.fillMaxWidth(),
        color = colors.accent,
        trackColor = colors.surfaceHover,
    )
    if (import.heldBack) AllowBackground()
}

@Composable
private fun Brought(import: ImportState, canCheck: Boolean, check: () -> Unit) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val hasFailed = import.phase == ImportPhase.FAILED
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(import.resultText(strings.importLink), color = if (hasFailed) colors.errorText else colors.textPrimary, fontSize = 14.sp, lineHeight = 20.sp)
            if (import.unread > 0 && !hasFailed) Text(strings.accounts.unread(import.unread), color = colors.warnText, fontSize = 13.sp)
        }
        if (canCheck && import.missing + import.doubtful > 0) NatkiPill(check, label = strings.importLink.toCheck, icon = R.drawable.ic_versions)
    }
}
