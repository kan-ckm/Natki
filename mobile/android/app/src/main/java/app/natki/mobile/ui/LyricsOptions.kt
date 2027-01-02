package app.natki.mobile.ui

import android.content.Context
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.natki.mobile.R
import app.natki.mobile.core.Track
import app.natki.mobile.core.lyrics.LyricsLoader
import app.natki.mobile.ui.components.NatkiDialog
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.theme.NatkiTheme
import java.io.ByteArrayOutputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private const val LYRICS_STEP_MS = 250L

/**
 * What can be done about the lyrics of one song: another source, one's own text, another timing. Stays around after
 * [open] is null again, a file is still being picked then, and is for the song it was opened with.
 */
@Composable
fun LyricsOptions(open: Track?, ui: LyricsUi, actions: LyricsActions, onClose: () -> Unit) {
    var subject by remember { mutableStateOf<Track?>(null) }
    LaunchedEffect(open) {
        if (open != null) {
            subject = open
            actions.load(open)
        }
    }
    val song = open ?: subject ?: return
    val lyrics = ui.lyrics
    val strings = NatkiTheme.strings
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
                if (!text.isNullOrBlank()) actions.saveCustom(song, text) else actions.importFailed()
            }
        }
    }
    var showSources by remember { mutableStateOf(false) }

    if (open != null) {
        NatkiSheet(onClose, title = strings.screens.lyricsOptions) { close ->
            val shown = song.shown()
            CoverRow(title = shown.title, detail = shown.artist.ifBlank { strings.unknownArtist }) {
                ArtworkBox(url = shown.thumbnail, size = 46.dp, cornerRadius = 8.dp)
            }
            if (lyrics?.isSynced == true) {
                SheetGroup {
                    SettingRow(icon = null, title = strings.screens.lyricsTiming, note = strings.lyricsOffsetLabel(lyrics.offsetMs)) {
                        Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                            CircleAction(R.drawable.ic_minus, strings.lyricsOffsetLabel(-LYRICS_STEP_MS), { actions.adjustOffset(song, -LYRICS_STEP_MS) })
                            CircleAction(R.drawable.ic_plus, strings.lyricsOffsetLabel(LYRICS_STEP_MS), { actions.adjustOffset(song, LYRICS_STEP_MS) })
                        }
                    }
                }
            }
            SheetGroup {
                SheetRow(
                    icon = R.drawable.ic_lyrics,
                    label = strings.lyricsSourceLabel,
                    onClick = { close { showSources = true } },
                    // Nowhere else says whose lyrics these are
                    badge = when {
                        lyrics?.isCustom == true -> strings.screens.settings.ownLyrics
                        else -> ui.preferredSource ?: listOfNotNull(strings.lyricsProviderAuto, lyrics?.providerName).joinToString(" · ")
                    },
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
                    SheetRow(R.drawable.ic_undo, strings.resetLyrics, { close { actions.clearCustom(song) } })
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
                        onClick = { close { actions.selectSource(song, source) } },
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
                actions.saveCustom(song, lyricsDraft)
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
                actions.importUrl(song, lyricsUrlDraft)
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
