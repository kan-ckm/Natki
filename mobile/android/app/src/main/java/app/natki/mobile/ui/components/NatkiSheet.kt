package app.natki.mobile.ui.components

import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import app.natki.mobile.R
import app.natki.mobile.ui.Glyph
import app.natki.mobile.ui.NatkiPill
import app.natki.mobile.ui.PillTone
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import kotlinx.coroutines.launch

/** Everything that opens from the bottom. The content gets a way to slide it shut again, which does its work at once. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NatkiSheet(
    onDismiss: () -> Unit,
    title: String? = null,
    detail: String? = null,
    content: @Composable ColumnScope.(close: (() -> Unit) -> Unit) -> Unit,
) {
    val colors = NatkiTheme.colors
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = state,
        modifier = Modifier.statusBarsPadding(),
        containerColor = colors.panel,
        contentColor = colors.textPrimary,
        scrimColor = colors.artworkScrim.copy(alpha = 0.6f),
        shape = RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp),
        dragHandle = {
            Box(
                modifier = Modifier
                    .padding(vertical = 10.dp)
                    .size(width = 36.dp, height = 4.dp)
                    .clip(CircleShape)
                    .background(colors.surfaceHover),
            )
        },
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 12.dp)
                .padding(bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (title != null) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp).padding(bottom = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(title, style = NatkiTypography.display(20f, colors.textPrimary), modifier = Modifier.weight(1f))
                    if (detail != null) Text(detail, style = NatkiTypography.mono(12f, colors.textSecondary))
                }
            }
            content { work ->
                work()
                scope.launch { state.hide() }.invokeOnCompletion { onDismiss() }
            }
        }
    }
}

/** Rows that belong together share one card. */
@Composable
fun SheetGroup(content: @Composable ColumnScope.() -> Unit) {
    Column(modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(18.dp)).background(NatkiTheme.colors.surface), content = content)
}

@Composable
fun SheetRow(
    @DrawableRes icon: Int?,
    label: String,
    onClick: () -> Unit,
    badge: String? = null,
    isOn: Boolean = false,
    danger: Boolean = false,
) {
    val colors = NatkiTheme.colors
    val tint = if (danger) colors.errorText else colors.textPrimary
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .heightIn(min = 50.dp)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        if (icon != null) Glyph(icon, null, tint.copy(alpha = 0.85f), 18.dp)
        Text(label, color = tint, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        if (badge != null) Badge(badge, isOn) else if (isOn) Glyph(R.drawable.ic_check, null, colors.accent, 16.dp)
    }
}

@Composable
private fun Badge(text: String, isOn: Boolean) {
    val colors = NatkiTheme.colors
    Text(
        text = text,
        style = NatkiTypography.mono(11.5f, if (isOn) colors.accentInk else colors.textSecondary),
        modifier = Modifier
            .clip(CircleShape)
            .background(if (isOn) colors.accent else colors.surfaceHover)
            .padding(horizontal = 9.dp, vertical = 4.dp),
    )
}

/** The two actions a menu leads with. */
@Composable
fun RowScope.SheetCard(@DrawableRes icon: Int, label: String, enabled: Boolean = true, onClick: () -> Unit) {
    val colors = NatkiTheme.colors
    Column(
        modifier = Modifier
            .weight(1f)
            .alpha(if (enabled) 1f else 0.45f)
            .clip(RoundedCornerShape(18.dp))
            .background(colors.surface)
            .clickable(enabled = enabled, onClick = onClick)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Glyph(icon, null, colors.textPrimary, 19.dp)
        Text(label, color = colors.textPrimary, fontSize = 15.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** A question in the middle of the screen, with the answer that goes on at the end. Without [confirm] it can only be closed. */
@Composable
fun NatkiDialog(
    title: String,
    onDismiss: () -> Unit,
    confirm: String? = null,
    onConfirm: () -> Unit = {},
    confirmEnabled: Boolean = true,
    danger: Boolean = false,
    dismiss: String = NatkiTheme.strings.cancel,
    content: @Composable ColumnScope.() -> Unit,
) {
    val colors = NatkiTheme.colors
    val shape = RoundedCornerShape(24.dp)
    Dialog(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .imePadding()
                .clip(shape)
                .background(colors.panel)
                .border(1.dp, colors.borderGlass, shape)
                .padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(title, style = NatkiTypography.display(19f, colors.textPrimary))
            Column(
                modifier = Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(12.dp),
                content = content,
            )
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
                NatkiPill(onClick = onDismiss, label = dismiss)
                if (confirm != null) {
                    NatkiPill(onClick = onConfirm, label = confirm, tone = if (danger) PillTone.DANGER else PillTone.MAIN, enabled = confirmEnabled)
                }
            }
        }
    }
}
