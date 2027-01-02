package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.fadeIn
import androidx.compose.animation.core.snap
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.core.IpFamilyMode
import app.natki.mobile.core.StreamErrorKindUi
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.core.lyrics.LyricsLoader
import app.natki.mobile.core.link.AutoSync
import app.natki.mobile.core.link.ComputerLink
import app.natki.mobile.core.link.LibrarySync
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.core.phone.PHONE_ALL
import app.natki.mobile.i18n.stringsFor
import app.natki.mobile.playback.PlaybackController
import app.natki.mobile.playback.PlaybackUiState
import app.natki.mobile.playback.SleepTimerOption
import app.natki.mobile.playback.withoutPlace
import app.natki.mobile.ui.components.Island
import app.natki.mobile.ui.components.LocalOverlays
import app.natki.mobile.ui.components.NatkiDialog
import app.natki.mobile.ui.components.NatkiToastHost
import app.natki.mobile.ui.components.OverlayHost
import app.natki.mobile.ui.components.Overlays
import app.natki.mobile.ui.components.Swap
import app.natki.mobile.ui.components.ToastTimer
import app.natki.mobile.ui.components.ToastTone
import app.natki.mobile.ui.components.backdropSource
import app.natki.mobile.ui.components.rememberBackdrop
import app.natki.mobile.ui.components.rememberIslandState
import app.natki.mobile.ui.guide.GuideActions
import app.natki.mobile.ui.guide.GuideScreen
import app.natki.mobile.ui.guide.rememberGuideCover
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import app.natki.mobile.update.ApkInstaller
import app.natki.mobile.update.AvailableUpdate
import app.natki.mobile.update.InstallLaunchResult
import app.natki.mobile.update.formatBytesMb
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update

@Composable
fun NatkiApp(
    viewModel: NatkiViewModel,
    playbackController: PlaybackController,
    link: ComputerLink,
    sync: LibrarySync,
    autoSync: AutoSync,
) {
    val ui by viewModel.state.collectAsState()
    val steady = remember(playbackController) { playbackController.state.map { it.withoutPlace() }.distinctUntilChanged() }
    val playback by steady.collectAsState(remember { playbackController.state.value.withoutPlace() })
    val place = playbackController.state.collectAsState()
    val clock = remember { { place.value.positionMs } }

    NatkiTheme(
        coverPalette = if (ui.coverAccentEnabled) ui.currentCoverPalette else null,
        reduceMotion = ui.reduceMotion,
        glass = ui.glass,
        language = ui.language,
    ) {
        val offlineActions = remember(viewModel) {
            OfflineActions(
                onDownload = viewModel::downloadTracks,
                onRemove = viewModel::removeDownloads,
                onKeep = viewModel::keepDownload,
                onPause = viewModel::setDownloadsPaused,
            )
        }
        val downloadProgress = viewModel.downloadProgress.collectAsState()
        val offlineUi = remember(ui.offlineSongs, ui.downloadsPaused) {
            OfflineUi(ui.offlineSongs.associateBy { it.track.id }, downloadProgress, ui.downloadsPaused, offlineActions)
        }
        val behind = rememberBackdrop()
        val overlays = remember(behind) { Overlays(behind) }
        val picks = remember { SongPicks() }
        val dockPlace = remember { DockPlace() }
        val phone by viewModel.phone.collectAsState()
        CompositionLocalProvider(LocalPersonal provides ui.personal, LocalPhoneMusic provides phone, LocalSongPicks provides picks, LocalDockPlace provides dockPlace, LocalOfflineUi provides offlineUi, LocalSongClock provides clock, LocalOverlays provides overlays) {
            // A screen reader stays with what lies on top
            val app = Modifier.fillMaxSize().backdropSource(behind, NatkiTheme.colors.canvas) { !overlays.isEmpty }
            Box(modifier = if (overlays.isBusy) app.clearAndSetSemantics {} else app) {
                val covering = rememberGuideCover(ui.guide)
                // Under the guide the app gets ready, and nobody sees or reaches it yet
                val accounts by viewModel.accounts.state.collectAsState()
                val isAway = ui.guide != null || accounts.open != null || accounts.signingIn != null || accounts.isCheckOpen
                val under = if (isAway) Modifier.clearAndSetSemantics {} else Modifier
                Box(under.drawWithContent { if (!covering.isWhole) drawContent() }) {
                    NatkiAppContent(ui, playback, viewModel, playbackController, link, sync, autoSync)
                }
                GuideScreen(covering, ui, rememberGuideActions(viewModel, link, sync))
                val playing = PlaysWithAccount(ui.playsWithAccount, viewModel::setPlaysWithAccount)
                AccountsHost(viewModel.accounts, accounts, ui.importLink.state, ui.playlists, playing, hear = playbackController::hear, importLink = viewModel::showImportLink)
                // The computer hears of it soon, as of any other change
                val signedInTo = accounts.all.values.filter { it.isConnected }.map { it.service }
                LaunchedEffect(signedInTo, ui.shareAccounts) { if (ui.shareAccounts && signedInTo.isNotEmpty()) autoSync.libraryChanged() }
            }
            OverlayHost(overlays)
            NotificationAsk(isWanted = ui.importLink.state.run { isRunning && account?.isQuiet != true } || ui.offlineSongs.any { it.status == OfflineStatus.QUEUED || it.status == OfflineStatus.DOWNLOADING })
            OpeningScene(isReady = ui.isGuideDecided)
        }
    }
}

