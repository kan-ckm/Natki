package app.natki.mobile.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.playback.SleepTimerOption
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.formatDurationMs

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SleepTimerSheet(
    activeOption: SleepTimerOption,
    remainingMs: Long?,
    onSelect: (SleepTimerOption) -> Unit,
    onDismiss: () -> Unit,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val reduceMotion = NatkiTheme.reduceMotion
    val haptics = LocalHapticFeedback.current
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)

    val options = listOf(
        SleepTimerOption.OFF to strings.sleepOff,
        SleepTimerOption.MIN_15 to strings.sleep15Min,
        SleepTimerOption.MIN_30 to strings.sleep30Min,
        SleepTimerOption.MIN_45 to strings.sleep45Min,
        SleepTimerOption.MIN_60 to strings.sleep60Min,
        SleepTimerOption.END_OF_TRACK to strings.sleepEndOfTrack,
    )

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
                .padding(horizontal = 16.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(bottom = 4.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = strings.sleepTimer,
                    color = colors.textPrimary,
                    fontSize = 20.sp,
                    fontWeight = FontWeight.Bold,
                )
                if (remainingMs != null && remainingMs > 0L) {
                    Text(
                        text = strings.sleepRemainingLabel(formatDurationMs(remainingMs)),
                        style = TextStyle(fontFeatureSettings = "tnum"),
                        color = colors.accent,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }

            options.forEach { (option, label) ->
                val isSelected = option == activeOption
                val animMs = if (reduceMotion) 0 else NatkiMotion.TOGGLE_MS
                val bg by animateColorAsState(
                    targetValue = if (isSelected) colors.pillActive else colors.surface,
                    animationSpec = tween(animMs, easing = NatkiMotion.IosEasing),
                    label = "sleepRowBg",
                )
                val border by animateColorAsState(
                    targetValue = if (isSelected) colors.borderGlass else colors.borderSubtle,
                    animationSpec = tween(animMs, easing = NatkiMotion.IosEasing),
                    label = "sleepRowBorder",
                )
                val textColor by animateColorAsState(
                    targetValue = if (isSelected) colors.accent else colors.textPrimary,
                    animationSpec = tween(animMs, easing = NatkiMotion.IosEasing),
                    label = "sleepRowText",
                )
                val shape = RoundedCornerShape(14.dp)
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = 50.dp)
                        .clip(shape)
                        .background(bg)
                        .border(1.dp, border, shape)
                        .clickable {
                            haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                            onSelect(option)
                            onDismiss()
                        }
                        .padding(horizontal = 16.dp, vertical = 12.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = label,
                        color = textColor,
                        fontSize = 15.sp,
                        fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Medium,
                    )
                    if (isSelected) {
                        Icon(
                            imageVector = Icons.Outlined.Check,
                            contentDescription = null,
                            tint = colors.accent,
                            modifier = Modifier.size(18.dp),
                        )
                    } else {
                        Box(modifier = Modifier.size(18.dp).background(Color.Transparent))
                    }
                }
            }
        }
    }
}
