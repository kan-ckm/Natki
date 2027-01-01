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
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.core.IpFamilyMode
import app.natki.mobile.core.StreamErrorKindUi
import app.natki.mobile.core.PlayerLook
import app.natki.mobile.core.Track
import app.natki.mobile.core.lyrics.LyricsLoader
import app.natki.mobile.core.link.AutoSync
import app.natki.mobile.core.link.ComputerLink
import app.natki.mobile.core.link.LibrarySync
import app.natki.mobile.core.offline.OfflineStatus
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
import app.natki.mobile.ui.components.UnfoldingPage
import app.natki.mobile.ui.components.backdropSource
import app.natki.mobile.ui.components.rememberBackdrop
import app.natki.mobile.ui.components.rememberIslandState
import app.natki.mobile.ui.components.rememberUnfoldState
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
        CompositionLocalProvider(LocalOfflineUi provides offlineUi, LocalSongClock provides clock, LocalOverlays provides overlays) {
            // A screen reader stays with what lies on top
            val app = Modifier.fillMaxSize().backdropSource(behind, NatkiTheme.colors.canvas) { !overlays.isEmpty }
            Box(modifier = if (overlays.isBusy) app.clearAndSetSemantics {} else app) {
                val covering = rememberGuideCover(ui.guide)
                // Under the guide the app gets ready, and nobody sees or reaches it yet
                val under = if (ui.guide != null) Modifier.clearAndSetSemantics {} else Modifier
                Box(under.drawWithContent { if (!covering.isWhole) drawContent() }) {
                    NatkiAppContent(ui, playback, viewModel, playbackController, link, sync, autoSync)
                }
                GuideScreen(covering, ui, rememberGuideActions(viewModel, link, sync))
            }
            OverlayHost(overlays)
            NotificationAsk(isWanted = ui.importLink.state.isRunning || ui.offlineSongs.any { it.status == OfflineStatus.QUEUED || it.status == OfflineStatus.DOWNLOADING })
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
        importLink = viewModel::showImportLink,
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

    val island = rememberIslandState()
    var showSleepTimer by remember { mutableStateOf(false) }
    var showFocusMode by remember { mutableStateOf(false) }
    var showDiagnostics by remember { mutableStateOf(false) }
    var songMenu by remember { mutableStateOf<SongMenu?>(null) }
    var lyricsOptions by remember { mutableStateOf<Track?>(null) }
    var playlistPickerTrack by remember { mutableStateOf<Track?>(null) }
    var newPlaylistTrack by remember { mutableStateOf<Track?>(null) }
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

    LaunchedEffect(ui.openCollection?.songs) {
        ui.openCollection?.let { playbackController.addLateSongs(it.id, it.songs) }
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

    LaunchedEffect(playback.currentTrack?.id, ui.coverAccentEnabled) {
        viewModel.updateCoverPaletteFor(playback.currentTrack)
    }

    LaunchedEffect(playback.playsSaved) { if (playback.playsSaved > 0) viewModel.refreshLibrary() }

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
            addToPlaylist = { playlistPickerTrack = it },
            openSleepTimer = { showSleepTimer = true },
            openFocus = { showFocusMode = true },
            openLyricsOptions = { lyricsOptions = it },
        )
    }
    val songRows = remember(playback.currentTrack?.id, ui.likedIds) {
        SongRowsUi(playback.currentTrack?.id, ui.likedIds, openMenu = { songMenu = it })
    }
    // Made once: a page that gets new ones with every toast is composed all over with every toast
    val playQueue: (List<Track>, Int) -> Unit = remember(playbackController) { { songs, index -> playbackController.playFromQueue(songs, index) } }
    val playFrom: (List<Track>, Int, Boolean, String?) -> Unit = remember(playbackController) {
        { songs, start, shuffle, source ->
            if (shuffle != playbackController.state.value.shuffleEnabled) playbackController.toggleShuffle()
            playbackController.playFromQueue(songs, start, source)
        }
    }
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
                if (viewModel.state.value.openCollection?.id == id) viewModel.closeCollection()
            },
            toggleSaved = viewModel::toggleSaved,
            pinAll = viewModel::setPinned,
            deleteAll = viewModel::deletePlaylists,
            arrange = viewModel::arrangePlaylists,
        )
    }
    val libraryActions = remember(viewModel, playQueue, playFrom, playlistActions) {
        LibraryActions(
            playQueue = playQueue,
            playDownloads = { songs, start, shuffle -> playFrom(songs, start, shuffle, null) },
            openLiked = viewModel::openLikedCollection,
            openPlaylist = viewModel::openUserPlaylist,
            openCollection = viewModel::openCollection,
            createPlaylist = { viewModel.createPlaylist(it) },
            importLink = { viewModel.showImportLink() },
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
            syncButton = { SyncButton(link, sync) },
        )
    }
    val syncing by sync.state.collectAsState()
    // Wherever it was opened from
    LaunchedEffect(ui.openCollection?.id) { ui.openCollection?.let { sync.opened(it.id) } }
    HoldQuestion(sync)
    SyncNews(sync, isShown = ui.selectedTab == AppTab.LIBRARY, tell = { viewModel.postToast(it) })
    val library = LibraryUi(ui.playlists, ui.likedSongs, ui.history, ui.offlineSongs, ui.homeSections, ui.playlistSort, ui.libraryAsGrid, ui.downloadWifiOnly, syncing.unopened, ui.deletedPlaylists)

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
            val openCol = ui.openCollection
            val topInset = padding.calculateTopPadding()
            val openPage = rememberUnfoldState(isOpen = openCol != null)
            Box(modifier = Modifier.fillMaxSize().backdropSource(backdrop, colors.canvas)) {
                CompositionLocalProvider(LocalSongRows provides songRows) {
                    // Stays where it was scrolled to while a playlist lies over it
                    Box(
                        modifier = (if (openCol != null) Modifier.clearAndSetSemantics {} else Modifier)
                            .fillMaxSize()
                            .drawWithContent { if (!openPage.isFull) drawContent() },
                    ) {
                        TabPages(ui.selectedTab, isCovered = { openPage.isFull }) { tab ->
                            // Home's banner runs up behind the clock, the other pages start under it
                            Box(modifier = Modifier.fillMaxSize().padding(top = if (tab == AppTab.HOME) 0.dp else topInset)) {
                                when (tab) {
                                    AppTab.HOME -> HomeScreen(
                                        state = ui,
                                        listening = remember(playback.currentTrack, playback.isPlaying, island.isShown, openCol == null) {
                                            Listening(playback.currentTrack, playback.isPlaying, isCovered = island.isShown || openCol != null)
                                        },
                                        topInset = topInset,
                                        actions = remember(viewModel, playbackController) {
                                            HomeActions(
                                                playQueue = { songs, at -> playbackController.playFromQueue(songs, at) },
                                                togglePlay = playbackController::togglePlayPause,
                                                openLiked = viewModel::openLikedCollection,
                                                openUserPlaylist = viewModel::openUserPlaylist,
                                                openCollection = viewModel::openCollection,
                                                refresh = viewModel::refreshAll,
                                            )
                                        },
                                    )
                                    AppTab.SEARCH -> SearchScreen(viewModel.search, playQueue, viewModel::openCollection)
                                    AppTab.LIBRARY -> LibraryScreen(library, libraryActions, isCovered = island.isOpen || openCol != null)
                                    AppTab.SETTINGS -> SettingsScreen(
                                        state = ui,
                                        playing = playback.currentTrack,
                                        isCovered = island.isOpen || openCol != null,
                                        actions = SettingsActions(
                                            setHighQuality = viewModel::setHighQualityAudio,
                                            profile = remember(viewModel, playbackController) {
                                                ProfileActions(viewModel::setProfileName, viewModel::setProfilePhoto, viewModel::listens) { songs, at ->
                                                    playbackController.playFromQueue(songs, at)
                                                }
                                            },
                                            setPlayback = viewModel::setPlaybackPrefs,
                                            setLyrics = viewModel::setLyricsPrefs,
                                            lyricSources = { viewModel.lyricsSources() - LyricsLoader.SOURCE_CUSTOM },
                                            openLyricsOptions = { lyricsOptions = it },
                                            setGlass = viewModel::setGlass,
                                            setSuggestions = viewModel::setSuggestions,
                                            setBannerTurns = viewModel::setBannerTurns,
                                            setLanguage = viewModel::setLanguage,
                                            setCoverAccent = { viewModel.setCoverAccentEnabled(it, playback.currentTrack) },
                                            setOwnMusicOnly = viewModel::setHomeZenMode,
                                            setReduceMotion = viewModel::setReduceMotion,
                                            setIpFamily = { viewModel.setIpFamily(it, notify = true) },
                                            resetSession = viewModel::resetYouTubeSession,
                                            setWifiOnly = viewModel::setDownloadWifiOnly,
                                            setSmartDownloads = viewModel::setSmartDownloads,
                                            clearSmartDownloads = viewModel::clearSmartDownloads,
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
                                            openLiked = viewModel::openLikedCollection,
                                            openPlaylist = viewModel::openUserPlaylist,
                                            openGuide = viewModel::goInGuide,
                                            importLink = viewModel::showImportLink,
                                        ),
                                    )
                                }
                            }
                        }
                    }
                    UnfoldingPage(openCol, openPage, on = ui.selectedTab, cover = { CollectionCover(it, headerCoverSize()) }) { openCol ->
                        Box(modifier = Modifier.fillMaxSize().background(colors.canvas).padding(top = topInset)) {
                            CollectionDetailScreen(
                                detail = openCol,
                                isLoading = ui.isLoadingCollection,
                                isLoadingMore = ui.isLoadingMoreSongs,
                                error = ui.collectionError,
                                isCovered = island.isOpen,
                                isSaved = ui.playlists.any { it.id == openCol.id && it.saved != null },
                                actions = CollectionActions(
                                    back = viewModel::closeCollection,
                                    retry = { viewModel.openCollection(openCol.id, openCol.kind, openCol.title, openCol.thumbnail) },
                                    retryMore = viewModel::retryRemainingSongs,
                                    play = { songs, start, shuffle ->
                                        // A filtered or sorted list is the user's own pick, later songs don't belong in it
                                        playFrom(songs, start, shuffle, openCol.id.takeIf { songs == openCol.songs })
                                        if (ui.playlists.any { it.id == openCol.id }) viewModel.playlistPlayed(openCol.id)
                                    },
                                    playlist = playlistActions,
                                    removeSongs = { songs -> viewModel.removeTracksFromPlaylist(openCol.id, songs.map { it.id }) },
                                    download = viewModel::downloadTracks,
                                    openSearch = {
                                        viewModel.closeCollection()
                                        viewModel.selectTab(AppTab.SEARCH)
                                    },
                                    moveSong = { from, to -> viewModel.moveTrackInPlaylist(openCol.id, from, to) },
                                ),
                            )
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
                                if (viewModel.state.value.openCollection != null) viewModel.closeCollection()
                                viewModel.selectTab(tab)
                            },
                            togglePlayPause = playbackController::togglePlayPause,
                            next = playbackController::skipNext,
                            seek = playbackController::seekTo,
                            toggleLike = viewModel::toggleLike,
                            dismissToast = viewModel::dismissToast,
                        )
                    },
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
        val beat = rememberBeat(playbackController.beat, isOn = ui.playbackPrefs.beat && island.isFull && playback.isPlaying)
        CompositionLocalProvider(LocalPlayerLook provides ui.playbackPrefs.look, LocalBeat provides beat) {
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
                    )
                },
                lyricsActions = lyricsActions,
                hint = ui.playerHint,
            )
        }
        Box(Modifier.fillMaxSize()) {
            // At the top, below it would lie over the play button
            AnimatedVisibility(
                visible = ui.toast != null && island.isShown,
                enter = if (calm) EnterTransition.None else fadeIn() + scaleIn(NatkiMotion.makeRoom(), 0.7f, TransformOrigin(0.5f, 0f)),
                exit = if (calm) ExitTransition.None else fadeOut() + scaleOut(NatkiMotion.giveBackRoom(), 0.7f, TransformOrigin(0.5f, 0f)),
                modifier = Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(start = 12.dp, end = 12.dp, top = 6.dp),
            ) {
                GlassSurface(cornerRadius = DOCK_CORNER) { NatkiToastHost(toast = ui.toast, onDismiss = viewModel::dismissToast) }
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
        ImportLinkDialog(
            ui = ui.importLink,
            onLinkChange = viewModel::setImportLink,
            onStart = viewModel::startImport,
            onStop = viewModel::stopImport,
            onClose = viewModel::closeImportLink,
            onOpenPlaylist = viewModel::openImportedPlaylist,
        )
    }

    songMenu?.let { menu ->
        SongMenuSheet(menu, isLiked = menu.track.id in ui.likedIds, playback, songActions, onDismiss = { songMenu = null })
    }

    playlistPickerTrack?.let { track ->
        PlaylistPickerSheet(
            playlists = ui.playlists,
            onPick = { viewModel.addTrackToPlaylist(it.id, track) },
            onNew = { newPlaylistTrack = track },
            onDismiss = { playlistPickerTrack = null },
        )
    }

    newPlaylistTrack?.let { track ->
        NameDialog(strings.newPlaylist, "", strings.create, { viewModel.createPlaylist(it, track) }) { newPlaylistTrack = null }
    }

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
