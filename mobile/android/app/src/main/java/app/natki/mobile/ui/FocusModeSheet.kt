package app.natki.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.natki.mobile.R
import app.natki.mobile.playback.FocusPreset
import app.natki.mobile.playback.FocusTimerUiState
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import app.natki.mobile.ui.theme.formatDurationMs

/** A timer to work by. The music keeps its controls in the player under this sheet. */
@Composable
fun FocusModeSheet(
    timer: FocusTimerUiState,
    onDismiss: () -> Unit,
    onSelectPreset: (FocusPreset) -> Unit,
    onToggleTimer: () -> Unit,
    onResetTimer: () -> Unit,
    onAutoPauseChange: (Boolean) -> Unit,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val done = timer.completedSessions.takeIf { it > 0 }?.let(strings.focusSessionsDone)
    NatkiSheet(onDismiss, title = strings.focusTitle, detail = done) {
        Text(
            text = formatDurationMs(timer.remainingMs),
            style = NatkiTypography.mono(58f, colors.textPrimary, FontWeight.SemiBold),
            modifier = Modifier.align(Alignment.CenterHorizontally).padding(vertical = 14.dp),
        )
        NatkiDropletSegmentedBar(
            items = FocusPreset.entries,
            selected = timer.preset,
            onSelect = onSelectPreset,
            label = { preset ->
                when (preset) {
                    FocusPreset.FOCUS_25 -> strings.focusPreset25
                    FocusPreset.DEEP_50 -> strings.focusPreset50
                    FocusPreset.BREAK_5 -> strings.focusPreset5
                }
            },
        )
        Row(modifier = Modifier.padding(vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            HeroPill(
                label = if (timer.isRunning) strings.focusPause else strings.focusStart,
                icon = if (timer.isRunning) R.drawable.ic_pause else R.drawable.ic_play,
                onClick = onToggleTimer,
                modifier = Modifier.weight(1f),
            )
            CircleAction(R.drawable.ic_undo, strings.focusReset, onResetTimer)
        }
        SheetGroup {
            SettingToggleRow(null, strings.focusAutoPause, strings.focusAutoPauseDesc, timer.autoPauseOnEnd, onAutoPauseChange)
        }
    }
}
