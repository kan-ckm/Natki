package app.natki.mobile.ui

import android.content.Context
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.PlaylistAdd
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.outlined.ArrowDownward
import androidx.compose.material.icons.outlined.ArrowUpward
import androidx.compose.material.icons.outlined.Bedtime
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.EditNote
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.material.icons.outlined.FileOpen
import androidx.compose.material.icons.outlined.Link
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.Repeat
import androidx.compose.material.icons.outlined.RepeatOne
import androidx.compose.material.icons.outlined.RestartAlt
import androidx.compose.material.icons.outlined.Shuffle
import androidx.compose.material.icons.outlined.SkipNext
import androidx.compose.material.icons.outlined.SkipPrevious
import androidx.compose.material.icons.outlined.Timer
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.core.CoverPalette
import app.natki.mobile.core.LyricsData
import app.natki.mobile.core.Track
import app.natki.mobile.core.lyrics.LyricsLoader
import app.natki.mobile.playback.PlaybackUiState
import app.natki.mobile.playback.RepeatUiMode
import app.natki.mobile.playback.SleepTimerOption
import app.natki.mobile.ui.components.DropletStyle
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import app.natki.mobile.ui.theme.formatDurationMs
import java.io.ByteArrayOutputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private enum class NowPlayingTab {
    PLAYER,
    LYRICS,
    QUEUE,
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NowPlayingSheet(
    playback: PlaybackUiState,
    isLiked: Boolean,
    isLoadingLyrics: Boolean,
    lyrics: LyricsData?,
    coverPalette: CoverPalette?,
    lyricsSources: List<String>,
    preferredLyricsProvider: String?,
    onDismiss: () -> Unit,
    onTogglePlayPause: () -> Unit,
    onSeek: (Long) -> Unit,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    onCycleRepeat: () -> Unit,
    onToggleShuffle: () -> Unit,
    onJumpToQueueIndex: (Int) -> Unit,
    onMoveQueueItem: (Int, Int) -> Unit,
    onRemoveQueueAt: (Int) -> Unit,
    onClearUpcoming: () -> Unit,
    onSaveQueueAsPlaylist: (String, List<Track>) -> Unit,
    onOpenSleepTimer: () -> Unit,
    onOpenFocusMode: () -> Unit,
    onToggleLike: (Track) -> Unit,
    onLoadLyrics: (Track) -> Unit,
    onSelectLyricsProvider: (Track, String?) -> Unit,
    onImportLyricsFromUrl: (Track, String) -> Unit,
    onSaveCustomLyrics: (Track, String) -> Unit,
    onAdjustLyricsOffset: (Track, Long) -> Unit,
    onClearCustomLyrics: (Track) -> Unit,
    onNotifyLyricsImportError: () -> Unit,
) {
    val track = playback.currentTrack ?: return
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val reduceMotion = NatkiTheme.reduceMotion
    val haptics = LocalHapticFeedback.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)

    var activeTab by remember { mutableStateOf(NowPlayingTab.PLAYER) }
    var showPasteLyricsDialog by remember { mutableStateOf(false) }
    var showImportUrlDialog by remember { mutableStateOf(false) }
    var showSaveQueueDialog by remember { mutableStateOf(false) }
    var lyricsDraft by remember { mutableStateOf("") }
    var lyricsUrlDraft by remember { mutableStateOf("") }
    var queueNameDraft by remember(track.id) { mutableStateOf(strings.queueDefaultName(track.title)) }

    val openLyricsFileLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            scope.launch {
                val text = readLyricsFileFromUri(context, uri, LyricsLoader.MAX_IMPORT_BYTES)
                if (!text.isNullOrBlank()) {
                    onSaveCustomLyrics(track, text)
                } else {
                    onNotifyLyricsImportError()
                }
            }
        }
    }

    val animMs = if (reduceMotion) 0 else NatkiMotion.TOGGLE_MS
    val likeTint by animateColorAsState(
        targetValue = if (isLiked) colors.accent else colors.textSecondary,
        animationSpec = tween(animMs, easing = NatkiMotion.IosEasing),
        label = "likeToggle",
    )
    val repeatTint by animateColorAsState(
        targetValue = if (playback.repeatMode == RepeatUiMode.OFF) colors.textSecondary else colors.accent,
        animationSpec = tween(animMs, easing = NatkiMotion.IosEasing),
        label = "repeatToggle",
    )
    val shuffleTint by animateColorAsState(
        targetValue = if (playback.shuffleEnabled) colors.accent else colors.textSecondary,
        animationSpec = tween(animMs, easing = NatkiMotion.IosEasing),
        label = "shuffleToggle",
    )
    val sleepTint by animateColorAsState(
        targetValue = if (playback.sleepTimerOption != SleepTimerOption.OFF) colors.accent else colors.textSecondary,
        animationSpec = tween(animMs, easing = NatkiMotion.IosEasing),
        label = "sleepToggle",
    )
    val focusTint by animateColorAsState(
        targetValue = if (playback.focusTimer.isRunning) colors.accent else colors.textSecondary,
        animationSpec = tween(animMs, easing = NatkiMotion.IosEasing),
        label = "focusToggle",
    )

    val topWash = if (coverPalette != null && !reduceMotion) {
        colors.surfaceTint.copy(alpha = 0.36f)
    } else {
        colors.canvas
    }

    LaunchedEffect(track.id, activeTab) {
        if (activeTab == NowPlayingTab.LYRICS) onLoadLyrics(track)
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = colors.canvas,
        dragHandle = {
            Box(
                modifier = Modifier
                    .padding(top = 10.dp, bottom = 6.dp)
                    .size(width = 40.dp, height = 4.dp)
                    .clip(RoundedCornerShape(2.dp))
                    .background(colors.borderGlass),
            )
        },
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .background(Brush.verticalGradient(listOf(topWash, colors.canvas)))
                .padding(horizontal = 20.dp)
                .padding(bottom = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            NatkiDropletSegmentedBar(
                items = NowPlayingTab.entries,
                selected = activeTab,
                onSelect = { activeTab = it },
                label = { tab ->
                    when (tab) {
                        NowPlayingTab.PLAYER -> strings.playerTab
                        NowPlayingTab.LYRICS -> strings.lyrics
                        NowPlayingTab.QUEUE -> strings.queue
                    }
                },
                style = DropletStyle.SUBTLE,
                containerHeight = 44.dp,
                modifier = Modifier.padding(bottom = 14.dp),
            )

            when (activeTab) {
                NowPlayingTab.PLAYER -> {
                    var dragAccum by remember(track.id) { mutableFloatStateOf(0f) }
                    Box(
                        modifier = Modifier
                            .pointerInput(track.id) {
                                detectHorizontalDragGestures(
                                    onDragEnd = {
                                        if (dragAccum < -120f) {
                                            haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                            onNext()
                                        } else if (dragAccum > 120f) {
                                            haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                            onPrevious()
                                        }
                                        dragAccum = 0f
                                    },
                                    onDragCancel = { dragAccum = 0f },
                                    onHorizontalDrag = { _, dragAmount -> dragAccum += dragAmount },
                                )
                            },
                    ) {
                        ArtworkBox(url = track.thumbnail, size = 282.dp, cornerRadius = 20.dp)
                    }
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = strings.swipeArtworkHint,
                        color = colors.textTertiary,
                        fontSize = 11.sp,
                    )
                    Spacer(Modifier.height(12.dp))
                }
                NowPlayingTab.LYRICS -> {
                    LyricsStudioPanel(
                        positionMs = playback.positionMs,
                        isLoading = isLoadingLyrics,
                        lyrics = lyrics,
                        preferredProvider = preferredLyricsProvider,
                        lyricsSources = lyricsSources,
                        onSeek = onSeek,
                        onSelectProvider = { provider -> onSelectLyricsProvider(track, provider) },
                        onOpenPaste = {
                            lyricsDraft = lyrics?.lines?.joinToString("\n") { it.text }.orEmpty()
                            showPasteLyricsDialog = true
                        },
                        onOpenFileImport = {
                            openLyricsFileLauncher.launch(arrayOf("text/*", "application/octet-stream"))
                        },
                        onOpenUrlImport = {
                            lyricsUrlDraft = ""
                            showImportUrlDialog = true
                        },
                        onAdjustOffset = { delta -> onAdjustLyricsOffset(track, delta) },
                        onResetCustom = { onClearCustomLyrics(track) },
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(312.dp),
                    )
                }
                NowPlayingTab.QUEUE -> {
                    EmbeddedQueuePanel(
                        playback = playback,
                        onJumpToIndex = onJumpToQueueIndex,
                        onMoveItem = onMoveQueueItem,
                        onRemoveAt = onRemoveQueueAt,
                        onClearUpcoming = onClearUpcoming,
                        onRequestSaveQueue = {
                            queueNameDraft = strings.queueDefaultName(track.title)
                            showSaveQueueDialog = true
                        },
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(312.dp),
                    )
                }
            }

            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 8.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f).padding(end = 8.dp)) {
                    Text(
                        text = track.title,
                        style = NatkiTypography.display(20f, colors.textPrimary),
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = track.artist.ifBlank { strings.unknownArtist },
                        color = colors.textSecondary,
                        fontSize = 13.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                IconButton(
                    onClick = {
                        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        onToggleLike(track)
                    },
                    modifier = Modifier.size(48.dp),
                ) {
                    Icon(
                        imageVector = if (isLiked) Icons.Filled.Favorite else Icons.Outlined.FavoriteBorder,
                        contentDescription = if (isLiked) strings.unlike else strings.like,
                        tint = likeTint,
                    )
                }
            }

            val duration = playback.durationMs.coerceAtLeast(1L)
            var scrubbingValue by remember(track.id) { mutableStateOf<Float?>(null) }
            val sliderValue = scrubbingValue ?: (playback.positionMs.toFloat() / duration.toFloat()).coerceIn(0f, 1f)

            Slider(
                value = sliderValue,
                onValueChange = { scrubbingValue = it },
                onValueChangeFinished = {
                    scrubbingValue?.let { frac -> onSeek((frac * duration).toLong()) }
                    scrubbingValue = null
                },
                colors = SliderDefaults.colors(
                    thumbColor = colors.accent,
                    activeTrackColor = colors.accent,
                    inactiveTrackColor = colors.borderGlass,
                ),
            )

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = formatDurationMs(((scrubbingValue ?: sliderValue) * duration).toLong()),
                    style = NatkiTypography.mono(11f, colors.textSecondary),
                )
                if (playback.formatLabel.isNotBlank()) {
                    Text(
                        text = playback.formatLabel,
                        style = NatkiTypography.mono(10f, colors.textTertiary),
                    )
                }
                Text(
                    text = formatDurationMs(playback.durationMs),
                    style = NatkiTypography.mono(11f, colors.textSecondary),
                )
            }

            Spacer(Modifier.height(10.dp))

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceEvenly,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(
                    onClick = {
                        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        onToggleShuffle()
                    },
                    modifier = Modifier.size(48.dp),
                ) {
                    Icon(Icons.Outlined.Shuffle, contentDescription = strings.shuffle, tint = shuffleTint)
                }
                IconButton(
                    onClick = {
                        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        onPrevious()
                    },
                    modifier = Modifier.size(52.dp),
                ) {
                    Icon(
                        imageVector = Icons.Outlined.SkipPrevious,
                        contentDescription = strings.previous,
                        tint = colors.textPrimary,
                        modifier = Modifier.size(34.dp),
                    )
                }
                Box(
                    modifier = Modifier
                        .size(64.dp)
                        .clip(CircleShape)
                        .background(colors.accent)
                        .clickable {
                            haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                            onTogglePlayPause()
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    if (playback.isResolving || playback.isBuffering) {
                        CircularProgressIndicator(
                            color = colors.accentInk,
                            strokeWidth = 2.5.dp,
                            modifier = Modifier.size(26.dp),
                        )
                    } else {
                        Icon(
                            imageVector = if (playback.isPlaying) Icons.Filled.Pause else Icons.Filled.PlayArrow,
                            contentDescription = if (playback.isPlaying) strings.pause else strings.play,
                            tint = colors.accentInk,
                            modifier = Modifier.size(34.dp),
                        )
                    }
                }
                IconButton(
                    onClick = {
                        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        onNext()
                    },
                    modifier = Modifier.size(52.dp),
                ) {
                    Icon(
                        imageVector = Icons.Outlined.SkipNext,
                        contentDescription = strings.next,
                        tint = colors.textPrimary,
                        modifier = Modifier.size(34.dp),
                    )
                }
                IconButton(
                    onClick = {
                        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        onCycleRepeat()
                    },
                    modifier = Modifier.size(48.dp),
                ) {
                    Icon(
                        imageVector = if (playback.repeatMode == RepeatUiMode.ONE) {
                            Icons.Outlined.RepeatOne
                        } else {
                            Icons.Outlined.Repeat
                        },
                        contentDescription = strings.repeat,
                        tint = repeatTint,
                    )
                }
            }

            Spacer(Modifier.height(6.dp))
            Row(
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                TextButton(
                    onClick = onOpenFocusMode,
                    modifier = Modifier.heightIn(min = 48.dp),
                ) {
                    Icon(
                        imageVector = Icons.Outlined.Timer,
                        contentDescription = null,
                        tint = focusTint,
                        modifier = Modifier.size(16.dp),
                    )
                    Spacer(Modifier.width(6.dp))
                    val focusLabel = if (playback.focusTimer.isRunning) {
                        formatDurationMs(playback.focusTimer.remainingMs)
                    } else {
                        strings.focusMode
                    }
                    Text(
                        text = focusLabel,
                        style = if (playback.focusTimer.isRunning) {
                            NatkiTypography.mono(13f, focusTint)
                        } else {
                            NatkiTypography.tabular.copy(color = focusTint, fontSize = 13.sp)
                        },
                    )
                }
                TextButton(
                    onClick = onOpenSleepTimer,
                    modifier = Modifier.heightIn(min = 48.dp),
                ) {
                    Icon(
                        imageVector = Icons.Outlined.Bedtime,
                        contentDescription = null,
                        tint = sleepTint,
                        modifier = Modifier.size(16.dp),
                    )
                    Spacer(Modifier.width(6.dp))
                    val sleepLabel = playback.sleepRemainingMs?.takeIf { it > 0L }?.let {
                        formatDurationMs(it)
                    } ?: if (playback.sleepTimerOption == SleepTimerOption.END_OF_TRACK) {
                        strings.sleepEndOfTrack
                    } else {
                        strings.sleepTimer
                    }
                    Text(
                        text = sleepLabel,
                        style = if (playback.sleepRemainingMs != null) {
                            NatkiTypography.mono(13f, sleepTint)
                        } else {
                            NatkiTypography.tabular.copy(color = sleepTint, fontSize = 13.sp)
                        },
                    )
                }
            }
        }
    }

    if (showPasteLyricsDialog) {
        AlertDialog(
            onDismissRequest = { showPasteLyricsDialog = false },
            containerColor = colors.surface,
            title = { Text(strings.pasteLyrics, color = colors.textPrimary) },
            text = {
                OutlinedTextField(
                    value = lyricsDraft,
                    onValueChange = { lyricsDraft = it },
                    placeholder = { Text(strings.pasteLyricsHint, color = colors.textTertiary) },
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = 140.dp, max = 260.dp)
                        .imePadding(),
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    onSaveCustomLyrics(track, lyricsDraft)
                    showPasteLyricsDialog = false
                }) {
                    Text(strings.saveLyrics, color = colors.accent)
                }
            },
            dismissButton = {
                TextButton(onClick = { showPasteLyricsDialog = false }) {
                    Text(strings.cancel, color = colors.textSecondary)
                }
            },
        )
    }

    if (showImportUrlDialog) {
        AlertDialog(
            onDismissRequest = { showImportUrlDialog = false },
            containerColor = colors.surface,
            title = { Text(strings.importLyricsUrl, color = colors.textPrimary) },
            text = {
                OutlinedTextField(
                    value = lyricsUrlDraft,
                    onValueChange = { lyricsUrlDraft = it },
                    singleLine = true,
                    placeholder = { Text(strings.lyricsUrlPlaceholder, color = colors.textTertiary) },
                    modifier = Modifier
                        .fillMaxWidth()
                        .imePadding(),
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    onImportLyricsFromUrl(track, lyricsUrlDraft)
                    showImportUrlDialog = false
                }) {
                    Text(strings.importAction, color = colors.accent)
                }
            },
            dismissButton = {
                TextButton(onClick = { showImportUrlDialog = false }) {
                    Text(strings.cancel, color = colors.textSecondary)
                }
            },
        )
    }

    if (showSaveQueueDialog) {
        AlertDialog(
            onDismissRequest = { showSaveQueueDialog = false },
            containerColor = colors.surface,
            title = { Text(strings.saveQueueTitle, color = colors.textPrimary) },
            text = {
                OutlinedTextField(
                    value = queueNameDraft,
                    onValueChange = { queueNameDraft = it },
                    singleLine = true,
                    placeholder = { Text(strings.playlistNamePlaceholder, color = colors.textTertiary) },
                    modifier = Modifier
                        .fillMaxWidth()
                        .imePadding(),
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    onSaveQueueAsPlaylist(queueNameDraft, playback.queue)
                    showSaveQueueDialog = false
                }) {
                    Text(strings.create, color = colors.accent)
                }
            },
            dismissButton = {
                TextButton(onClick = { showSaveQueueDialog = false }) {
                    Text(strings.cancel, color = colors.textSecondary)
                }
            },
        )
    }
}

