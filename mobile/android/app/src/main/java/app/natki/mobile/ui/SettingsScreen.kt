package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import app.natki.mobile.R
import app.natki.mobile.core.IpFamilyMode
import app.natki.mobile.core.LyricSize
import app.natki.mobile.core.LyricsPrefs
import app.natki.mobile.core.MusicService
import app.natki.mobile.core.PlaybackPrefs
import app.natki.mobile.core.SettingEntry
import app.natki.mobile.core.SettingSearch
import app.natki.mobile.core.SongTuning
import app.natki.mobile.core.SuggestionFilter
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.core.VideoUse
import app.natki.mobile.core.link.ComputerLink
import app.natki.mobile.core.link.LibrarySync
import app.natki.mobile.core.link.LinkState
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.core.offline.SmartConfig
import app.natki.mobile.diag.NatkiLog
import app.natki.mobile.i18n.AppLanguage
import app.natki.mobile.i18n.NatkiStrings
import app.natki.mobile.i18n.SettingStrings
import app.natki.mobile.i18n.stringsFor
import app.natki.mobile.ui.components.PlanetMark
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.Swap
import app.natki.mobile.ui.components.UnfoldingPage
import app.natki.mobile.ui.components.canBlur
import app.natki.mobile.ui.components.fadeEdges
import app.natki.mobile.ui.components.rememberUnfoldState
import app.natki.mobile.ui.guide.Guide
import app.natki.mobile.ui.guide.GuideSettings
import app.natki.mobile.ui.guide.Lesson
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography

class SettingsActions(
    val setHighQuality: (Boolean) -> Unit,
    val setPlayback: (PlaybackPrefs) -> Unit,
    val tune: (Track, SongTuning) -> Unit,
    val openLab: (LabTool) -> Unit,
    val openTuning: (Track) -> Unit,
    val setLyrics: (LyricsPrefs) -> Unit,
    val lyricSources: () -> List<String>,
    val openLyricsOptions: (Track) -> Unit,
    val setLanguage: (AppLanguage) -> Unit,
    val setCoverAccent: (Boolean) -> Unit,
    val setGlass: (Boolean) -> Unit,
    val setReduceMotion: (Boolean) -> Unit,
    val setOwnMusicOnly: (Boolean) -> Unit,
    val setSuggestions: (SuggestionFilter) -> Unit,
    val setBannerTurns: (Boolean) -> Unit,
    val openHidden: () -> Unit,
    val setIpFamily: (IpFamilyMode) -> Unit,
    val resetSession: () -> Unit,
    val setWifiOnly: (Boolean) -> Unit,
    val setSmartDownloads: (SmartConfig) -> Unit,
    val clearSmartDownloads: () -> Unit,
    val updateSmartDownloads: () -> Unit,
    val setIncludeBeta: (Boolean) -> Unit,
    val checkForUpdates: () -> Unit,
    val openUpdate: () -> Unit,
    val openLogs: () -> Unit,
    val profile: ProfileActions,
    val link: ComputerLink,
    val sync: LibrarySync,
    val setAutoSync: (Boolean) -> Unit,
    val setShareAccounts: (Boolean) -> Unit,
    val openLiked: () -> Unit,
    val openPlaylist: (UserPlaylist) -> Unit,
    val openGuide: (Guide) -> Unit,
    val accounts: AccountsModel,
    val importLink: () -> Unit,
)

enum class SettingsPage(@DrawableRes val icon: Int) {
    PROFILE(R.drawable.ic_profile),
    PLAYBACK(R.drawable.ic_headphones),
    LYRICS(R.drawable.ic_lyrics),
    SOUND(R.drawable.ic_equalizer),
    LOOK(R.drawable.ic_palette),
    HOME(R.drawable.ic_home),
    ACCOUNTS(R.drawable.ic_import),
    DOWNLOADS(R.drawable.ic_download),
    DEVICES(R.drawable.ic_phone),
    CONNECTION(R.drawable.ic_link),
    GUIDE(R.drawable.ic_touch),
    ABOUT(R.drawable.ic_info),
}

private class SettingsSection(val title: (SettingStrings) -> String, vararg val pages: SettingsPage)

