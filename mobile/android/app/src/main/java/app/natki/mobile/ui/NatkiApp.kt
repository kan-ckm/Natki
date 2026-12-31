package app.natki.mobile.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.outlined.Home
import androidx.compose.material.icons.outlined.LibraryMusic
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.SkipNext
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.core.IpFamilyMode
import app.natki.mobile.core.StreamErrorKindUi
import app.natki.mobile.core.Track
import app.natki.mobile.i18n.stringsFor
import app.natki.mobile.playback.PlaybackController
import app.natki.mobile.playback.PlaybackUiState
import app.natki.mobile.playback.SleepTimerOption
import app.natki.mobile.ui.components.Backdrop
import app.natki.mobile.ui.components.DropletStyle
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.NatkiToastHost
import app.natki.mobile.ui.components.ToastTone
import app.natki.mobile.ui.components.backdropSource
import app.natki.mobile.ui.components.rememberBackdrop
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.update.ApkInstaller
import app.natki.mobile.update.InstallLaunchResult
import app.natki.mobile.update.formatBytesMb

@Composable
fun NatkiApp(
    viewModel: NatkiViewModel,
    playbackController: PlaybackController,
) {
    val ui by viewModel.state.collectAsState()
    val playback by playbackController.state.collectAsState()

    NatkiTheme(
        coverPalette = if (ui.coverAccentEnabled) ui.currentCoverPalette else null,
        reduceMotion = ui.reduceMotion,
        language = ui.language,
    ) {
        val offlineActions = remember(viewModel) {
            OfflineActions(
                onDownload = viewModel::downloadTracks,
                onRemove = viewModel::removeDownload,
                onKeep = viewModel::keepDownload,
            )
        }
        val offlineUi = remember(ui.offlineSongs, ui.downloadProgress) {
            OfflineUi(ui.offlineSongs.associateBy { it.track.id }, ui.downloadProgress, offlineActions)
        }
        CompositionLocalProvider(LocalOfflineUi provides offlineUi) {
            NatkiAppContent(
                ui = ui,
                playback = playback,
                viewModel = viewModel,
                playbackController = playbackController,
            )
        }
    }
}

