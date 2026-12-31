package app.natki.mobile.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import app.natki.mobile.playback.SleepTimerOption
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.formatDurationMs

@Composable
fun SleepTimerSheet(
    activeOption: SleepTimerOption,
    remainingMs: Long?,
    onSelect: (SleepTimerOption) -> Unit,
    onDismiss: () -> Unit,
) {
    val strings = NatkiTheme.strings
    val options = listOf(
        SleepTimerOption.OFF to strings.sleepOff,
        SleepTimerOption.MIN_15 to strings.sleep15Min,
        SleepTimerOption.MIN_30 to strings.sleep30Min,
        SleepTimerOption.MIN_45 to strings.sleep45Min,
        SleepTimerOption.MIN_60 to strings.sleep60Min,
        SleepTimerOption.END_OF_TRACK to strings.sleepEndOfTrack,
    )
    val left = remainingMs?.takeIf { it > 0L }?.let { strings.sleepRemainingLabel(formatDurationMs(it)) }
    NatkiSheet(onDismiss, title = strings.sleepTimer, detail = left) { close ->
        SheetGroup {
            options.forEach { (option, label) ->
                SheetRow(icon = null, label = label, onClick = { close { onSelect(option) } }, isOn = option == activeOption)
            }
        }
    }
}