/** Grouped like the desktop's sidebar. A new page only has to be named here to get its card; one left over in its row takes all of it. */
private val SECTIONS = listOf(
    SettingsSection({ it.listening }, SettingsPage.PLAYBACK, SettingsPage.LYRICS, SettingsPage.SOUND),
    SettingsSection({ it.look }, SettingsPage.LOOK, SettingsPage.HOME),
    SettingsSection({ it.library }, SettingsPage.ACCOUNTS, SettingsPage.DOWNLOADS, SettingsPage.DEVICES),
    SettingsSection({ it.system }, SettingsPage.GUIDE, SettingsPage.CONNECTION, SettingsPage.ABOUT),
)

private fun title(page: SettingsPage, strings: NatkiStrings): String = when (page) {
    SettingsPage.PROFILE -> strings.screens.profile.title
    SettingsPage.PLAYBACK -> strings.settingsPlaybackSection
    SettingsPage.LYRICS -> strings.lyrics
    SettingsPage.SOUND -> strings.screens.settings.sound.lab
    SettingsPage.LOOK -> strings.settingsAppearanceSection
    SettingsPage.HOME -> strings.navHome
    SettingsPage.ACCOUNTS -> strings.accounts.title
    SettingsPage.DOWNLOADS -> strings.downloads.settingsDownloadsSection
    SettingsPage.DEVICES -> strings.devices.title
    SettingsPage.CONNECTION -> strings.settingsNetworkSection
    SettingsPage.GUIDE -> strings.guide.title
    SettingsPage.ABOUT -> strings.screens.aboutSection
}

/** How it is set now, so the page needn't be opened to know. */
private fun summary(page: SettingsPage, state: NatkiUiState, link: LinkState, accounts: AccountsUi, strings: NatkiStrings): String {
    val words = strings.screens.settings
    return when (page) {
        SettingsPage.PROFILE -> state.profile.name
        SettingsPage.PLAYBACK -> if (state.highQualityAudio) words.highQuality else words.dataSaving
        SettingsPage.LYRICS -> "${words.textSize}: ${sizeLabel(state.lyricsPrefs.size, strings)}"
        SettingsPage.SOUND -> state.playbackPrefs.sound.heard.label(words.sound) ?: words.sound.off
        SettingsPage.LOOK -> state.language.nativeLabel
        SettingsPage.HOME -> if (state.homeZenMode) words.ownMusic else words.withSuggestions
        SettingsPage.ACCOUNTS -> accounts.all.values.filter { it.isConnected || it.hasExpired }.sortedBy { it.service }.joinToString { it.service.label }.ifEmpty { strings.accounts.signedOut }
        SettingsPage.DOWNLOADS -> {
            val ready = state.offlineSongs.filter { it.status == OfflineStatus.READY }
            strings.downloads.downloadsSummary(ready.size, formatStorage(ready.sumOf { it.bytes }))
        }
        SettingsPage.DEVICES -> link.computer?.name ?: presenceLabel(link, strings)
        SettingsPage.CONNECTION -> ipLabel(state.ipFamily, strings)
        SettingsPage.GUIDE -> strings.guide.practise
        SettingsPage.ABOUT -> state.update.availableUpdate?.let { strings.updateAvailable(it.tagName) } ?: state.version
    }
}