@Composable
private fun rememberGuideActions(viewModel: NatkiViewModel, link: ComputerLink, sync: LibrarySync): GuideActions = remember(viewModel, link, sync) {
    GuideActions(
        go = viewModel::goInGuide,
        close = viewModel::closeGuide,
        learn = viewModel::learn,
        lessonDone = viewModel::lessonDone,
        setLanguage = viewModel::setLanguage,
        setLook = viewModel::setPlayerLook,
        profile = ProfileActions(viewModel::setProfileName, viewModel::setProfilePhoto, listens = { emptyList() }, play = { _, _ -> }),
        importMusic = viewModel.accounts::openSources,
        link = link,
        sync = sync,
    )
}

@Composable
private fun NatkiAppContent(
    ui: NatkiUiState,
    playback: PlaybackUiState,
    viewModel: NatkiViewModel,
    playbackController: PlaybackController,
    link: ComputerLink,
    sync: LibrarySync,
    autoSync: AutoSync,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val context = LocalContext.current
    val haptics = LocalHapticFeedback.current
    val picks = LocalSongPicks.current
    val taste = viewModel.taste

    val island = rememberIslandState()
    var showSleepTimer by remember { mutableStateOf(false) }
    var showFocusMode by remember { mutableStateOf(false) }
    var showDiagnostics by remember { mutableStateOf(false) }
    var songMenu by remember { mutableStateOf<SongMenu?>(null) }
    var songInfo by remember { mutableStateOf<Track?>(null) }
    var artistChoice by remember { mutableStateOf<Track?>(null) }
    var lyricsOptions by remember { mutableStateOf<Track?>(null) }
    var toAdd by remember { mutableStateOf<List<Track>?>(null) }
    var toNewPlaylist by remember { mutableStateOf<List<Track>?>(null) }
    var cardMenu by remember { mutableStateOf<HomeItem?>(null) }
    var playlistMenu by remember { mutableStateOf<UserPlaylist?>(null) }
    var sharedSong by remember { mutableStateOf<Track?>(null) }
    var tunedSong by remember { mutableStateOf<Track?>(null) }
    var showLab by remember { mutableStateOf(false) }
    var labTool by remember { mutableStateOf<LabTool?>(null) }
    val labSound = remember(playback.isPlaying, playback.currentTrack) { LabSound(playbackController.beat, playback.isPlaying, playback.currentTrack) }
    var versionsOf by remember { mutableStateOf<Track?>(null) }
    var editedSong by remember { mutableStateOf<Track?>(null) }
    var lessOf by remember { mutableStateOf<Track?>(null) }
    var showHidden by remember { mutableStateOf(false) }
    var lastCompletedFocusCount by remember { mutableStateOf(playback.focusTimer.completedSessions) }

    LaunchedEffect(playback.focusTimer.completedSessions) {
        val currentCount = playback.focusTimer.completedSessions
        if (currentCount > lastCompletedFocusCount) {
            lastCompletedFocusCount = currentCount
            viewModel.postToast(stringsFor(ui.language).focusSessionCompleted)
        }
    }

    LaunchedEffect(playback.queue) {
        viewModel.protectQueueFromEviction(playback.queue.mapTo(HashSet()) { it.id })
    }

    val openPages by viewModel.pages.state.collectAsState()
    LaunchedEffect(openPages) {
        openPages.forEach { if (it is OpenCollection) playbackController.addLateSongs(it.detail.id, it.detail.songs) }
    }

    LaunchedEffect(ui.highQualityAudio) {
        playbackController.setHighQuality(ui.highQualityAudio)
    }

    LaunchedEffect(ui.playbackPrefs, ui.suggestions.hideAi) {
        playbackController.setPrefs(ui.playbackPrefs, ui.suggestions.hideAi)
    }

    LaunchedEffect(playback.skipped) {
        val skipped = playback.skipped ?: return@LaunchedEffect
        viewModel.postToast(stringsFor(ui.language).screens.settings.skipped(skipped.title), tone = ToastTone.WARN)
        playbackController.skippedShown()
    }

    LaunchedEffect(playback.replaced) {
        val replaced = playback.replaced ?: return@LaunchedEffect
        viewModel.postToast(stringsFor(ui.language).screens.settings.replaced(replaced.title))
        playbackController.replacedShown()
    }

    LaunchedEffect(playback.currentTrack?.id, ui.coverAccentEnabled, ui.personal.edits) {
        viewModel.updateCoverPaletteFor(playback.currentTrack)
    }

    LaunchedEffect(playback.saves) { if (playback.saves > 0) viewModel.refreshLibrary() }

    LaunchedEffect(playback.error, playback.streamError) {
        val rawErr = playback.error ?: return@LaunchedEffect
        val info = playback.streamError
        val s = stringsFor(ui.language)
        if (info != null) {
            val localized = when (info.kind) {
                StreamErrorKindUi.BOT_CHECK -> s.streamErrBotCheck(info.cooldownSecs, info.bothIpBlocked)
                StreamErrorKindUi.RATE_LIMITED -> s.streamErrRateLimited(info.cooldownSecs)
                StreamErrorKindUi.AUTH_EXPIRED -> s.streamErrAuthExpired
                StreamErrorKindUi.PREMIUM_OR_AGE_RESTRICTED -> s.streamErrRestricted
                StreamErrorKindUi.GEO_OR_UNAVAILABLE -> s.streamErrUnavailable
                StreamErrorKindUi.CDN_FORBIDDEN -> s.streamErrCdnForbidden(info.cooldownSecs)
                StreamErrorKindUi.NETWORK -> s.streamErrNetwork
                StreamErrorKindUi.FILE_GONE -> s.phone.fileGone
                StreamErrorKindUi.FILE_LOCKED -> s.phone.fileLocked
                StreamErrorKindUi.OTHER -> rawErr.ifBlank { s.streamErrOther }
            }
            val (actionLabel, onAction) = when (info.kind) {
                StreamErrorKindUi.BOT_CHECK,
                StreamErrorKindUi.CDN_FORBIDDEN,
                StreamErrorKindUi.RATE_LIMITED,
                -> if (ui.ipFamily != IpFamilyMode.V4) {
                    s.actionSwitchIpv4 to {
                        viewModel.setIpFamily(IpFamilyMode.V4, notify = false)
                        playbackController.retryCurrentTrack()
                    }
                } else {
                    s.actionResetSession to {
                        viewModel.resetYouTubeSession()
                        playbackController.retryCurrentTrack()
                    }
                }
                StreamErrorKindUi.AUTH_EXPIRED -> s.actionResetSession to {
                    viewModel.resetYouTubeSession()
                    playbackController.retryCurrentTrack()
                }
                StreamErrorKindUi.NETWORK -> s.retry to {
                    playbackController.retryCurrentTrack()
                }
                else -> null to null
            }
            val tone = when (info.kind) {
                StreamErrorKindUi.BOT_CHECK,
                StreamErrorKindUi.RATE_LIMITED,
                -> ToastTone.WARN
                else -> ToastTone.ERROR
            }
            viewModel.postToast(localized, tone = tone, actionLabel = actionLabel, onAction = onAction)
        } else {
            viewModel.postToast(rawErr, tone = ToastTone.ERROR, actionLabel = s.retry) {
                playbackController.retryCurrentTrack()
            }
        }
        playbackController.clearError()
    }

    val share: (String) -> Unit = remember(context) { context::shareText }
    val noRadio = { viewModel.postToast(strings.people.noRadio, tone = ToastTone.ERROR) }
    // The player lies over the page that is being opened
    val goToArtist: (Track) -> Unit = remember(viewModel, island) {
        { song ->
            val onPhone = viewModel.phone.value.artistOf(song.id)
            if (onPhone != null) {
                island.close()
                viewModel.pages.openPhone(onPhone)
            } else if (", " in song.artist) {
                artistChoice = song
            } else {
                island.close()
                viewModel.pages.openArtistOf(song)
            }
        }
    }
    val songActions = remember(viewModel, playbackController, strings) {
        SongActions(
            toggleLike = viewModel::toggleLike,
            playNext = {
                playbackController.playNext(it)
                viewModel.postToast(strings.willPlayNext)
            },
            addToQueue = {
                playbackController.addToQueue(it)
                viewModel.postToast(strings.addedToQueue)
            },
            addToPlaylist = { toAdd = listOf(it) },
            openSleepTimer = { showSleepTimer = true },
            openFocus = { showFocusMode = true },
            openLyricsOptions = { lyricsOptions = it },
            ways = SongWays(
                startRadio = { playbackController.startRadio(it, noRadio) },
                openArtist = goToArtist,
                openAlbum = {
                    island.close()
                    val onPhone = viewModel.phone.value.albumOf(it.id)
                    if (onPhone != null) viewModel.pages.openPhone(onPhone) else viewModel.pages.openAlbumOf(it)
                },
                openInfo = { songInfo = it },
                share = { song -> viewModel.phone.value.find(song.id)?.let(context::shareFile) ?: run { sharedSong = song } },
                openTuning = { tunedSong = it },
                openLab = {
                    labTool = null
                    showLab = true
                },
                chooseSpeaker = { if (!Speakers.choose(context)) viewModel.postToast(strings.own.noSpeakers, tone = ToastTone.WARN) },
                openVersions = { versionsOf = it },
                edit = { editedSong = it },
                suggestLess = { lessOf = it },
                select = picks::start,
            ),
        )
    }
    val songRows = remember(playback.currentTrack?.id, ui.likedIds, songActions) {
        SongRowsUi(
            currentId = playback.currentTrack?.id,
            likedIds = ui.likedIds,
            openMenu = { songMenu = it },
            openCard = { cardMenu = it },
            playNext = songActions.playNext,
            toggleLike = songActions.toggleLike,
        )
    }
    // On its way to the next song it is still playing
    val isHeard = playback.isPlaying || playback.isResolving || playback.isBuffering
    val heard = remember(playback.source, isHeard) { Heard(playback.source, isHeard, playbackController::togglePlayPause) }
    // Made once: a page that gets new ones with every toast is composed all over with every toast
    val playQueue: (List<Track>, Int) -> Unit = remember(playbackController) { { songs, index -> playbackController.playFromQueue(songs, index) } }
    val playPart: (List<Track>, Int, Boolean?, String?, Boolean) -> Unit = remember(playbackController) {
        { songs, start, shuffle, source, isWhole ->
            if (shuffle != null && shuffle != playbackController.state.value.shuffleEnabled) playbackController.toggleShuffle()
            playbackController.playFromQueue(songs, start, source, isWhole)
        }
    }
    val playFrom: (List<Track>, Int, Boolean?, String?) -> Unit = remember(playPart) { { songs, start, shuffle, source -> playPart(songs, start, shuffle, source, true) } }
    val playlistActions = remember(viewModel, playFrom, sync) {
        PlaylistActions(
            play = { playlist, shuffle ->
                playFrom(playlist.songs, 0, shuffle, playlist.id)
                viewModel.playlistPlayed(playlist.id)
            },
            rename = viewModel::renamePlaylist,
            togglePin = viewModel::togglePinPlaylist,
            isShared = { sync.state.value.isShared },
            delete = { id, everywhere ->
                viewModel.deletePlaylist(id, everywhere)
                if (viewModel.pages.collection?.detail?.id == id) viewModel.pages.close()
            },
            toggleSaved = viewModel::toggleSaved,
            pinAll = viewModel::setPinned,
            deleteAll = viewModel::deletePlaylists,
            arrange = viewModel::arrangePlaylists,
        )
    }
    val openItem = remember(viewModel, playQueue) { OpenItem(playQueue, viewModel.pages::openCollection, viewModel.pages::openArtist) }
    val libraryActions = remember(viewModel, playQueue, playFrom, playlistActions, strings) {
        LibraryActions(
            playQueue = playQueue,
            playDownloads = { songs, start, shuffle -> playFrom(songs, start, shuffle, null) },
            openLiked = viewModel.pages::openLiked,
            openPlaylist = viewModel.pages::openPlaylist,
            open = openItem,
            createPlaylist = { viewModel.createPlaylist(it) },
            importMusic = viewModel.accounts::openSources,
            openSearch = { viewModel.selectTab(AppTab.SEARCH) },
            searchOnline = {
                viewModel.selectTab(AppTab.SEARCH)
                viewModel.search.submit(it)
            },
            download = viewModel::downloadTracks,
            showAsGrid = viewModel::setLibraryAsGrid,
            sort = viewModel::setPlaylistSort,
            playlist = playlistActions,
            restore = { viewModel.restorePlaylist(it.id) },
            phone = PhoneActions(
                look = viewModel::lookOnPhone,
                play = { songs, start, shuffle -> playFrom(songs, start, shuffle, PHONE_ALL) },
                open = { viewModel.pages.openPhone(it, folderTitle(it, strings.phone.storage)) },
            ),
            syncButton = { SyncButton(link, sync) },
        )
    }
    val artistActions = remember(viewModel, playbackController, openItem, strings) {
        ArtistActions(
            back = viewModel.pages::close,
            retry = viewModel.pages::retry,
            open = openItem,
            shuffle = { artist ->
                val mix = artist.detail?.shuffle
                val songs = artist.detail?.shelves?.firstOrNull { it.songs.isNotEmpty() }?.songs.orEmpty()
                // YouTube has shuffled its own list already
                if (mix != null) viewModel.pages.startMix(artist, mix, { playFrom(it, 0, null, artist.id) }, noRadio) else if (songs.isNotEmpty()) playFrom(songs, songs.indices.random(), true, artist.id)
            },
            startMix = { artist, mix -> viewModel.pages.startMix(artist, mix, { playFrom(it, 0, null, null) }, noRadio) },
            openShelf = viewModel.pages::openShelf,
            share = { artist -> artist.id?.let { share(ShareLinks.ofArtist(it, artist.name)) } },
            setFollowing = taste::setFollowing,
            setBlocked = taste::setBlocked,
        )
    }
    val queueNext: (List<Track>) -> Unit = remember(playbackController, strings) {
        {
            playbackController.playNext(it)
            viewModel.postToast(strings.willPlayNext)
        }
    }
    val queueLast: (List<Track>) -> Unit = remember(playbackController, strings) {
        {
            playbackController.addToQueue(it)
            viewModel.postToast(strings.addedToQueue)
        }
    }
    val cardActions = remember(viewModel, playFrom, artistActions, queueNext, queueLast) {
        CardActions(
            peek = viewModel.pages::peek,
            play = { card, shuffle ->
                playFrom(card.songs, 0, shuffle, card.id)
                if (card.more != null) viewModel.pages.withAll(card) { playbackController.addLateSongs(it.id, it.songs) }
            },
            playNext = { card -> viewModel.pages.withAll(card) { queueNext(it.songs) } },
            addToQueue = { card -> viewModel.pages.withAll(card) { queueLast(it.songs) } },
            download = { card -> viewModel.pages.withAll(card) { viewModel.downloadTracks(it.songs) } },
            toggleSaved = { card -> viewModel.pages.withAll(card, viewModel::toggleSaved) },
            share = { share(ShareLinks.of(it)) },
            peekArtist = viewModel.pages::artist,
            artist = artistActions,
        )
    }
    val pickActions = remember(viewModel, queueLast) { PickActions(viewModel::likeAll, { toAdd = it }, queueLast, viewModel::downloadTracks) }
    val syncing by sync.state.collectAsState()
    val phone = LocalPhoneMusic.current
    val ownSongs = remember(ui.likedSongs, ui.playlists, ui.offlineSongs, ui.history) {
        ui.likedSongs + ui.playlists.flatMap { it.songs } + ui.offlineSongs.map { it.track } + ui.history.map { it.track }
    }
    // Wherever it was opened from
    // Opened from the results while the search field still has its keyboard, either would come up behind that
    val focus = LocalFocusManager.current
    LaunchedEffect(openPages.lastOrNull()?.key, songMenu) { focus.clearFocus() }
    val openId = (openPages.lastOrNull() as? OpenCollection)?.detail?.id
    LaunchedEffect(openId) { if (openId != null) sync.opened(openId) }
    HoldQuestion(sync)
    SyncNews(sync, isShown = ui.selectedTab == AppTab.LIBRARY, tell = { viewModel.postToast(it) })
    val library = LibraryUi(ui.playlists, ui.likedSongs, ui.history, ui.offlineSongs, ui.homeSections, ui.playlistSort, ui.libraryAsGrid, ui.downloadWifiOnly, syncing.unopened, ui.deletedPlaylists, ui.personal.followed, phone)

    val playerOpen = island.isOpen && playback.currentTrack != null
    // Without a song there is nothing for the player to show, and the next song shouldn't throw it open
    LaunchedEffect(playback.currentTrack == null) { if (playback.currentTrack == null) island.close() }
    ToastTimer(ui.toast, viewModel::dismissToast)
    // Here before everything else, so whatever is open on top is asked first
    BackHandler(enabled = ui.selectedTab != AppTab.HOME) {
        if (ui.selectedTab != AppTab.SEARCH || !viewModel.search.back()) viewModel.selectTab(AppTab.HOME)
    }
    val backdrop = rememberBackdrop()
    Scaffold(
        // A screen reader would otherwise go on reading the page behind the player
        modifier = (if (playerOpen) Modifier.clearAndSetSemantics {} else Modifier)
            // Under the open player nothing of the page can be seen, so it isn't drawn either
            .drawWithContent { if (!island.isFull) drawContent() },
        containerColor = colors.canvas,
    ) { padding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                // Held sideways, the system's buttons and the camera take a strip off the sides
                .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal)),
        ) {
            val hasPage = openPages.isNotEmpty()
            val topInset = padding.calculateTopPadding()
            val pile = remember { PagePile() }
            Box(modifier = Modifier.fillMaxSize().backdropSource(backdrop, colors.canvas)) {
                CompositionLocalProvider(LocalSongRows provides songRows, LocalHeard provides heard) {
                    // Stays where it was scrolled to while a playlist lies over it
                    Box(
                        modifier = (if (hasPage) Modifier.clearAndSetSemantics {} else Modifier)
                            .fillMaxSize()
                            .drawWithContent { if (!pile.covers()) drawContent() },
                    ) {
                        TabPages(ui.selectedTab, isCovered = { pile.covers() }) { tab ->
                            // Home's banner runs up behind the clock, the other pages start under it
                            Box(modifier = Modifier.fillMaxSize().padding(top = if (tab == AppTab.HOME) 0.dp else topInset)) {
                                when (tab) {
                                    AppTab.HOME -> HomeScreen(
                                        state = ui,
                                        listening = remember(playback.currentTrack, playback.isPlaying, island.isShown, hasPage) {
                                            Listening(playback.currentTrack, playback.isPlaying, isCovered = island.isShown || hasPage)
                                        },
                                        topInset = topInset,
                                        actions = remember(viewModel, playbackController) {
                                            HomeActions(
                                                playQueue = { songs, at -> playbackController.playFromQueue(songs, at) },
                                                togglePlay = playbackController::togglePlayPause,
                                                openLiked = viewModel.pages::openLiked,
                                                openUserPlaylist = viewModel.pages::openPlaylist,
                                                openPlaylistMenu = { playlistMenu = it },
                                                open = openItem,
                                                refresh = viewModel::refreshAll,
                                            )
                                        },
                                    )
                                    AppTab.SEARCH -> SearchScreen(viewModel.search, openItem)
                                    AppTab.LIBRARY -> LibraryScreen(library, libraryActions, isCovered = island.isOpen || hasPage)
                                    AppTab.SETTINGS -> SettingsScreen(
                                        state = ui,
                                        sound = labSound,
                                        isCovered = island.isOpen || hasPage,
                                        actions = SettingsActions(
                                            setHighQuality = viewModel::setHighQualityAudio,
                                            profile = remember(viewModel, playbackController) {
                                                ProfileActions(viewModel::setProfileName, viewModel::setProfilePhoto, viewModel::listens) { songs, at ->
                                                    playbackController.playFromQueue(songs, at)
                                                }
                                            },
                                            setPlayback = viewModel::setPlaybackPrefs,
                                            tune = taste::tune,
                                            openLab = {
                                                labTool = it
                                                showLab = true
                                            },
                                            openTuning = { tunedSong = it },
                                            setLyrics = viewModel::setLyricsPrefs,
                                            lyricSources = { viewModel.lyricsSources() - LyricsLoader.SOURCE_CUSTOM },
                                            openLyricsOptions = { lyricsOptions = it },
                                            setGlass = viewModel::setGlass,
                                            setSuggestions = viewModel::setSuggestions,
                                            setBannerTurns = viewModel::setBannerTurns,
                                            openHidden = { showHidden = true },
                                            setLanguage = viewModel::setLanguage,
                                            setCoverAccent = { viewModel.setCoverAccentEnabled(it, playback.currentTrack) },
                                            setOwnMusicOnly = viewModel::setHomeZenMode,
                                            setReduceMotion = viewModel::setReduceMotion,
                                            setIpFamily = { viewModel.setIpFamily(it, notify = true) },
                                            resetSession = viewModel::resetYouTubeSession,
                                            setWifiOnly = viewModel::setDownloadWifiOnly,
                                            setSmartDownloads = viewModel::setSmartDownloads,
                                            clearSmartDownloads = viewModel::clearSmartDownloads,
                                            updateSmartDownloads = viewModel::updateSmartDownloads,
                                            setIncludeBeta = viewModel::setIncludeBetaUpdates,
                                            checkForUpdates = { viewModel.checkForUpdates(userInitiated = true) },
                                            openUpdate = viewModel::reopenUpdateDialog,
                                            openLogs = { showDiagnostics = true },
                                            link = link,
                                            sync = sync,
                                            setAutoSync = { isOn ->
                                                viewModel.setAutoSync(isOn)
                                                if (isOn) autoSync.libraryChanged() else autoSync.stop()
                                            },
                                            setShareAccounts = { isOn ->
                                                viewModel.setShareAccounts(isOn)
                                                if (isOn) sync.sync()
                                            },
                                            openLiked = viewModel.pages::openLiked,
                                            openPlaylist = viewModel.pages::openPlaylist,
                                            openGuide = viewModel::goInGuide,
                                            accounts = viewModel.accounts,
                                            importLink = viewModel::showImportLink,
                                        ),
                                    )
                                }
                            }
                        }
                    }
                    PagesHost(openPages, pile, on = ui.selectedTab) { page, isTop ->
                        val isCovered = island.isOpen || !isTop
                        when (page) {
                            is OpenArtist -> ArtistScreen(page, ownSongs, isCovered, topInset, artistActions)
                            is OpenShelf -> ShelfScreen(page, isCovered, topInset, artistActions)
                            is OpenCollection -> Box(modifier = Modifier.fillMaxSize().background(colors.canvas).padding(top = topInset)) {
                                val detail = page.detail
                                CollectionDetailScreen(
                                    detail = detail,
                                    isLoading = page.isLoading,
                                    isLoadingMore = page.isLoadingMore,
                                    error = page.error,
                                    isCovered = isCovered,
                                    isSaved = ui.playlists.any { it.id == detail.id && it.saved != null },
                                    actions = CollectionActions(
                                        back = viewModel.pages::close,
                                        retry = { viewModel.pages.retry(page) },
                                        retryMore = viewModel.pages::retryRest,
                                        play = { songs, start, shuffle ->
                                            // A filtered or sorted list is the user's own pick, later songs don't belong in it
                                            playPart(songs, start, shuffle, detail.id, songs == detail.songs)
                                            if (ui.playlists.any { it.id == detail.id }) viewModel.playlistPlayed(detail.id)
                                        },
                                        playlist = playlistActions,
                                        removeSongs = { songs -> viewModel.removeTracksFromPlaylist(detail.id, songs.map { it.id }) },
                                        download = viewModel::downloadTracks,
                                        openSearch = {
                                            viewModel.pages.closeAll()
                                            viewModel.selectTab(AppTab.SEARCH)
                                        },
                                        moveSong = { from, to -> viewModel.moveTrackInPlaylist(detail.id, from, to) },
                                        playNext = queueNext,
                                        addToQueue = queueLast,
                                        openArtist = viewModel.pages::openArtist,
                                        share = { share(ShareLinks.of(it)) },
                                    ),
                                )
                            }
                        }
                    }
                }
            }

            // Songs melt away under the dock instead of showing again between it and the system's buttons
            Box(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .navigationBarsPadding()
                    .height(DOCK_FADE),
            ) {
                Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0f to colors.canvas.copy(alpha = 0f), 0.75f to colors.canvas)))
            }
            Box(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .background(colors.canvas)
                    .navigationBarsPadding(),
            )

            Box(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .navigationBarsPadding()
                    .padding(start = 12.dp, end = 12.dp, bottom = 10.dp),
            ) {
                FloatingDock(
                    island = island,
                    backdrop = backdrop,
                    selectedTab = ui.selectedTab,
                    playback = playback,
                    isLiked = playback.currentTrack?.id in ui.likedIds,
                    toast = ui.toast.takeIf { !playerOpen },
                    actions = remember(viewModel, playbackController) {
                        DockActions(
                            selectTab = { tab ->
                                // Also when it is the tab already open, which goes back to its first page
                                viewModel.pages.closeAll()
                                viewModel.selectTab(tab)
                            },
                            togglePlayPause = playbackController::togglePlayPause,
                            next = playbackController::skipNext,
                            seek = playbackController::seekTo,
                            toggleLike = viewModel::toggleLike,
                            dismissToast = viewModel::dismissToast,
                        )
                    },
                    pickActions = pickActions,
                )
            }
        }
    }

    val playing = playback.currentTrack
    val isLyricsSong = playing != null && ui.lyricsTrackId == playing.id
    val lyricsUi = remember(ui.lyrics, isLyricsSong, ui.isLoadingLyrics, ui.lyricsPreferredProvider, ui.lyricsPrefs) {
        LyricsUi(
            lyrics = ui.lyrics.takeIf { isLyricsSong },
            // Not asked for yet isn't the same as there being none
            isLoading = ui.isLoadingLyrics || !isLyricsSong,
            sources = viewModel.lyricsSources(),
            preferredSource = ui.lyricsPreferredProvider.takeIf { isLyricsSong },
            prefs = ui.lyricsPrefs,
        )
    }
    val lyricsActions = remember(viewModel, strings) {
        LyricsActions(
            load = { viewModel.loadLyricsFor(it) },
            openOptions = { lyricsOptions = it },
            selectSource = viewModel::selectLyricsProvider,
            importUrl = viewModel::importLyricsFromUrl,
            saveCustom = viewModel::saveCustomLyrics,
            adjustOffset = viewModel::adjustLyricsOffset,
            clearCustom = viewModel::clearCustomLyrics,
            importFailed = { viewModel.postToast(strings.lyricsImportFailed, tone = ToastTone.ERROR) },
        )
    }
    LyricsOptions(lyricsOptions, lyricsUi, lyricsActions, onClose = { lyricsOptions = null })
    if (playing != null) Island(island, DOCK_CORNER, BAR_COVER_CORNER, cover = { side -> FlyingCover(playing, side, island, ui.playbackPrefs.look) }) {
        val calm = NatkiTheme.reduceMotion
        // While the player is folded away nothing in it has to follow the song or spin
        val asleep = remember(playing.id, island.isShown) { playback.copy(isBuffering = false, isResolving = false) }
        val seen = if (island.isShown) playback else asleep
        val (videoUse, coverUse) = ui.playbackPrefs.video to ui.playbackPrefs.movingCover
        val video = remember(playbackController, videoUse, coverUse) {
            VideoSource(videoUse, coverUse, playbackController::findVideo, playbackController::findMovingCover, playbackController::forgetVideo, playbackController::placeNow)
        }
        val underToast = rememberBackdrop()
        val beat = rememberBeat(playbackController.beat, isOn = ui.playbackPrefs.beat && island.isFull && playback.isPlaying)
        CompositionLocalProvider(LocalPlayerLook provides ui.playbackPrefs.look, LocalBeat provides beat, LocalSongSpeed provides playback.speed) {
            Box(Modifier.fillMaxSize().backdropSource(underToast, colors.canvas) { ui.toast != null }) {
                NowPlayingScreen(
                    island = island,
                    playback = seen,
                    isLiked = playing.id in ui.likedIds,
                    lyrics = lyricsUi,
                    actions = remember(playbackController, viewModel, island, video) {
                        PlayerActions(
                            close = island::close,
                            togglePlayPause = playbackController::togglePlayPause,
                            seek = playbackController::seekTo,
                            previous = playbackController::skipPrevious,
                            next = playbackController::skipNext,
                            cycleRepeat = playbackController::cycleRepeatMode,
                            toggleShuffle = playbackController::toggleShuffle,
                            hurry = playbackController::hurry,
                            jumpTo = playbackController::jumpToQueueIndex,
                            moveInQueue = playbackController::moveQueueItem,
                            removeFromQueue = playbackController::removeFromQueue,
                            clearUpcoming = playbackController::clearUpcomingQueue,
                            saveQueue = viewModel::saveQueueAsPlaylist,
                            openSleepTimer = { showSleepTimer = true },
                            openFocus = { showFocusMode = true },
                            video = video,
                            toggleLike = viewModel::toggleLike,
                            learn = viewModel::learn,
                            openMenu = { song, openQueue -> songMenu = SongMenu(song, fromPlayer = true, openQueue = openQueue) },
                            openArtist = goToArtist,
                        )
                    },
                    lyricsActions = lyricsActions,
                    hint = ui.playerHint,
                )
            }
        }
        Box(Modifier.fillMaxSize()) {
            // At the top, below it would lie over the play button
            AnimatedVisibility(
                visible = ui.toast != null && island.isShown,
                enter = if (calm) EnterTransition.None else fadeIn() + scaleIn(NatkiMotion.makeRoom(), 0.7f, TransformOrigin(0.5f, 0f)),
                exit = if (calm) ExitTransition.None else fadeOut() + scaleOut(NatkiMotion.giveBackRoom(), 0.7f, TransformOrigin(0.5f, 0f)),
                modifier = Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(start = 12.dp, end = 12.dp, top = 6.dp),
            ) {
                GlassSurface(cornerRadius = DOCK_CORNER, backdrop = underToast) { NatkiToastHost(toast = ui.toast, onDismiss = viewModel::dismissToast) }
            }
        }
    }

    if (showDiagnostics) {
        DiagnosticsSheet(
            onDismiss = { showDiagnostics = false },
            onFeedback = { msg -> viewModel.postToast(msg) },
        )
    }

    if (showSleepTimer) {
        SleepTimerSheet(
            activeOption = playback.sleepTimerOption,
            remainingMs = playback.sleepRemainingMs,
            onSelect = { opt ->
                playbackController.setSleepTimer(opt)
                val label = when (opt) {
                    SleepTimerOption.OFF -> null
                    SleepTimerOption.MIN_15 -> strings.sleep15Min
                    SleepTimerOption.MIN_30 -> strings.sleep30Min
                    SleepTimerOption.MIN_45 -> strings.sleep45Min
                    SleepTimerOption.MIN_60 -> strings.sleep60Min
                    SleepTimerOption.END_OF_TRACK -> strings.sleepEndOfTrack
                }
                viewModel.postToast(if (label != null) strings.sleepTimerSet(label) else strings.sleepTimerCleared)
            },
            onDismiss = { showSleepTimer = false },
        )
    }

    if (showFocusMode) {
        FocusModeSheet(
            timer = playback.focusTimer,
            onDismiss = { showFocusMode = false },
            onSelectPreset = playbackController::setFocusPreset,
            onToggleTimer = playbackController::toggleFocusTimer,
            onResetTimer = playbackController::resetFocusTimer,
            onAutoPauseChange = playbackController::setFocusAutoPause,
        )
    }

    if (ui.importLink.visible) {
        val accounts by viewModel.accounts.state.collectAsState()
        ImportLinkDialog(
            ui = ui.importLink,
            onLinkChange = viewModel::setImportLink,
            onStart = viewModel::startImport,
            onStop = viewModel::stopImport,
            onClose = viewModel::closeImportLink,
            onOpenPlaylist = viewModel::openImportedPlaylist,
            onCheck = {
                viewModel.closeImportLink()
                viewModel.accounts.openCheck()
            }.takeIf { accounts.toCheck.isNotEmpty() },
        )
    }

    songMenu?.let { menu ->
        SongMenuSheet(menu, isLiked = menu.track.id in ui.likedIds, playback, songActions, onDismiss = { songMenu = null })
    }

    artistChoice?.let { track ->
        ArtistChoice(
            track = track,
            credits = viewModel.pages::creditsOf,
            onPick = { name ->
                island.close()
                viewModel.pages.openArtistOf(track, name)
            },
            onDismiss = { artistChoice = null },
        )
    }

    songInfo?.let { track ->
        val file = phone.find(track.id)
        val onPhone = ui.offlineSongs.firstOrNull { it.track.id == track.id && it.status == OfflineStatus.READY }
        val isPlaying = playback.currentTrack?.id == track.id && playback.formatLabel.isNotBlank()
        SongInfoSheet(
            track = track,
            sound = when {
                file != null -> SongSound(file.sound, file.bytes)
                onPhone != null -> SongSound(onPhone.formatLabel, onPhone.bytes)
                isPlaying -> SongSound(playback.formatLabel, null)
                else -> null
            },
            actions = remember(viewModel) {
                SongInfoActions(
                    find = viewModel::songInfo,
                    openArtist = { artist ->
                        island.close()
                        artist.id?.let { viewModel.pages.openArtist(it, artist.name, artist.photo) }
                    },
                    openAlbum = { album, cover ->
                        island.close()
                        album.id?.let { viewModel.pages.openCollection(it, CollectionKind.YT_ALBUM, album.name, cover) }
                    },
                    openLink = { if (!context.openLink(it)) viewModel.postToast(strings.people.noBrowser, tone = ToastTone.ERROR) },
                )
            },
            onDismiss = { songInfo = null },
        )
    }

    toAdd?.let { songs ->
        PlaylistPickerSheet(
            playlists = ui.playlists,
            onPick = { viewModel.addTracksToPlaylist(it.id, songs) },
            onNew = { toNewPlaylist = songs },
            onDismiss = { toAdd = null },
        )
    }

    toNewPlaylist?.let { songs ->
        NameDialog(strings.newPlaylist, "", strings.create, { viewModel.createPlaylist(it, songs) }) { toNewPlaylist = null }
    }

    cardMenu?.let { card -> CardMenu(card, isSaved = card is HomeItem.Collection && ui.playlists.any { it.id == card.id && it.saved != null }, cardActions) { cardMenu = null } }
    playlistMenu?.let { PlaylistMenu(it, playlistActions) { playlistMenu = null } }
    sharedSong?.let { song -> ShareSheet(song, { viewModel.postToast(it, tone = ToastTone.ERROR) }) { sharedSong = null } }
    tunedSong?.let { song -> TuningSheet(song, labSound, { taste.tune(song, it) }) { tunedSong = null } }
    if (showLab) {
        LabSheet(
            start = labTool,
            lab = Lab(ui.playbackPrefs, labSound, ui.personal.tuning(labSound.song?.id.orEmpty()), viewModel::setPlaybackPrefs, taste::tune),
            openTuning = { tunedSong = playing },
            onDismiss = { showLab = false },
        )
    }
    versionsOf?.let { song ->
        VersionsSheet(song, taste::versions, use = { taste.useVersion(song, it) { playbackController.versionChanged(song.id) } }) { versionsOf = null }
    }
    editedSong?.let { song ->
        EditSongDialog(song, save = { title, artist, picture -> taste.rename(song, title, artist, picture) }, reset = { taste.resetNames(song) }) { editedSong = null }
    }
    lessOf?.let { song -> SuggestLessSheet(song, taste::setUnwanted, taste::setBlocked) { lessOf = null } }
    if (showHidden) HiddenSheet(taste::setUnwanted, taste::setBlocked) { showHidden = false }

    val available = ui.update.availableUpdate
    if (available != null && ui.update.dismissedTag != available.tagName) {
        UpdateDialog(available, ui.update, viewModel)
    }
}

