package app.natki.mobile.ui.components

import androidx.annotation.DrawableRes
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.ui.Glyph
import app.natki.mobile.ui.NatkiPill
import app.natki.mobile.ui.PillTone
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography

/** A menu or a list of choices. The content gets a way to close it that does its work at once. */
@Composable
fun NatkiSheet(
    onDismiss: () -> Unit,
    title: String? = null,
    detail: String? = null,
    content: @Composable ColumnScope.(close: (() -> Unit) -> Unit) -> Unit,
) {
    Overlay(OverlayPlace.BOTTOM, title, onDismiss) {
        val colors = NatkiTheme.colors
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Box(Modifier.padding(vertical = 10.dp).size(width = 36.dp, height = 4.dp).clip(CircleShape).background(colors.surfaceHover))
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 12.dp)
                    .padding(bottom = 12.dp),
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
                    onDismiss()
                }
            }
        }
    }
}

/** A few short choices, right at the button that asks for them. Anything longer, or with pictures, is a [NatkiSheet]. */
@Composable
fun NatkiMenu(onDismiss: () -> Unit, title: String, content: @Composable ColumnScope.(close: (() -> Unit) -> Unit) -> Unit) {
    Overlay(OverlayPlace.BESIDE, title, onDismiss) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(vertical = 6.dp)) {
            content { work ->
                work()
                onDismiss()
            }
        }
    }
}

/** Between two groups of choices in a menu. */
@Composable
fun MenuDivider() {
    Box(Modifier.padding(horizontal = 16.dp, vertical = 6.dp).fillMaxWidth().height(1.dp).background(NatkiTheme.colors.borderSubtle))
}

/** Rows that belong together share one card. */
@Composable
fun SheetGroup(content: @Composable ColumnScope.() -> Unit) {
    val colors = NatkiTheme.colors
    val shape = RoundedCornerShape(18.dp)
    Column(
        modifier = Modifier.fillMaxWidth().clip(shape).background(colors.onGlass).border(1.dp, colors.borderSubtle, shape),
        content = content,
    )
}

/** [isDown] belongs to an order that can be turned around: which way it runs now. */
@Composable
fun SheetRow(
    @DrawableRes icon: Int?,
    label: String,
    onClick: () -> Unit,
    badge: String? = null,
    isOn: Boolean = false,
    danger: Boolean = false,
    isDown: Boolean? = null,
    enabled: Boolean = true,
) {
    val colors = NatkiTheme.colors
    val tint = if (danger) colors.errorText else colors.textPrimary
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .alpha(if (enabled) 1f else 0.45f)
            .clickable(enabled = enabled, onClick = onClick)
            .heightIn(min = 50.dp)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        if (icon != null) Glyph(icon, null, tint.copy(alpha = 0.85f), 18.dp)
        Text(label, color = tint, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        if (badge != null) Badge(badge, isOn)
        if (isOn && isDown != null) Glyph(R.drawable.ic_arrow_left, null, colors.accent, 15.dp, Modifier.rotate(if (isDown) -90f else 90f))
        if (isOn && badge == null) Glyph(R.drawable.ic_check, null, colors.accent, 16.dp)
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

/** Cards beside each other, all as high as the one with the most words. */
@Composable
fun SheetCards(cards: @Composable RowScope.() -> Unit) =
    Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(8.dp), content = cards)

/** One of the headline actions a menu leads with, in [SheetCards]. */
@Composable
fun RowScope.SheetCard(
    @DrawableRes icon: Int,
    label: String,
    enabled: Boolean = true,
    isActive: Boolean = false,
    progress: Float? = null,
    onClick: () -> Unit,
) {
    val colors = NatkiTheme.colors
    val shape = RoundedCornerShape(18.dp)
    val press = rememberPress(0.96f)
    Column(
        modifier = Modifier
            .weight(1f)
            .fillMaxHeight()
            .heightIn(min = 84.dp)
            .then(if (enabled) press.modifier else Modifier)
            .alpha(if (enabled || isActive) 1f else 0.45f)
            .clip(shape)
            .background(if (isActive) colors.pillActive else colors.onGlass)
            .border(1.dp, if (isActive) colors.accent.copy(alpha = 0.24f) else colors.borderSubtle, shape)
            .clickable(press.source, LocalIndication.current, enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(14.dp),
        verticalArrangement = Arrangement.SpaceBetween,
    ) {
        if (progress != null) {
            CircularProgressIndicator(
                progress = { progress },
                color = colors.accent,
                trackColor = colors.borderSubtle,
                strokeWidth = 2.dp,
                modifier = Modifier.size(20.dp),
            )
        } else {
            Glyph(icon, null, if (isActive) colors.accent else colors.textPrimary, 20.dp)
        }
        Text(label, color = colors.textPrimary, fontSize = 14.5.sp, fontWeight = FontWeight.Bold, maxLines = 2, overflow = TextOverflow.Ellipsis)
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
) = NatkiDialog(
    title = title,
    onDismiss = onDismiss,
    buttons = {
        NatkiPill(onClick = onDismiss, label = dismiss)
        if (confirm != null) {
            NatkiPill(onClick = onConfirm, label = confirm, tone = if (danger) PillTone.DANGER else PillTone.MAIN, enabled = confirmEnabled)
        }
    },
    content = content,
)

/** The same with [buttons] of its own, for when closing it isn't one of the answers. */
@Composable
fun NatkiDialog(title: String, onDismiss: () -> Unit, buttons: @Composable RowScope.() -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val colors = NatkiTheme.colors
    Overlay(OverlayPlace.MIDDLE, title, onDismiss) {
        Column(modifier = Modifier.fillMaxWidth().padding(20.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Text(title, style = NatkiTypography.display(19f, colors.textPrimary))
            Column(
                modifier = Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(12.dp),
                content = content,
            )
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End), content = buttons)
        }
    }
}