/** What is on each page, under the names its rows have. */
private fun settingNames(strings: NatkiStrings): List<Pair<SettingsPage, String>> {
    val words = strings.screens.settings
    return buildList {
        fun on(page: SettingsPage, vararg names: String) = names.forEach { add(page to it) }
        SettingsPage.entries.forEach { on(it, title(it, strings)) }
        on(SettingsPage.PROFILE, strings.screens.profile.editName, strings.screens.profile.photo, strings.screens.profile.insights)
        on(SettingsPage.PLAYBACK, words.autoplay, words.evenVolume, words.skipSilence, words.skipFailed, words.sound.crossfade, strings.highQualityAudio, words.beat, words.movingCover, words.video)
        on(SettingsPage.LYRICS, words.textSize, strings.lyricsSourceLabel)
        if (canBlur) on(SettingsPage.LYRICS, words.softLines)
        on(SettingsPage.LYRICS, words.readings)
        on(SettingsPage.SOUND, *LabTool.entries.map { labTitle(it, words.sound) }.toTypedArray())
        on(SettingsPage.LOOK, words.playerStyle, strings.coverAccentLabel)
        if (canBlur) on(SettingsPage.LOOK, words.glass)
        on(SettingsPage.LOOK, strings.reduceMotionLabel, strings.languageLabel)
        on(SettingsPage.HOME, strings.screens.ownMusicOnly, words.bannerTurns, words.hideExplicit, words.hideAi, strings.own.hidden)
        on(SettingsPage.ACCOUNTS, *MusicService.entries.map { it.label }.toTypedArray(), strings.importLink.action)
        on(SettingsPage.DOWNLOADS, strings.downloads.downloadWifiOnlyLabel, strings.downloads.smartDownloadsLabel)
        on(SettingsPage.DEVICES, strings.devices.pair, strings.devices.sync)
        on(SettingsPage.CONNECTION, strings.ipFamilyLabel, strings.resetSessionTitle)
        on(SettingsPage.GUIDE, *Lesson.entries.map(strings.guide.lesson).toTypedArray(), strings.guide.again)
        on(SettingsPage.ABOUT, strings.settingsUpdatesSection, strings.includeBetaLabel, strings.settingsDiagnosticsSection)
    }
}

private fun settingSearch(strings: NatkiStrings): SettingSearch<SettingsPage> =
    SettingSearch(settingNames(strings).zip(settingNames(stringsFor(AppLanguage.EN))) { (page, title), (_, english) -> SettingEntry(page, title, english) })

internal fun sizeLabel(size: LyricSize, strings: NatkiStrings): String = strings.screens.settings.let {
    when (size) {
        LyricSize.SMALL -> it.small
        LyricSize.MEDIUM -> it.medium
        LyricSize.LARGE -> it.large
        LyricSize.HUGE -> it.huge
    }
}

private fun ipLabel(mode: IpFamilyMode, strings: NatkiStrings): String = when (mode) {
    IpFamilyMode.AUTO -> strings.ipAuto
    IpFamilyMode.V4 -> strings.ipV4
    IpFamilyMode.V6 -> strings.ipV6
}

@Composable
fun SettingsScreen(state: NatkiUiState, sound: LabSound, isCovered: Boolean, actions: SettingsActions) {
    val playing = sound.song
    val strings = NatkiTheme.strings
    var page by rememberSaveable { mutableStateOf<SettingsPage?>(null) }
    var query by rememberSaveable { mutableStateOf("") }
    var sought by remember { mutableStateOf<String?>(null) }
    val keyboard = LocalFocusManager.current
    val open = { to: SettingsPage, setting: String? ->
        keyboard.clearFocus()
        sought = setting
        page = to
    }
    BackHandler(enabled = !isCovered && (page != null || query.isNotEmpty())) { if (page != null) page = null else query = "" }

    Box(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize().imePadding()) {
            Column(Modifier.padding(horizontal = TEXT_EDGE).padding(top = 12.dp, bottom = 4.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    PageTitle(strings.settingsTitle, Modifier.weight(1f))
                    ProfileButton(state.profile.photo, strings.screens.profile.title) { open(SettingsPage.PROFILE, null) }
                }
                NatkiField(
                    value = query,
                    onValueChange = { query = it },
                    placeholder = strings.screens.settings.find,
                    icon = R.drawable.ic_search,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                    keyboardActions = KeyboardActions(onSearch = { keyboard.clearFocus() }),
                    trailing = if (query.isEmpty()) null else ({ GlyphButton(R.drawable.ic_close, strings.clear, { query = "" }, tint = NatkiTheme.colors.textSecondary, size = 14.dp) }),
                )
            }
            Swap(query.isNotBlank(), Modifier.weight(1f), keeps = { !it }) { searching ->
                if (searching) FoundSettings(query) { open(it.page, it.title) } else SettingCards(state, actions.link, actions.accounts, playing) { open(it, null) }
            }
        }
        UnfoldingPage(page, rememberUnfoldState(isOpen = page != null)) { shown ->
            InnerPage(title(shown, strings), back = { page = null }) {
                CompositionLocalProvider(LocalSoughtSetting provides sought) { PageContent(shown, state, sound, actions) { open(it, null) } }
            }
        }
    }
}

