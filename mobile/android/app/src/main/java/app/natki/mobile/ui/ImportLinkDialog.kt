package app.natki.mobile.ui

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.importer.BackgroundPermission
import app.natki.mobile.importer.ImportPhase
import app.natki.mobile.importer.ImportState
import app.natki.mobile.ui.components.NatkiDialog
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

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
    onCheck: (() -> Unit)?,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val text = strings.importLink
    val state = ui.state
    val finished = state.phase == ImportPhase.DONE || state.phase == ImportPhase.STOPPED

    val (action, onAction) = when {
        state.isRunning -> text.stop to onStop
        !finished -> text.start to onStart
        state.found > 0 && !state.oneSong -> text.openPlaylist to onOpenPlaylist
        else -> null to {}
    }
    NatkiDialog(
        title = state.title.ifBlank { text.title },
        onDismiss = onClose,
        confirm = action,
        onConfirm = onAction,
        confirmEnabled = state.isRunning || finished || ui.link.isNotBlank(),
        danger = state.isRunning,
        dismiss = if (state.isRunning) text.hide else strings.close,
    ) {
        when {
            state.isRunning -> {
                Text(state.progressText(text), style = NatkiTypography.mono(12.5f, colors.textSecondary))
                LinearProgressIndicator(
                    progress = { if (state.total > 0) state.done.toFloat() / state.total else 0f },
                    modifier = Modifier.fillMaxWidth(),
                    color = colors.accent,
                    trackColor = colors.surfaceHover,
                )
            }
            finished -> ImportResult(state, onCheck)
            else -> {
                Text(text.hint, color = colors.textSecondary, fontSize = 14.sp, lineHeight = 20.sp)
                NatkiField(
                    value = ui.link,
                    onValueChange = onLinkChange,
                    placeholder = text.linkLabel,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                )
                if (ui.notALink) Text(text.notALink, color = colors.errorText, fontSize = 13.sp)
                if (state.phase == ImportPhase.FAILED) Text(text.failed, color = colors.errorText, fontSize = 13.sp)
            }
        }
        if (state.heldBack) AllowBackground()
    }
}

@Composable
internal fun AllowBackground() {
    val context = LocalContext.current
    val colors = NatkiTheme.colors
    val text = NatkiTheme.strings.importLink
    var granted by remember { mutableStateOf(BackgroundPermission.isGranted(context)) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        granted = BackgroundPermission.isGranted(context)
    }
    if (granted) return
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(text.heldBack, color = colors.textSecondary, fontSize = 13.sp)
        NatkiPill(onClick = { ask.launch(BackgroundPermission.request(context)) }, label = text.allowBackground)
    }
}

@Composable
private fun ImportResult(state: ImportState, check: (() -> Unit)?) {
    val colors = NatkiTheme.colors
    val text = NatkiTheme.strings.importLink
    Text(
        text = state.resultText(text),
        color = colors.textPrimary,
        fontSize = 14.sp,
    )
    if (state.cutShort) Text(text.cutShort, color = colors.textSecondary, fontSize = 13.sp)
    val unsure = listOfNotNull(text.missing(state.missing).takeIf { state.missing > 0 }, text.doubtful(state.doubtful).takeIf { state.doubtful > 0 })
    if (unsure.isEmpty()) return
    Text(unsure.joinToString("\n"), color = colors.textSecondary, fontSize = 13.sp, lineHeight = 19.sp)
    if (check != null) NatkiPill(check, label = text.chooseVersion, icon = R.drawable.ic_versions)
}
