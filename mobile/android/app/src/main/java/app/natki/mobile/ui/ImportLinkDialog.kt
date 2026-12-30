package app.natki.mobile.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.importer.BackgroundPermission
import app.natki.mobile.importer.ImportPhase
import app.natki.mobile.importer.ImportState
import app.natki.mobile.ui.theme.NatkiTheme

data class ImportLinkUi(
    val state: ImportState = ImportState(),
    val visible: Boolean = false,
    val link: String = "",
    val notALink: Boolean = false,
)

@Composable
fun ImportLinkDialog(
    ui: ImportLinkUi,
    onLinkChange: (String) -> Unit,
    onStart: () -> Unit,
    onStop: () -> Unit,
    onClose: () -> Unit,
    onOpenPlaylist: () -> Unit,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val text = strings.importLink
    val state = ui.state
    val finished = state.phase == ImportPhase.DONE || state.phase == ImportPhase.STOPPED

    AlertDialog(
        onDismissRequest = onClose,
        containerColor = colors.surface,
        title = { Text(state.title.ifBlank { text.title }, color = colors.textPrimary) },
        text = {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(max = 360.dp)
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                when {
                    state.isRunning -> {
                        Text(
                            text = state.progressText(text),
                            style = TextStyle(fontFeatureSettings = "tnum"),
                            color = colors.textSecondary,
                            fontSize = 13.sp,
                        )
                        LinearProgressIndicator(
                            progress = { if (state.total > 0) state.done.toFloat() / state.total else 0f },
                            modifier = Modifier.fillMaxWidth(),
                            color = colors.accent,
                            trackColor = colors.borderSubtle,
                        )
                    }
                    finished -> ImportResult(state)
                    else -> {
                        Text(text.hint, color = colors.textSecondary, fontSize = 13.sp)
                        OutlinedTextField(
                            value = ui.link,
                            onValueChange = onLinkChange,
                            label = { Text(text.linkLabel) },
                            singleLine = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                            isError = ui.notALink,
                        )
                        if (ui.notALink) Text(text.notALink, color = colors.errorText, fontSize = 13.sp)
                        if (state.phase == ImportPhase.FAILED) Text(text.failed, color = colors.errorText, fontSize = 13.sp)
                    }
                }
                if (state.heldBack) AllowBackground()
            }
        },
        confirmButton = {
            when {
                state.isRunning -> TextButton(onClick = onStop) { Text(text.stop, color = colors.textSecondary) }
                finished -> if (state.found > 0 && !state.oneSong) {
                    TextButton(onClick = onOpenPlaylist) { Text(text.openPlaylist, color = colors.accent) }
                }
                else -> TextButton(onClick = onStart, enabled = ui.link.isNotBlank()) {
                    Text(text.start, color = if (ui.link.isNotBlank()) colors.accent else colors.textTertiary)
                }
            }
        },
        dismissButton = {
            TextButton(onClick = onClose) {
                Text(if (state.isRunning) text.hide else strings.close, color = colors.textSecondary)
            }
        },
    )
}

@Composable
private fun AllowBackground() {
    val context = LocalContext.current
    val colors = NatkiTheme.colors
    val text = NatkiTheme.strings.importLink
    var granted by remember { mutableStateOf(BackgroundPermission.isGranted(context)) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        granted = BackgroundPermission.isGranted(context)
    }
    if (granted) return
    Column {
        Text(text.heldBack, color = colors.textSecondary, fontSize = 13.sp)
        TextButton(
            onClick = { ask.launch(BackgroundPermission.request(context)) },
            contentPadding = PaddingValues(0.dp),
        ) {
            Text(text.allowBackground, color = colors.accent)
        }
    }
}

@Composable
private fun ImportResult(state: ImportState) {
    val colors = NatkiTheme.colors
    val text = NatkiTheme.strings.importLink
    Text(
        text = state.resultText(text),
        color = colors.textPrimary,
        fontSize = 14.sp,
    )
    if (state.cutShort) Text(text.cutShort, color = colors.textSecondary, fontSize = 13.sp)
    if (state.missing.isNotEmpty()) {
        ImportSongs(text.missing(state.missing.size), state.missing.map { "${it.title} · ${it.artist}" })
    }
    if (state.doubtful.isNotEmpty()) {
        ImportSongs(text.doubtful(state.doubtful.size), state.doubtful.map { "${it.found.title} · ${it.found.artist}" })
    }
}

@Composable
private fun ImportSongs(heading: String, songs: List<String>) {
    val colors = NatkiTheme.colors
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(heading, color = colors.textPrimary, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
        songs.forEach { Text(it, color = colors.textSecondary, fontSize = 12.sp) }
    }
}