@Composable
private fun SettingCards(state: NatkiUiState, link: ComputerLink, model: AccountsModel, playing: Track?, open: (SettingsPage) -> Unit) {
    val strings = NatkiTheme.strings
    val linked by link.state.collectAsState()
    val accounts by model.state.collectAsState()
    val crash by NatkiLog.lastCrash.collectAsState()
    LazyColumn(modifier = Modifier.fillMaxSize().fadeEdges(10.dp), contentPadding = PaddingValues(start = PAGE_EDGE, end = PAGE_EDGE, bottom = DOCK_ROOM)) {
        SECTIONS.forEachIndexed { index, section ->
            item(contentType = "section") {
                ListHeading(section.title(strings.screens.settings), isFirst = index == 0)
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    section.pages.toList().chunked(2).forEach { row ->
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            row.forEach { page ->
                                val crashed = page == SettingsPage.ABOUT && !crash.isNullOrBlank()
                                SettingCard(
                                    icon = page.icon,
                                    title = title(page, strings),
                                    note = summary(page, state, linked, accounts, strings),
                                    noteColor = if (crashed) NatkiTheme.colors.errorText else NatkiTheme.colors.textSecondary,
                                    modifier = Modifier.weight(1f),
                                    onClick = { open(page) },
                                ) { CardPicture(page, state, linked, accounts, playing) }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun FoundSettings(query: String, open: (SettingEntry<SettingsPage>) -> Unit) {
    val strings = NatkiTheme.strings
    val search = remember(strings) { settingSearch(strings) }
    val found = remember(search, query) { search.find(query) }
    if (found.isEmpty()) {
        PlanetNote(title = strings.screens.settings.nothingFound)
        return
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = PAGE_EDGE, end = PAGE_EDGE, top = 10.dp, bottom = DOCK_ROOM)) {
        item {
            SettingsGroup(
                *found.map<SettingEntry<SettingsPage>, @Composable () -> Unit> { entry ->
                    {
                        val on = title(entry.page, strings)
                        SettingLink(entry.page.icon, entry.title, on.takeIf { it != entry.title }, NatkiTheme.colors.textSecondary) { open(entry) }
                    }
                }.toTypedArray(),
            )
        }
    }
}

@Composable
private fun PageContent(page: SettingsPage, state: NatkiUiState, sound: LabSound, actions: SettingsActions, goTo: (SettingsPage) -> Unit) {
    val playing = sound.song
    if (page == SettingsPage.LYRICS) {
        LyricsSettings(state.lyricsPrefs, playing, remember { actions.lyricSources() }, actions.setLyrics, actions.openLyricsOptions)
        return
    }
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = PAGE_EDGE, end = PAGE_EDGE, top = 8.dp, bottom = DOCK_ROOM),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        when (page) {
            SettingsPage.PROFILE -> {
                item { ProfileCard(state, actions.profile) }
                item { InsightsRow(actions.profile) }
            }
            SettingsPage.PLAYBACK -> item { PlaybackSettings(state, actions) }
            SettingsPage.SOUND -> item {
                val lab = Lab(state.playbackPrefs, sound, state.personal.tuning(playing?.id.orEmpty()), actions.setPlayback, actions.tune)
                LabCards(lab, actions.openLab) { playing?.let(actions.openTuning) }
            }
            // Has its own list, its rows are put in order
            SettingsPage.LYRICS -> Unit
            SettingsPage.LOOK -> item { LookSettings(state, playing, actions) }
            SettingsPage.HOME -> item { HomeSettings(state, actions) }
            SettingsPage.ACCOUNTS -> item {
                val accounts by actions.accounts.state.collectAsState()
                SettingsGroup(*musicSources(accounts, actions.accounts::open, actions.accounts::openCheck, actions.importLink).toTypedArray())
            }
            SettingsPage.DOWNLOADS -> item { DownloadSettings(state, actions) }
            SettingsPage.DEVICES -> item { DevicesSettings(actions.link, actions.sync, state.autoSync, actions.setAutoSync, state.shareAccounts, actions.setShareAccounts) { JustCame(it, state.playlists, actions.openLiked, actions.openPlaylist) } }
            SettingsPage.CONNECTION -> item { ConnectionSettings(state.ipFamily, actions) }
            SettingsPage.GUIDE -> item { GuideSettings(state.lessonsDone, actions.openGuide, goTo) }
            SettingsPage.ABOUT -> item { AboutSettings(state, actions) }
        }
    }
}

private val CROSSFADES = listOf(0, 3, 6, 9, 12)

@Composable
private fun PlaybackSettings(state: NatkiUiState, actions: SettingsActions) {
    val strings = NatkiTheme.strings
    val words = strings.screens.settings
    val prefs = state.playbackPrefs
    val whenUsed = { use: VideoUse ->
        when (use) {
            VideoUse.OFF -> words.videoOff
            VideoUse.WIFI -> words.videoWifi
            VideoUse.ALWAYS -> words.videoAlways
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        SettingPicture { PlaybackBars(prefs, Modifier.fillMaxWidth().height(116.dp).padding(18.dp)) }
        SettingsGroup(
            { SettingToggleRow(R.drawable.ic_radio, words.autoplay, words.autoplayNote, prefs.autoplay) { actions.setPlayback(prefs.copy(autoplay = it)) } },
            { SettingToggleRow(R.drawable.ic_even_volume, words.evenVolume, null, prefs.evenVolume) { actions.setPlayback(prefs.copy(evenVolume = it)) } },
            { SettingToggleRow(R.drawable.ic_silence, words.skipSilence, null, prefs.skipSilence) { actions.setPlayback(prefs.copy(skipSilence = it)) } },
            { SettingToggleRow(R.drawable.ic_jump_over, words.skipFailed, null, prefs.skipFailed) { actions.setPlayback(prefs.copy(skipFailed = it)) } },
            {
                SettingChoiceRow(R.drawable.ic_crossfade, words.sound.crossfade, CROSSFADES, prefs.crossfadeSecs, { actions.setPlayback(prefs.copy(crossfadeSecs = it)) }) {
                    if (it == 0) words.sound.off else words.sound.seconds(it)
                }
            },
        )
        SettingsGroup(
            { SettingToggleRow(R.drawable.ic_music, strings.highQualityAudio, strings.highQualityAudioDesc, state.highQualityAudio, actions.setHighQuality) },
            { SettingToggleRow(R.drawable.ic_graphic_eq, words.beat, null, prefs.beat) { actions.setPlayback(prefs.copy(beat = it)) } },
            { SettingChoiceRow(R.drawable.ic_image, words.movingCover, VideoUse.entries, prefs.movingCover, { actions.setPlayback(prefs.copy(movingCover = it)) }, whenUsed) },
            { SettingChoiceRow(R.drawable.ic_play, words.video, VideoUse.entries, prefs.video, { actions.setPlayback(prefs.copy(video = it)) }, whenUsed) },
        )
    }
}

@Composable
private fun LookSettings(state: NatkiUiState, playing: Track?, actions: SettingsActions) {
    val strings = NatkiTheme.strings
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        val song = playing ?: state.recentSongs.firstOrNull() ?: state.likedSongs.firstOrNull()
        SettingPicture { LookPicture(song) }
        SettingsGroup({ PlayerLooks(song, state.playbackPrefs.look) { actions.setPlayback(state.playbackPrefs.copy(look = it)) } })
        val rows = buildList<@Composable () -> Unit> {
            add { SettingToggleRow(R.drawable.ic_album, strings.coverAccentLabel, null, state.coverAccentEnabled, actions.setCoverAccent) }
            if (canBlur) add { SettingToggleRow(R.drawable.ic_droplet, strings.screens.settings.glass, null, state.glass, actions.setGlass) }
            add { SettingToggleRow(R.drawable.ic_motion, strings.reduceMotionLabel, null, state.reduceMotion, actions.setReduceMotion) }
        }
        SettingsGroup(*rows.toTypedArray())
        SettingsGroup(
            { SettingChoiceRow(R.drawable.ic_globe, strings.languageLabel, AppLanguage.entries, state.language, actions.setLanguage) { it.nativeLabel } },
        )
    }
}

@Composable
private fun HomeSettings(state: NatkiUiState, actions: SettingsActions) {
    val screens = NatkiTheme.strings.screens
    val words = screens.settings
    val filter = state.suggestions
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        SettingPicture { HomePicture(state) }
        SettingsGroup(
            { SettingToggleRow(R.drawable.ic_library, screens.ownMusicOnly, null, state.homeZenMode, actions.setOwnMusicOnly) },
            { SettingToggleRow(R.drawable.ic_slides, words.bannerTurns, null, state.bannerTurns, actions.setBannerTurns) },
        )
        SettingsGroup(
            { SettingToggleRow(R.drawable.ic_explicit, words.hideExplicit, null, filter.hideExplicit) { actions.setSuggestions(filter.copy(hideExplicit = it)) } },
            { SettingToggleRow(R.drawable.ic_robot, words.hideAi, null, filter.hideAi) { actions.setSuggestions(filter.copy(hideAi = it)) } },
            {
                val own = NatkiTheme.strings.own
                val hidden = state.personal.unwanted
                SettingLink(R.drawable.ic_dislike, own.hidden, own.hiddenCount(hidden.songs.size + hidden.artists.size), NatkiTheme.colors.textSecondary, actions.openHidden)
            },
        )
    }
}

@Composable
private fun ConnectionSettings(ipFamily: IpFamilyMode, actions: SettingsActions) {
    val strings = NatkiTheme.strings
    SettingsGroup(
        { SettingChoiceRow(R.drawable.ic_link, strings.ipFamilyLabel, IpFamilyMode.entries, ipFamily, actions.setIpFamily) { ipLabel(it, strings) } },
        {
            SettingRow(R.drawable.ic_undo, strings.resetSessionTitle, note = strings.resetSessionDesc) {
                NatkiPill(onClick = actions.resetSession, label = strings.resetSessionAction)
            }
        },
    )
}

@Composable
private fun AboutSettings(state: NatkiUiState, actions: SettingsActions) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val logEntries by NatkiLog.entries.collectAsState()
    val lastCrash by NatkiLog.lastCrash.collectAsState()
    val update = state.update
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        SettingsGroup(
            {
                Row(
                    modifier = Modifier.padding(14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    PlanetMark(64.dp)
                    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(strings.aboutTitle, style = NatkiTypography.display(18f, colors.textPrimary))
                        Text("${state.version} · ${state.coreVersion}", style = NatkiTypography.mono(11.5f, colors.textSecondary))
                    }
                }
            },
        )
        SettingsGroup(
            {
                val available = update.availableUpdate
                SettingRow(
                    icon = R.drawable.ic_update,
                    title = strings.settingsUpdatesSection,
                    note = update.error ?: update.statusText ?: strings.installedVersionLabel(state.version),
                    noteColor = if (update.error != null) colors.errorText else colors.textSecondary,
                ) {
                    NatkiPill(
                        onClick = if (available != null) actions.openUpdate else actions.checkForUpdates,
                        label = if (available != null) strings.install else strings.screens.checkNow,
                        tone = if (available != null) PillTone.MAIN else PillTone.QUIET,
                        enabled = !update.isChecking && !update.isDownloading,
                    )
                }
            },
            {
                SettingToggleRow(R.drawable.ic_flask, strings.includeBetaLabel, strings.includeBetaDesc, update.includeBeta, actions.setIncludeBeta)
            },
            {
                val crashed = !lastCrash.isNullOrBlank()
                SettingLink(
                    icon = R.drawable.ic_pulse,
                    title = strings.settingsDiagnosticsSection,
                    note = if (crashed) strings.crashCapturedSummary(logEntries.size) else strings.logsRecordedSummary(logEntries.size),
                    noteColor = if (crashed) colors.errorText else colors.textSecondary,
                    onClick = actions.openLogs,
                )
            },
        )
    }
}

/** A row that leads to more. */
@Composable
private fun SettingLink(@DrawableRes icon: Int, title: String, note: String?, noteColor: Color, onClick: () -> Unit) {
    SettingRow(icon, title, Modifier.clickable(onClick = onClick), note, noteColor) {
        Glyph(R.drawable.ic_chevron, null, NatkiTheme.colors.textTertiary, 16.dp)
    }
}
