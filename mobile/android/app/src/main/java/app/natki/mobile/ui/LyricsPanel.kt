package app.natki.mobile.ui

import android.content.Context
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.LyricsData
import app.natki.mobile.core.Track
import app.natki.mobile.core.lyrics.LyricsLoader
import app.natki.mobile.ui.components.NatkiDialog
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.PlanetLoading
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.components.SheetRow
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
    var showOptions by remember { mutableStateOf(false) }
    var showSources by remember { mutableStateOf(false) }

    Column(modifier = modifier, verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = ui.preferredSource ?: lyrics?.providerName ?: strings.lyricsProviderAuto,
                style = NatkiTypography.mono(11f, colors.textSecondary),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            GlyphButton(R.drawable.ic_settings, strings.screens.lyricsOptions, { showOptions = true }, tint = colors.textSecondary, size = 17.dp)
        }

        Box(modifier = Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            if (ui.isLoading) {
                PlanetLoading()
            } else if (lyrics == null || lyrics.lines.isEmpty()) {
                PlanetNote(title = strings.noLyricsAvailable)
            } else {
                val clock = LocalSongClock.current
                // The page only has to look again when the song reaches another line
                val activeIndex by remember(lyrics, clock) {
                    derivedStateOf {
                        val place = (clock() + lyrics.offsetMs).coerceAtLeast(0L)
                        if (lyrics.isSynced) lyrics.lines.indexOfLast { it.timeMs <= place }.coerceAtLeast(0) else -1
                    }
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
                    enter = if (reduceMotion) EnterTransition.None else fadeIn() + scaleIn(NatkiMotion.makeRoom(), 0.7f),
                    exit = if (reduceMotion) ExitTransition.None else fadeOut() + scaleOut(NatkiMotion.giveBackRoom(), 0.7f),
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

    if (showOptions) {
        NatkiSheet({ showOptions = false }, title = strings.lyrics) { close ->
            if (lyrics?.isSynced == true) {
                SheetGroup {
                    SettingRow(icon = null, title = strings.screens.lyricsTiming, note = strings.lyricsOffsetLabel(lyrics.offsetMs)) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            NatkiPill(onClick = { actions.adjustOffset(track, -250L) }, label = "-0.25s")
                            NatkiPill(onClick = { actions.adjustOffset(track, 250L) }, label = "+0.25s")
                        }
                    }
                }
            }
            SheetGroup {
                SheetRow(
                    icon = R.drawable.ic_lyrics,
                    label = strings.lyricsSourceLabel,
                    onClick = { close { showSources = true } },
                    badge = ui.preferredSource ?: strings.lyricsProviderAuto,
                )
            }
            SheetGroup {
                SheetRow(
                    icon = R.drawable.ic_edit,
                    label = strings.pasteLyrics,
                    onClick = {
                        close {
                            lyricsDraft = lyrics?.lines?.joinToString("\n") { it.text }.orEmpty()
                            showPasteLyricsDialog = true
                        }
                    },
                )
                SheetRow(
                    icon = R.drawable.ic_folder,
                    label = strings.importLyricsFile,
                    onClick = { close { openLyricsFileLauncher.launch(arrayOf("text/*", "application/octet-stream")) } },
                )
                SheetRow(
                    icon = R.drawable.ic_link,
                    label = strings.importLyricsUrl,
                    onClick = {
                        close {
                            lyricsUrlDraft = ""
                            showImportUrlDialog = true
                        }
                    },
                )
                if (lyrics?.isCustom == true) {
                    SheetRow(R.drawable.ic_update, strings.resetLyrics, { close { actions.clearCustom(track) } })
                }
            }
        }
    }

    if (showSources) {
        NatkiSheet({ showSources = false }, title = strings.lyricsSourceLabel) { close ->
            SheetGroup {
                (listOf(null) + ui.sources).forEach { source ->
                    SheetRow(
                        icon = null,
                        label = source ?: strings.lyricsProviderAuto,
                        onClick = { close { actions.selectSource(track, source) } },
                        isOn = ui.preferredSource == source,
                    )
                }
            }
        }
    }

    if (showPasteLyricsDialog) {
        NatkiDialog(
            title = strings.pasteLyrics,
            onDismiss = { showPasteLyricsDialog = false },
            confirm = strings.saveLyrics,
            onConfirm = {
                actions.saveCustom(track, lyricsDraft)
                showPasteLyricsDialog = false
            },
        ) {
            NatkiField(
                value = lyricsDraft,
                onValueChange = { lyricsDraft = it },
                placeholder = strings.pasteLyricsHint,
                modifier = Modifier.heightIn(min = 140.dp, max = 260.dp),
                singleLine = false,
            )
        }
    }

    if (showImportUrlDialog) {
        NatkiDialog(
            title = strings.importLyricsUrl,
            onDismiss = { showImportUrlDialog = false },
            confirm = strings.importAction,
            onConfirm = {
                actions.importUrl(track, lyricsUrlDraft)
                showImportUrlDialog = false
            },
            confirmEnabled = lyricsUrlDraft.isNotBlank(),
        ) {
            NatkiField(
                value = lyricsUrlDraft,
                onValueChange = { lyricsUrlDraft = it },
                placeholder = strings.lyricsUrlPlaceholder,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
            )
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
