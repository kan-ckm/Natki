package app.natki.mobile.ui.components

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ErrorOutline
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.outlined.WarningAmber
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlinx.coroutines.delay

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

/**
 * Apple HIG capsule toast: neutral translucent glass surface with a bare glyph
 * (warn/error tint only on the glyph itself), optional 1-tap action, swipe to dismiss.
 */
@Composable
fun NatkiToastHost(
    toast: ToastEvent?,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = NatkiTheme.colors
    val reduceMotion = NatkiTheme.reduceMotion

    LaunchedEffect(toast?.id) {
        if (toast != null) {
            delay(if (toast.actionLabel != null) 5_500L else 3_200L)
            onDismiss()
        }
    }

    val openMs = if (reduceMotion) 0 else NatkiMotion.TOAST_OPEN_MS
    val closeMs = if (reduceMotion) 0 else NatkiMotion.TOAST_CLOSE_MS

    AnimatedVisibility(
        visible = toast != null,
        enter = fadeIn(tween(openMs, easing = NatkiMotion.IosEasing)) +
            slideInVertically(tween(openMs, easing = NatkiMotion.IosEasing)) { it / 3 },
        exit = fadeOut(tween(closeMs, easing = NatkiMotion.IosEasing)) +
            slideOutVertically(tween(closeMs, easing = NatkiMotion.IosEasing)) { it / 3 },
        modifier = modifier,
    ) {
        val current = toast ?: return@AnimatedVisibility
        val icon = when (current.tone) {
            ToastTone.INFO -> Icons.Outlined.Info
            ToastTone.WARN -> Icons.Outlined.WarningAmber
            ToastTone.ERROR -> Icons.Outlined.ErrorOutline
        }
        val iconTint = when (current.tone) {
            ToastTone.INFO -> colors.textPrimary
            ToastTone.WARN -> colors.warnText
            ToastTone.ERROR -> colors.errorText
        }
        val shape = RoundedCornerShape(20.dp)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp)
                .clip(shape)
                .background(colors.glassElevated)
                .border(1.dp, colors.borderGlass, shape)
                .pointerInput(current.id) {
                    detectHorizontalDragGestures { _, dragAmount ->
                        if (kotlin.math.abs(dragAmount) > 22f) {
                            onDismiss()
                        }
                    }
                }
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(
                imageVector = icon,
                contentDescription = null,
                tint = iconTint,
                modifier = Modifier.size(16.dp),
            )
            Text(
                text = current.message,
                color = colors.textPrimary,
                fontSize = 13.sp,
                lineHeight = 17.sp,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            if (current.actionLabel != null && current.onAction != null) {
                Text(
                    text = current.actionLabel,
                    color = colors.accent,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier
                        .clip(RoundedCornerShape(10.dp))
                        .clickable {
                            val cb = current.onAction
                            onDismiss()
                            cb()
                        }
                        .padding(horizontal = 8.dp, vertical = 6.dp),
                )
            }
        }
    }
}