/**
 * The pages of the dock. The new one comes from the side the droplet moves to, and each is found again as it was left. One
 * that [isCovered] goes at once, it would only shine through what fades away over it.
 */
@Composable
private fun TabPages(selected: AppTab, isCovered: () -> Boolean, page: @Composable (AppTab) -> Unit) {
    Swap(
        state = selected,
        keeps = { true },
        comes = {
            val side = if ((targetState as AppTab).ordinal > (initialState as AppTab).ordinal) 1 else -1
            slideInHorizontally(NatkiMotion.close()) { side * it / 10 }
        },
        leaves = { if (isCovered()) fadeOut(snap()) else NatkiMotion.textOut() },
    ) { tab -> Box(Modifier.fillMaxSize()) { page(tab) } }
}

@Composable
private fun UpdateDialog(available: AvailableUpdate, update: UpdateUiState, viewModel: NatkiViewModel) {
    val context = LocalContext.current
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val readyApk = update.downloadedApk
    NatkiDialog(
        title = strings.updateAvailable(available.tagName),
        onDismiss = { if (!update.isDownloading) viewModel.dismissUpdateDialog() },
        confirm = when {
            update.isDownloading -> strings.downloadingLabel
            readyApk != null -> strings.install
            else -> strings.updateNow
        },
        onConfirm = {
            if (readyApk == null) {
                viewModel.downloadUpdate()
            } else if (ApkInstaller.install(context, readyApk) == InstallLaunchResult.NeedsUnknownSourcesPermission) {
                viewModel.postToast(strings.unknownSourcesHint, tone = ToastTone.WARN)
            }
        },
        confirmEnabled = !update.isDownloading,
        dismiss = strings.later,
    ) {
        val size = formatBytesMb(available.apkSizeBytes)
        Text(listOf(available.apkName, size).filter { it.isNotBlank() }.joinToString(" · "), style = NatkiTypography.mono(11.5f, colors.textSecondary))
        if (available.notes.isNotBlank()) Text(available.notes, color = colors.textPrimary, fontSize = 14.sp, lineHeight = 20.sp)
        if (update.isDownloading) {
            LinearProgressIndicator(
                progress = { update.downloadProgress },
                modifier = Modifier.fillMaxWidth(),
                color = colors.accent,
                trackColor = colors.surfaceHover,
            )
            Text(strings.downloadingProgress((update.downloadProgress * 100).toInt()), style = NatkiTypography.mono(11.5f, colors.textSecondary))
        }
        update.error?.let { Text(it, color = colors.errorText, fontSize = 13.sp) }
    }
}

private val DOCK_FADE = 96.dp
