package app.natki.mobile.ui.components

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.ui.Glyph
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlinx.coroutines.delay
import kotlin.math.abs

enum class ToastTone {
    INFO,
    WARN,
    ERROR,
}

data class ToastEvent(
    val id: Long,
    val message: String,
    val tone: ToastTone = ToastTone.INFO,
    val actionLabel: String? = null,
    val onAction: (() -> Unit)? = null,
)

/** Lets a message go after a while, wherever it is being shown. */
@Composable
fun ToastTimer(toast: ToastEvent?, onDismiss: () -> Unit) {
    LaunchedEffect(toast?.id) {
        if (toast != null) {
            delay(if (toast.actionLabel != null) 5_500L else 3_200L)
            onDismiss()
        }
    }
}

/**
 * A message in the island: whatever it sits in makes room for it and closes again. The glyph alone carries the tone,
 * there may be one action, and a swipe sends it away.
 */
@Composable
fun NatkiToastHost(toast: ToastEvent?, onDismiss: () -> Unit, modifier: Modifier = Modifier) {
    val calm = NatkiTheme.reduceMotion
    // The words stay readable while the room for them closes
    var last by remember { mutableStateOf(toast) }
    if (toast != null) last = toast
    AnimatedVisibility(
        visible = toast != null,
        // BAY_OPEN and BAY_CLOSE in native/src/shell/island.rs
        enter = if (calm) EnterTransition.None else fadeIn(tween(NatkiMotion.TOAST_OPEN_MS)) + expandVertically(spring(0.88f, 380f), Alignment.Bottom),
        exit = if (calm) ExitTransition.None else fadeOut(tween(NatkiMotion.MICRO_MS)) + shrinkVertically(spring(0.96f, 760f), Alignment.Bottom),
        modifier = modifier,
    ) { last?.let { ToastRow(it, onDismiss) } }
}

@Composable
private fun ToastRow(toast: ToastEvent, onDismiss: () -> Unit) {
    val colors = NatkiTheme.colors
    val tint = when (toast.tone) {
        ToastTone.INFO -> colors.textPrimary
        ToastTone.WARN -> colors.warnText
        ToastTone.ERROR -> colors.errorText
    }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .semantics { liveRegion = LiveRegionMode.Polite }
            .pointerInput(toast.id) {
                detectHorizontalDragGestures { _, dragAmount -> if (kotlin.math.abs(dragAmount) > 22f) onDismiss() }
            }
            .padding(start = 18.dp, end = 10.dp)
            .heightIn(min = 48.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Glyph(R.drawable.ic_info, null, tint, 16.dp)
        Text(
            text = toast.message,
            color = colors.textPrimary,
            fontSize = 13.sp,
            lineHeight = 17.sp,
            maxLines = 3,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).padding(vertical = 10.dp),
        )
        val act = toast.onAction
        if (toast.actionLabel != null && act != null) {
            Box(
                modifier = Modifier
                    .heightIn(min = 48.dp)
                    .clip(CircleShape)
                    .clickable {
                        onDismiss()
                        act()
                    }
                    .padding(horizontal = 12.dp),
                contentAlignment = Alignment.Center,
            ) { Text(toast.actionLabel, color = colors.accent, fontSize = 13.sp, fontWeight = FontWeight.Bold) }
        }
    }
}
