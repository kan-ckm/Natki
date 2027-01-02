package app.natki.mobile.ui

import androidx.annotation.DrawableRes
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.indication
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.ui.components.Swap
import app.natki.mobile.ui.components.glassButton
import app.natki.mobile.ui.components.rememberPress
import app.natki.mobile.ui.theme.NatkiTheme

/** One thing that can be done with everything that is chosen. */
class ChosenTool(@DrawableRes val icon: Int, val label: String, val enabled: Boolean, val isDanger: Boolean = false, val act: () -> Unit)

/** A page being edited: how much of it is chosen, and what can be done with that. */
class Editing(val count: Int, val tools: List<ChosenTool>, val done: () -> Unit)

/** The dock takes the tools of a page that is being edited, where a thumb gets to them. */
@Stable
class DockPlace {
    var editing by mutableStateOf<Editing?>(null)
        private set
    private var owner: Any? = null

    internal fun take(by: Any, now: Editing) {
        owner = by
        editing = now
    }

    /** Another page may have taken it in the meantime. */
    internal fun leave(by: Any) {
        if (owner !== by) return
        owner = null
        editing = null
    }
}

val LocalDockPlace = staticCompositionLocalOf { DockPlace() }

/** Null while the page isn't being edited, or can't be seen. */
@Composable
fun EditsInDock(editing: Editing?) {
    val place = LocalDockPlace.current
    val page = remember { Any() }
    SideEffect { if (editing == null) place.leave(page) else place.take(page, editing) }
    DisposableEffect(place) { onDispose { place.leave(page) } }
}

/** Stands in the dock where the song that plays is otherwise. What was edited is saved already, so it ends with a word, and choosing with a cross. */
@Composable
fun ChosenBar(count: Int, tools: List<ChosenTool>, isEditing: Boolean, modifier: Modifier = Modifier, leave: () -> Unit) {
    val strings = NatkiTheme.strings
    Row(modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        if (isEditing) Spacer(Modifier.width(10.dp)) else GlyphButton(R.drawable.ic_close, strings.close, leave, size = 16.dp)
        Swap(count, Modifier.weight(1f).padding(end = 4.dp).semantics { liveRegion = LiveRegionMode.Polite }, align = Alignment.CenterStart) {
            Text(
                text = strings.screens.chosen(it),
                color = NatkiTheme.colors.textPrimary,
                fontSize = 14.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        tools.forEach { ToolDisc(it) }
        if (isEditing) NatkiPill(leave, Modifier.padding(start = 6.dp, end = 6.dp), label = strings.screens.done, tone = PillTone.MAIN)
    }
}

@Composable
private fun ToolDisc(tool: ChosenTool) {
    val colors = NatkiTheme.colors
    val press = rememberPress(0.88f)
    Box(
        modifier = Modifier
            .size(width = 44.dp, height = 48.dp)
            .alpha(if (tool.enabled) 1f else 0.38f)
            .clickable(press.source, indication = null, enabled = tool.enabled, role = Role.Button, onClick = tool.act),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = press.modifier
                .size(38.dp)
                .then(if (tool.isDanger) Modifier.clip(CircleShape).background(colors.errorSurface) else Modifier.glassButton(CircleShape))
                .indication(press.source, LocalIndication.current),
            contentAlignment = Alignment.Center,
        ) { Glyph(tool.icon, tool.label, if (tool.isDanger) colors.errorText else colors.textPrimary, 16.dp) }
    }
}