@Composable
private fun NatkiAppContent(
    ui: NatkiUiState,
    playback: PlaybackUiState,
    viewModel: NatkiViewModel,
    playbackController: PlaybackController,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val context = LocalContext.current
    val haptics = LocalHapticFeedback.current

    var showNowPlaying by remember { mutableStateOf(false) }
    var showSleepTimer by remember { mutableStateOf(false) }
    var showFocusMode by remember { mutableStateOf(false) }
    var showDiagnostics by remember { mutableStateOf(false) }
    var playlistPickerTrack by remember { mutableStateOf<Track?>(null) }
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

    LaunchedEffect(playback.currentTrack?.id, ui.coverAccentEnabled) {
        viewModel.updateCoverPaletteFor(playback.currentTrack)
        if (playback.currentTrack != null) {
            viewModel.refreshLibrary()
        }
    }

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

    val onPlayNext: (Track) -> Unit = { track ->
        playbackController.playNext(track)
        viewModel.postToast(strings.willPlayNext)
    }
    val onAddToQueue: (Track) -> Unit = { track ->
        playbackController.addToQueue(track)
        viewModel.postToast(strings.addedToQueue)
    }

    val playerOpen = showNowPlaying && playback.currentTrack != null
    val backdrop = rememberBackdrop()
    Scaffold(
        // A screen reader would otherwise go on reading the page behind the player
        modifier = if (playerOpen) Modifier.clearAndSetSemantics {} else Modifier,
        containerColor = colors.canvas,
    ) { padding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(top = padding.calculateTopPadding()),
        ) {
            val currentTrackId = playback.currentTrack?.id
            val openCol = ui.openCollection
            Box(modifier = Modifier.fillMaxSize().backdropSource(backdrop, colors.canvas)) {
                if (openCol != null) {
                    CollectionDetailScreen(
                        detail = openCol,
                        isLoading = ui.isLoadingCollection,
                        isLoadingMore = ui.isLoadingMoreSongs,
                        error = ui.collectionError,
                        currentTrackId = currentTrackId,
                        likedIds = ui.likedIds,
                        onBack = viewModel::closeCollection,
                        onRetry = {
                            viewModel.openCollection(openCol.id, openCol.kind, openCol.title, openCol.thumbnail)
                        },
                        onRetryMore = viewModel::retryRemainingSongs,
                        onPlayQueue = { songs, startIdx, shuffle ->
                            if (shuffle && !playback.shuffleEnabled) {
                                playbackController.toggleShuffle()
                            } else if (!shuffle && playback.shuffleEnabled) {
                                playbackController.toggleShuffle()
                            }
                            // A filtered or sorted list is the user's own pick, later songs don't belong in it
                            playbackController.playFromQueue(songs, startIdx, openCol.id.takeIf { songs == openCol.songs })
                        },
                        onToggleLike = viewModel::toggleLike,
                        onAddToPlaylist = { playlistPickerTrack = it },
                        onPlayNext = onPlayNext,
                        onAddToQueue = onAddToQueue,
                        onRenamePlaylist = viewModel::renamePlaylist,
                        onTogglePin = viewModel::togglePinPlaylist,
                        onDeletePlaylist = viewModel::deletePlaylist,
                        onRemoveSong = viewModel::removeTrackFromPlaylist,
                        onMoveSong = viewModel::moveTrackInPlaylist,
                    )
                } else {
                    when (ui.selectedTab) {
                        AppTab.HOME -> HomeScreen(
                            state = ui,
                            currentTrackId = currentTrackId,
                            onSetZenMode = viewModel::setHomeZenMode,
                            onPlayQueue = { songs, index -> playbackController.playFromQueue(songs, index) },
                            onOpenLiked = viewModel::openLikedCollection,
                            onOpenUserPlaylist = viewModel::openUserPlaylist,
                            onOpenCollection = viewModel::openCollection,
                            onToggleLike = viewModel::toggleLike,
                            onAddToPlaylist = { playlistPickerTrack = it },
                            onPlayNext = onPlayNext,
                            onAddToQueue = onAddToQueue,
                            onRefresh = viewModel::refreshAll,
                            onOpenSettings = { viewModel.selectTab(AppTab.SETTINGS) },
                        )
                        AppTab.SEARCH -> SearchScreen(
                            state = ui,
                            currentTrackId = currentTrackId,
                            onQueryChange = viewModel::onSearchQueryChange,
                            onScopeChange = viewModel::setSearchScope,
                            onSubmitSearch = viewModel::submitSearch,
                            onRemoveRecentSearch = viewModel::removeRecentSearch,
                            onClearRecentSearches = viewModel::clearRecentSearches,
                            onPlayQueue = { songs, index -> playbackController.playFromQueue(songs, index) },
                            onOpenCollection = viewModel::openCollection,
                            onToggleLike = viewModel::toggleLike,
                            onAddToPlaylist = { playlistPickerTrack = it },
                            onPlayNext = onPlayNext,
                            onAddToQueue = onAddToQueue,
                        )
                        AppTab.LIBRARY -> LibraryScreen(
                            state = ui,
                            currentTrackId = currentTrackId,
                            onPlayQueue = { songs, index -> playbackController.playFromQueue(songs, index) },
                            onOpenLiked = viewModel::openLikedCollection,
                            onOpenPlaylist = viewModel::openUserPlaylist,
                            onToggleLike = viewModel::toggleLike,
                            onAddToPlaylist = { playlistPickerTrack = it },
                            onPlayNext = onPlayNext,
                            onAddToQueue = onAddToQueue,
                            onCreatePlaylist = viewModel::createPlaylist,
                            onImportLink = { viewModel.showImportLink() },
                        )
                        AppTab.SETTINGS -> SettingsScreen(
                            state = ui,
                            onBack = { viewModel.selectTab(AppTab.HOME) },
                            onHighQualityChange = viewModel::setHighQualityAudio,
                            onLanguageChange = viewModel::setLanguage,
                            onCoverAccentChange = { enabled ->
                                viewModel.setCoverAccentEnabled(enabled, playback.currentTrack)
                            },
                            onReduceMotionChange = viewModel::setReduceMotion,
                            onIpFamilyChange = { mode -> viewModel.setIpFamily(mode, notify = true) },
                            onResetYouTubeSession = viewModel::resetYouTubeSession,
                            onDownloadWifiOnlyChange = viewModel::setDownloadWifiOnly,
                            onSmartDownloadsChange = viewModel::setSmartDownloads,
                            onClearSmartDownloads = viewModel::clearSmartDownloads,
                            onIncludeBetaChange = viewModel::setIncludeBetaUpdates,
                            onCheckForUpdates = { viewModel.checkForUpdates(userInitiated = true) },
                            onOpenUpdateDialog = viewModel::reopenUpdateDialog,
                            onOpenDiagnostics = { showDiagnostics = true },
                        )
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

            // Floating functional layer: toast above ONE unified glass dock (never double-stacked glass)
            Column(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .navigationBarsPadding()
                    .padding(bottom = 10.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (!playerOpen) NatkiToastHost(toast = ui.toast, onDismiss = viewModel::dismissToast)
                UnifiedFloatingDock(
                    backdrop = backdrop,
                    selectedTab = ui.selectedTab,
                    onSelectTab = { tab ->
                        // Also when it is the tab already open, which goes back to its first page
                        if (ui.openCollection != null) viewModel.closeCollection()
                        viewModel.selectTab(tab)
                    },
                    playback = playback,
                    onOpenPlayer = { showNowPlaying = true },
                    onTogglePlayPause = {
                        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        playbackController.togglePlayPause()
                    },
                    onNext = {
                        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        playbackController.skipNext()
                    },
                    modifier = Modifier.padding(horizontal = 12.dp),
                )
            }
        }
    }

    val slideMs = if (NatkiTheme.reduceMotion) 0 else 1
    AnimatedVisibility(
        visible = playerOpen,
        enter = slideInVertically(tween(NatkiMotion.SHEET_OPEN_MS * slideMs, easing = NatkiMotion.IosEasing)) { it },
        exit = slideOutVertically(tween(NatkiMotion.SHEET_CLOSE_MS * slideMs, easing = NatkiMotion.IosEasing)) { it },
    ) {
        val isThisSong = ui.lyricsTrackId == playback.currentTrack?.id
        Box {
            NowPlayingScreen(
                playback = playback,
                isLiked = playback.currentTrack?.id in ui.likedIds,
                coverPalette = ui.currentCoverPalette,
                lyrics = LyricsUi(
                    lyrics = ui.lyrics.takeIf { isThisSong },
                    isLoading = ui.isLoadingLyrics,
                    sources = remember { viewModel.lyricsSources() },
                    preferredSource = ui.lyricsPreferredProvider.takeIf { isThisSong },
                ),
                actions = remember(playbackController, viewModel) {
                    PlayerActions(
                        close = { showNowPlaying = false },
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
                        toggleLike = viewModel::toggleLike,
                    )
                },
                lyricsActions = remember(viewModel, strings) {
                    LyricsActions(
                        load = { viewModel.loadLyricsFor(it) },
                        selectSource = viewModel::selectLyricsProvider,
                        importUrl = viewModel::importLyricsFromUrl,
                        saveCustom = viewModel::saveCustomLyrics,
                        adjustOffset = viewModel::adjustLyricsOffset,
                        clearCustom = viewModel::clearCustomLyrics,
                        importFailed = { viewModel.postToast(strings.lyricsImportFailed, tone = ToastTone.ERROR) },
                    )
                },
            )
            Box(modifier = Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = 72.dp)) {
                NatkiToastHost(toast = ui.toast, onDismiss = viewModel::dismissToast)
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
            playback = playback,
            coverPalette = if (ui.coverAccentEnabled) ui.currentCoverPalette else null,
            onDismiss = { showFocusMode = false },
            onSelectPreset = playbackController::setFocusPreset,
            onToggleTimer = playbackController::toggleFocusTimer,
            onResetTimer = playbackController::resetFocusTimer,
            onAutoPauseChange = playbackController::setFocusAutoPause,
            onTogglePlayPause = playbackController::togglePlayPause,
            onPrevious = playbackController::skipPrevious,
            onNext = playbackController::skipNext,
            onOpenSleepTimer = { showSleepTimer = true },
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

    playlistPickerTrack?.let { track ->
        AlertDialog(
            onDismissRequest = { playlistPickerTrack = null },
            containerColor = colors.surface,
            title = { Text(strings.addToPlaylist, color = colors.textPrimary) },
            text = {
                if (ui.playlists.isEmpty()) {
                    Text(
                        text = strings.noPlaylistsYetPicker,
                        color = colors.textSecondary,
                        fontSize = 13.sp,
                    )
                } else {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        ui.playlists.forEach { playlist ->
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(RoundedCornerShape(10.dp))
                                    .background(colors.surfaceHover)
                                    .clickable {
                                        viewModel.addTrackToPlaylist(playlist.id, track)
                                        playlistPickerTrack = null
                                    }
                                    .padding(horizontal = 12.dp, vertical = 12.dp),
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Text(playlist.name, color = colors.textPrimary)
                                Text(
                                    text = "${playlist.songCount}",
                                    color = colors.textSecondary,
                                    fontSize = 12.sp,
                                )
                            }
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { playlistPickerTrack = null }) {
                    Text(strings.close, color = colors.accent)
                }
            },
        )
    }

    val availableUpdate = ui.update.availableUpdate
    if (availableUpdate != null && ui.update.dismissedTag != availableUpdate.tagName) {
        val readyApk = ui.update.downloadedApk
        AlertDialog(
            onDismissRequest = {
                if (!ui.update.isDownloading) viewModel.dismissUpdateDialog()
            },
            containerColor = colors.surface,
            title = {
                Text(
                    text = strings.updateAvailable(availableUpdate.tagName),
                    color = colors.textPrimary,
                    fontWeight = FontWeight.SemiBold,
                )
            },
            text = {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(max = 300.dp)
                        .verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    val sizeLabel = formatBytesMb(availableUpdate.apkSizeBytes)
                    Text(
                        text = buildString {
                            append(availableUpdate.apkName)
                            if (sizeLabel.isNotBlank()) append(" · $sizeLabel")
                        },
                        color = colors.textSecondary,
                        fontSize = 12.sp,
                    )
                    if (availableUpdate.notes.isNotBlank()) {
                        Text(
                            text = availableUpdate.notes,
                            color = colors.textPrimary,
                            fontSize = 13.sp,
                            lineHeight = 18.sp,
                        )
                    }
                    if (ui.update.isDownloading) {
                        LinearProgressIndicator(
                            progress = { ui.update.downloadProgress },
                            modifier = Modifier.fillMaxWidth(),
                            color = colors.accent,
                            trackColor = colors.borderSubtle,
                        )
                        Text(
                            text = strings.downloadingProgress((ui.update.downloadProgress * 100).toInt()),
                            color = colors.textSecondary,
                            fontSize = 12.sp,
                        )
                    }
                    ui.update.error?.let { err ->
                        Text(
                            text = err,
                            color = colors.errorText,
                            fontSize = 12.sp,
                        )
                    }
                }
            },
            confirmButton = {
                TextButton(
                    enabled = !ui.update.isDownloading,
                    onClick = {
                        if (readyApk != null) {
                            when (ApkInstaller.install(context, readyApk)) {
                                InstallLaunchResult.Launched -> Unit
                                InstallLaunchResult.NeedsUnknownSourcesPermission -> {
                                    viewModel.postToast(strings.unknownSourcesHint, tone = ToastTone.WARN)
                                }
                            }
                        } else {
                            viewModel.downloadUpdate()
                        }
                    },
                ) {
                    Text(
                        text = when {
                            ui.update.isDownloading -> strings.downloadingLabel
                            readyApk != null -> strings.install
                            else -> strings.updateNow
                        },
                        color = colors.accent,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            },
            dismissButton = {
                TextButton(
                    enabled = !ui.update.isDownloading,
                    onClick = viewModel::dismissUpdateDialog,
                ) {
                    Text(strings.later, color = colors.textSecondary)
                }
            },
        )
    }
}

private val DOCK_FADE = 72.dp

/** Settings open from Home and belong to it. */
private val DOCK_TABS = listOf(AppTab.HOME, AppTab.SEARCH, AppTab.LIBRARY)

@Composable
private fun UnifiedFloatingDock(
    backdrop: Backdrop?,
    selectedTab: AppTab,
    onSelectTab: (AppTab) -> Unit,
    playback: PlaybackUiState,
    onOpenPlayer: () -> Unit,
    onTogglePlayPause: () -> Unit,
    onNext: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val tab = if (selectedTab == AppTab.SETTINGS) AppTab.HOME else selectedTab

    GlassSurface(
        modifier = modifier.fillMaxWidth(),
        cornerRadius = 22.dp,
        elevated = true,
        backdrop = backdrop,
    ) {
        Column(modifier = Modifier.fillMaxWidth()) {
            playback.currentTrack?.let { current ->
                val progress = if (playback.durationMs > 0L) {
                    (playback.positionMs.toFloat() / playback.durationMs.toFloat()).coerceIn(0f, 1f)
                } else {
                    0f
                }
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clickable(onClick = onOpenPlayer)
                        .padding(start = 8.dp, end = 4.dp, top = 2.dp, bottom = 2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    ArtworkBox(url = current.thumbnail, size = 38.dp, cornerRadius = 9.dp)
                    Spacer(Modifier.width(10.dp))
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = current.title,
                            color = colors.textPrimary,
                            fontSize = 13.sp,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            text = current.artist.ifBlank { strings.unknownArtist },
                            color = colors.textSecondary,
                            fontSize = 11.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    IconButton(onClick = onTogglePlayPause, modifier = Modifier.size(48.dp)) {
                        if (playback.isResolving || playback.isBuffering) {
                            CircularProgressIndicator(
                                color = colors.accent,
                                strokeWidth = 2.dp,
                                modifier = Modifier.size(18.dp),
                            )
                        } else {
                            Icon(
                                imageVector = if (playback.isPlaying) Icons.Filled.Pause else Icons.Filled.PlayArrow,
                                contentDescription = if (playback.isPlaying) strings.pause else strings.play,
                                tint = colors.textPrimary,
                            )
                        }
                    }
                    IconButton(onClick = onNext, modifier = Modifier.size(48.dp)) {
                        Icon(
                            imageVector = Icons.Outlined.SkipNext,
                            contentDescription = strings.next,
                            tint = colors.textPrimary,
                        )
                    }
                }
                LinearProgressIndicator(
                    progress = { progress },
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(2.dp),
                    color = colors.accent,
                    trackColor = colors.borderSubtle,
                )
                HorizontalDivider(color = colors.borderSubtle, thickness = 0.5.dp)
            }

            NatkiDropletSegmentedBar(
                items = DOCK_TABS,
                selected = tab,
                onSelect = onSelectTab,
                onReselect = { onSelectTab(tab) },
                label = { it.name },
                style = DropletStyle.SUBTLE,
                containerHeight = 48.dp,
                cornerRadius = 20.dp,
                modifier = Modifier.padding(horizontal = 4.dp),
                itemContent = { item, isSelected, contentColor ->
                    val icon = when (item) {
                        AppTab.HOME -> Icons.Outlined.Home
                        AppTab.SEARCH -> Icons.Outlined.Search
                        AppTab.LIBRARY -> Icons.Outlined.LibraryMusic
                        AppTab.SETTINGS -> Icons.Outlined.Settings
                    }
                    val labelText = when (item) {
                        AppTab.HOME -> strings.navHome
                        AppTab.SEARCH -> strings.navSearch
                        AppTab.LIBRARY -> strings.navLibrary
                        AppTab.SETTINGS -> strings.navSettings
                    }
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(1.dp),
                    ) {
                        Icon(
                            imageVector = icon,
                            contentDescription = labelText,
                            tint = if (isSelected) colors.accent else contentColor,
                            modifier = Modifier.size(21.dp),
                        )
                        Text(
                            text = labelText,
                            color = if (isSelected) colors.textPrimary else contentColor,
                            fontSize = 10.sp,
                            fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Medium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                },
            )
        }
    }
}
