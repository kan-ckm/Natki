package app.natki.mobile.ui

import androidx.annotation.DrawableRes
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.theme.NatkiTheme
import kotlinx.coroutines.delay

/** The name of the setting that was searched for, on the page it is on. */
val LocalSoughtSetting = compositionLocalOf<String?> { null }

/** Scrolls to the row that was searched for and lights it up for a moment, so it is found among the others. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun Modifier.showsItself(title: String): Modifier {
    if (LocalSoughtSetting.current != title) return this
    val colors = NatkiTheme.colors
    val bring = remember { BringIntoViewRequester() }
    val light = remember { Animatable(0f) }
    LaunchedEffect(Unit) {
        // The page is still opening
        delay(260)
        bring.bringIntoView()
        light.animateTo(1f, tween(180))
        delay(700)
        light.animateTo(0f, tween(600))
    }
    return bringIntoViewRequester(bring).drawBehind { drawRect(colors.accent, alpha = light.value * 0.18f) }
}

/** Settings that belong together, one card with a line between them. */
@Composable
fun SettingsGroup(vararg rows: @Composable () -> Unit) {
    val colors = NatkiTheme.colors
    val shape = RoundedCornerShape(20.dp)
    Column(modifier = Modifier.fillMaxWidth().clip(shape).background(colors.surface).border(1.dp, colors.borderSubtle, shape)) {
        rows.forEachIndexed { index, row ->
            if (index > 0) HorizontalDivider(color = colors.borderSubtle)
            row()
        }
    }
}

@Composable
fun SettingRow(
    @DrawableRes icon: Int?,
    title: String,
    modifier: Modifier = Modifier,
    note: String? = null,
    noteColor: Color = NatkiTheme.colors.textSecondary,
    trailing: @Composable () -> Unit = {},
) {
    val colors = NatkiTheme.colors
    Row(
        modifier = Modifier.showsItself(title).then(modifier).fillMaxWidth().heightIn(min = 60.dp).padding(horizontal = 14.dp, vertical = 11.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (icon != null) {
            Box(modifier = Modifier.size(34.dp).clip(CircleShape).background(colors.surfaceHover), contentAlignment = Alignment.Center) {
                Glyph(icon, null, colors.textPrimary, 15.dp)
            }
        }
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Text(title, color = colors.textPrimary, fontSize = 14.5.sp, fontWeight = FontWeight.Bold)
            if (note != null) Text(note, color = noteColor, fontSize = 12.5.sp, lineHeight = 17.sp)
        }
        trailing()
    }
}

@Composable
fun SettingToggleRow(
    @DrawableRes icon: Int?,
    title: String,
    note: String?,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    SettingRow(
        icon = icon,
        title = title,
        modifier = Modifier.toggleable(value = checked, role = Role.Switch, onValueChange = onCheckedChange),
        note = note,
    ) { NatkiSwitch(checked) }
}

/** One of a few choices, under its name because they rarely fit next to it. */
@Composable
fun <T> SettingChoiceRow(@DrawableRes icon: Int?, title: String, items: List<T>, selected: T, onSelect: (T) -> Unit, label: (T) -> String) {
    Column {
        SettingRow(icon, title)
        NatkiDropletSegmentedBar(
            items = items,
            selected = selected,
            onSelect = onSelect,
            label = label,
            modifier = Modifier.padding(horizontal = 14.dp).padding(bottom = 14.dp),
        )
    }
}