@Composable
private fun LyricsStudioPanel(
    positionMs: Long,
    isLoading: Boolean,
    lyrics: LyricsData?,
    preferredProvider: String?,
    lyricsSources: List<String>,
    onSeek: (Long) -> Unit,
    onSelectProvider: (String?) -> Unit,
    onOpenPaste: () -> Unit,
    onOpenFileImport: () -> Unit,
    onOpenUrlImport: () -> Unit,
    onAdjustOffset: (Long) -> Unit,
    onResetCustom: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val reduceMotion = NatkiTheme.reduceMotion
    val animMs = if (reduceMotion) 0 else NatkiMotion.TOGGLE_MS
    var providerMenuOpen by remember { mutableStateOf(false) }
    var importMenuOpen by remember { mutableStateOf(false) }

    Column(modifier = modifier, verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                TextButton(onClick = { onAdjustOffset(-250L) }) {
                    Text("-0.25s", style = NatkiTypography.mono(11f, colors.textSecondary))
                }
                Text(
                    text = strings.lyricsOffsetLabel(lyrics?.offsetMs ?: 0L),
                    style = NatkiTypography.mono(11f, colors.textTertiary),
                )
                TextButton(onClick = { onAdjustOffset(250L) }) {
                    Text("+0.25s", style = NatkiTypography.mono(11f, colors.textSecondary))
                }
            }

            Row(verticalAlignment = Alignment.CenterVertically) {
                Box {
                    val activeProviderLabel = preferredProvider
                        ?: lyrics?.providerName
                        ?: strings.lyricsProviderAuto
                    TextButton(onClick = { providerMenuOpen = true }) {
                        Text(
                            text = activeProviderLabel,
                            style = NatkiTypography.mono(11f, colors.textSecondary),
                            maxLines = 1,
                        )
                    }
                    DropdownMenu(
                        expanded = providerMenuOpen,
                        onDismissRequest = { providerMenuOpen = false },
                        containerColor = colors.surfaceHover,
                    ) {
                        DropdownMenuItem(
                            text = {
                                Text(
                                    text = strings.lyricsProviderAuto,
                                    color = if (preferredProvider == null) colors.accent else colors.textPrimary,
                                )
                            },
                            onClick = {
                                providerMenuOpen = false
                                onSelectProvider(null)
                            },
                        )
                        lyricsSources.forEach { provider ->
                            DropdownMenuItem(
                                text = {
                                    Text(
                                        text = provider,
                                        color = if (preferredProvider == provider) colors.accent else colors.textPrimary,
                                    )
                                },
                                onClick = {
                                    providerMenuOpen = false
                                    onSelectProvider(provider)
                                },
                            )
                        }
                    }
                }

                Box {
                    IconButton(
                        onClick = { importMenuOpen = true },
                        modifier = Modifier.size(48.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.MoreVert,
                            contentDescription = strings.moreOptions,
                            tint = colors.textSecondary,
                        )
                    }
                    DropdownMenu(
                        expanded = importMenuOpen,
                        onDismissRequest = { importMenuOpen = false },
                        containerColor = colors.surfaceHover,
                    ) {
                        DropdownMenuItem(
                            text = { Text(strings.pasteLyrics, color = colors.textPrimary) },
                            leadingIcon = { Icon(Icons.Outlined.EditNote, contentDescription = null, tint = colors.textSecondary) },
                            onClick = {
                                importMenuOpen = false
                                onOpenPaste()
                            },
                        )
                        DropdownMenuItem(
                            text = { Text(strings.importLyricsFile, color = colors.textPrimary) },
                            leadingIcon = { Icon(Icons.Outlined.FileOpen, contentDescription = null, tint = colors.textSecondary) },
                            onClick = {
                                importMenuOpen = false
                                onOpenFileImport()
                            },
                        )
                        DropdownMenuItem(
                            text = { Text(strings.importLyricsUrl, color = colors.textPrimary) },
                            leadingIcon = { Icon(Icons.Outlined.Link, contentDescription = null, tint = colors.textSecondary) },
                            onClick = {
                                importMenuOpen = false
                                onOpenUrlImport()
                            },
                        )
                        if (lyrics?.isCustom == true) {
                            DropdownMenuItem(
                                text = { Text(strings.resetLyrics, color = colors.textPrimary) },
                                leadingIcon = { Icon(Icons.Outlined.RestartAlt, contentDescription = null, tint = colors.textSecondary) },
                                onClick = {
                                    importMenuOpen = false
                                    onResetCustom()
                                },
                            )
                        }
                    }
                }
            }
        }

        Box(modifier = Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            if (isLoading) {
                CircularProgressIndicator(color = colors.accent, strokeWidth = 2.dp)
            } else if (lyrics == null || lyrics.lines.isEmpty()) {
                Text(strings.noLyricsAvailable, color = colors.textTertiary, fontSize = 14.sp)
            } else {
                val effectivePos = (positionMs + lyrics.offsetMs).coerceAtLeast(0L)
                val activeIndex = if (lyrics.isSynced) {
                    lyrics.lines.indexOfLast { it.timeMs <= effectivePos }.coerceAtLeast(0)
                } else {
                    -1
                }
                val listState = rememberLazyListState()
                var userPausedAutoScroll by remember { mutableStateOf(false) }
                val scope = rememberCoroutineScope()

                LaunchedEffect(listState.isScrollInProgress) {
                    if (listState.isScrollInProgress) {
                        userPausedAutoScroll = true
                    } else if (userPausedAutoScroll) {
                        delay(6_000L)
                        userPausedAutoScroll = false
                    }
                }

                LaunchedEffect(activeIndex, userPausedAutoScroll) {
                    if (activeIndex >= 0 && !userPausedAutoScroll && !listState.isScrollInProgress) {
                        listState.animateScrollToItem((activeIndex - 2).coerceAtLeast(0))
                    }
                }

                LazyColumn(
                    state = listState,
                    modifier = Modifier.fillMaxSize(),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    itemsIndexed(lyrics.lines) { index, line ->
                        val isActive = index == activeIndex
                        // Crisp white active lyrics policy (matched with natki-pc)
                        val lineColor by animateColorAsState(
                            targetValue = if (isActive) colors.textPrimary else colors.textTertiary,
                            animationSpec = tween(animMs, easing = NatkiMotion.IosEasing),
                            label = "lyricLineColor",
                        )
                        Text(
                            text = line.text.ifBlank { "♪" },
                            color = lineColor,
                            fontSize = if (isActive) 20.sp else 16.sp,
                            fontWeight = if (isActive) FontWeight.Bold else FontWeight.Normal,
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable(enabled = lyrics.isSynced) {
                                    userPausedAutoScroll = false
                                    onSeek((line.timeMs - lyrics.offsetMs).coerceAtLeast(0L))
                                }
                                .padding(vertical = 2.dp),
                        )
                    }
                }

                androidx.compose.animation.AnimatedVisibility(
                    visible = userPausedAutoScroll && lyrics.isSynced && activeIndex >= 0,
                    enter = fadeIn(tween(if (reduceMotion) 0 else NatkiMotion.MICRO_MS)),
                    exit = fadeOut(tween(if (reduceMotion) 0 else NatkiMotion.MICRO_MS)),
                    modifier = Modifier
                        .align(Alignment.BottomCenter)
                        .padding(bottom = 8.dp),
                ) {
                    GlassSurface(cornerRadius = 18.dp, elevated = true) {
                        Text(
                            text = strings.jumpToCurrentLine,
                            color = colors.textPrimary,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Medium,
                            modifier = Modifier
                                .clickable {
                                    userPausedAutoScroll = false
                                    scope.launch {
                                        listState.animateScrollToItem((activeIndex - 2).coerceAtLeast(0))
                                    }
                                }
                                .padding(horizontal = 14.dp, vertical = 8.dp),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun EmbeddedQueuePanel(
    playback: PlaybackUiState,
    onJumpToIndex: (Int) -> Unit,
    onMoveItem: (Int, Int) -> Unit,
    onRemoveAt: (Int) -> Unit,
    onClearUpcoming: () -> Unit,
    onRequestSaveQueue: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val upcomingStart = (playback.currentIndex + 1).coerceAtLeast(0)
    val upcomingItems = if (upcomingStart in playback.queue.indices) {
        playback.queue.subList(upcomingStart, playback.queue.size)
    } else {
        emptyList()
    }

    Column(modifier = modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = strings.upNextSection,
                color = colors.textTertiary,
                fontSize = 12.sp,
                fontWeight = FontWeight.SemiBold,
            )
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (playback.queue.isNotEmpty()) {
                    TextButton(onClick = onRequestSaveQueue) {
                        Icon(
                            imageVector = Icons.AutoMirrored.Outlined.PlaylistAdd,
                            contentDescription = null,
                            tint = colors.accent,
                            modifier = Modifier.size(16.dp),
                        )
                        Spacer(Modifier.width(4.dp))
                        Text(strings.saveQueueAsPlaylist, color = colors.accent, fontSize = 12.sp)
                    }
                }
                if (upcomingItems.isNotEmpty()) {
                    TextButton(onClick = onClearUpcoming) {
                        Text(strings.clearUpcoming, color = colors.textSecondary, fontSize = 12.sp)
                    }
                }
            }
        }
        if (upcomingItems.isEmpty()) {
            SurfaceCard {
                Text(strings.queueEmpty, color = colors.textSecondary, fontSize = 13.sp)
            }
        } else {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                itemsIndexed(upcomingItems, key = { idx, t -> "${t.id}-${upcomingStart + idx}" }) { offset, track ->
                    val absIndex = upcomingStart + offset
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(12.dp))
                            .background(colors.surface)
                            .clickable { onJumpToIndex(absIndex) }
                            .padding(start = 10.dp, end = 2.dp, top = 6.dp, bottom = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        ArtworkBox(url = track.thumbnail, size = 38.dp, cornerRadius = 8.dp)
                        Spacer(Modifier.width(10.dp))
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = track.title,
                                color = colors.textPrimary,
                                fontSize = 13.sp,
                                fontWeight = FontWeight.Medium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = track.artist.ifBlank { strings.unknownArtist },
                                color = colors.textSecondary,
                                fontSize = 11.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        if (offset > 0) {
                            IconButton(
                                onClick = { onMoveItem(absIndex, absIndex - 1) },
                                modifier = Modifier.size(40.dp),
                            ) {
                                Icon(Icons.Outlined.ArrowUpward, contentDescription = strings.moveUp, tint = colors.textSecondary, modifier = Modifier.size(16.dp))
                            }
                        }
                        if (offset < upcomingItems.lastIndex) {
                            IconButton(
                                onClick = { onMoveItem(absIndex, absIndex + 1) },
                                modifier = Modifier.size(40.dp),
                            ) {
                                Icon(Icons.Outlined.ArrowDownward, contentDescription = strings.moveDown, tint = colors.textSecondary, modifier = Modifier.size(16.dp))
                            }
                        }
                        IconButton(
                            onClick = { onRemoveAt(absIndex) },
                            modifier = Modifier.size(40.dp),
                        ) {
                            Icon(Icons.Outlined.Close, contentDescription = strings.removeFromQueue, tint = colors.textTertiary, modifier = Modifier.size(16.dp))
                        }
                    }
                }
            }
        }
    }
}

private suspend fun readLyricsFileFromUri(
    context: Context,
    uri: Uri,
    maxBytes: Int,
): String? = withContext(Dispatchers.IO) {
    runCatching {
        context.contentResolver.openInputStream(uri)?.use { input ->
            val out = ByteArrayOutputStream()
            val buf = ByteArray(8192)
            var total = 0
            while (true) {
                val read = input.read(buf)
                if (read <= 0) break
                total += read
                if (total > maxBytes) return@runCatching null
                out.write(buf, 0, read)
            }
            out.toString(Charsets.UTF_8.name())
        }
    }.getOrNull()
}
