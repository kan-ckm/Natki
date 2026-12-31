package app.natki.mobile.ui

import android.content.Context
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.EditNote
import androidx.compose.material.icons.outlined.FileOpen
import androidx.compose.material.icons.outlined.Link
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.RestartAlt
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.core.LyricsData
import app.natki.mobile.core.Track
import app.natki.mobile.core.lyrics.LyricsLoader
import app.natki.mobile.ui.components.PlanetLoading
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.fadeEdges
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import java.io.ByteArrayOutputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

data class LyricsUi(
    val lyrics: LyricsData?,
    val isLoading: Boolean,
    val sources: List<String>,
    /** Null while the best one is chosen automatically. */
    val preferredSource: String?,
)

class LyricsActions(
    val load: (Track) -> Unit,
    val selectSource: (Track, String?) -> Unit,
    val importUrl: (Track, String) -> Unit,
    val saveCustom: (Track, String) -> Unit,
    val adjustOffset: (Track, Long) -> Unit,
    val clearCustom: (Track) -> Unit,
    val importFailed: () -> Unit,
)

/** Brings a line to a bit above the middle, with what was just sung still over it. */
private suspend fun LazyListState.showLine(index: Int, animate: Boolean) {
    val offset = -(layoutInfo.viewportSize.height * 0.3f).toInt()
    if (animate) animateScrollToItem(index, offset) else scrollToItem(index, offset)
}

@Composable
fun LyricsPanel(
    track: Track,
    positionMs: Long,
    ui: LyricsUi,
    actions: LyricsActions,
    onSeek: (Long) -> Unit,
    modifier: Modifier = Modifier,
) {
    val lyrics = ui.lyrics
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var showPasteLyricsDialog by remember { mutableStateOf(false) }
    var showImportUrlDialog by remember { mutableStateOf(false) }
    var lyricsDraft by remember { mutableStateOf("") }
    var lyricsUrlDraft by remember { mutableStateOf("") }
    val openLyricsFileLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            scope.launch {
                val text = readLyricsFileFromUri(context, uri, LyricsLoader.MAX_IMPORT_BYTES)
                if (!text.isNullOrBlank()) actions.saveCustom(track, text) else actions.importFailed()
            }
        }
    }
    LaunchedEffect(track.id) { actions.load(track) }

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
                TextButton(onClick = { actions.adjustOffset(track, -250L) }) {
                    Text("-0.25s", style = NatkiTypography.mono(11f, colors.textSecondary))
                }
                Text(
                    text = strings.lyricsOffsetLabel(lyrics?.offsetMs ?: 0L),
                    style = NatkiTypography.mono(11f, colors.textTertiary),
                )
                TextButton(onClick = { actions.adjustOffset(track, 250L) }) {
                    Text("+0.25s", style = NatkiTypography.mono(11f, colors.textSecondary))
                }
            }

            Row(verticalAlignment = Alignment.CenterVertically) {
                Box {
                    val activeProviderLabel = ui.preferredSource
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
                                    color = if (ui.preferredSource == null) colors.accent else colors.textPrimary,
                                )
                            },
                            onClick = {
                                providerMenuOpen = false
                                actions.selectSource(track, null)
                            },
                        )
                        ui.sources.forEach { provider ->
                            DropdownMenuItem(
                                text = {
                                    Text(
                                        text = provider,
                                        color = if (ui.preferredSource == provider) colors.accent else colors.textPrimary,
                                    )
                                },
                                onClick = {
                                    providerMenuOpen = false
                                    actions.selectSource(track, provider)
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
                                lyricsDraft = lyrics?.lines?.joinToString("\n") { it.text }.orEmpty()
                                showPasteLyricsDialog = true
                            },
                        )
                        DropdownMenuItem(
                            text = { Text(strings.importLyricsFile, color = colors.textPrimary) },
                            leadingIcon = { Icon(Icons.Outlined.FileOpen, contentDescription = null, tint = colors.textSecondary) },
                            onClick = {
                                importMenuOpen = false
                                openLyricsFileLauncher.launch(arrayOf("text/*", "application/octet-stream"))
                            },
                        )
                        DropdownMenuItem(
                            text = { Text(strings.importLyricsUrl, color = colors.textPrimary) },
                            leadingIcon = { Icon(Icons.Outlined.Link, contentDescription = null, tint = colors.textSecondary) },
                            onClick = {
                                importMenuOpen = false
                                lyricsUrlDraft = ""
                                showImportUrlDialog = true
                            },
                        )
                        if (lyrics?.isCustom == true) {
                            DropdownMenuItem(
                                text = { Text(strings.resetLyrics, color = colors.textPrimary) },
                                leadingIcon = { Icon(Icons.Outlined.RestartAlt, contentDescription = null, tint = colors.textSecondary) },
                                onClick = {
                                    importMenuOpen = false
                                    actions.clearCustom(track)
                                },
                            )
                        }
                    }
                }
            }
        }

        Box(modifier = Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            if (ui.isLoading) {
                PlanetLoading()
            } else if (lyrics == null || lyrics.lines.isEmpty()) {
                PlanetNote(title = strings.noLyricsAvailable)
            } else {
                val effectivePos = (positionMs + lyrics.offsetMs).coerceAtLeast(0L)
                val activeIndex = if (lyrics.isSynced) {
                    lyrics.lines.indexOfLast { it.timeMs <= effectivePos }.coerceAtLeast(0)
                } else {
                    -1
                }
                val listState = rememberLazyListState()
                var userPausedAutoScroll by remember { mutableStateOf(false) }

                // Only a finger counts, following the song scrolls the list as well
                val isDragged by listState.interactionSource.collectIsDraggedAsState()
                LaunchedEffect(isDragged) {
                    if (isDragged) {
                        userPausedAutoScroll = true
                    } else if (userPausedAutoScroll) {
                        delay(6_000L)
                        userPausedAutoScroll = false
                    }
                }

                LaunchedEffect(activeIndex, userPausedAutoScroll) {
                    if (activeIndex >= 0 && !userPausedAutoScroll) {
                        listState.showLine(activeIndex, animate = !reduceMotion)
                    }
                }

                LazyColumn(
                    state = listState,
                    modifier = Modifier.fillMaxSize().fadeEdges(36.dp),
                    contentPadding = PaddingValues(vertical = 36.dp),
                    verticalArrangement = Arrangement.spacedBy(16.dp),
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
                            // One size for every line, or the page would jump each time the song moves on
                            fontSize = 22.sp,
                            lineHeight = 29.sp,
                            fontWeight = FontWeight.Bold,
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
                                        listState.showLine(activeIndex, animate = !reduceMotion)
                                    }
                                }
                                .padding(horizontal = 14.dp, vertical = 8.dp),
                        )
                    }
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
                    actions.saveCustom(track, lyricsDraft)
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
                    actions.importUrl(track, lyricsUrlDraft)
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
