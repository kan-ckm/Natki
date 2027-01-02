package app.natki.mobile.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.LyricSize
import app.natki.mobile.core.LyricsPrefs
import app.natki.mobile.core.Track
import app.natki.mobile.ui.components.DragHandle
import app.natki.mobile.ui.components.Keyed
import app.natki.mobile.ui.components.RowOrder
import app.natki.mobile.ui.components.canBlur
import app.natki.mobile.ui.components.draggedRow
import app.natki.mobile.ui.components.rememberRowOrder
import app.natki.mobile.ui.components.stepsAside
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme

/** How lyrics look, whose they are, and what to do about the ones of the song that is playing. */
@Composable
fun LyricsSettings(prefs: LyricsPrefs, playing: Track?, allSources: List<String>, onChange: (LyricsPrefs) -> Unit, openOptions: (Track) -> Unit) {
    val strings = NatkiTheme.strings
    val words = strings.screens.settings
    val list = rememberLazyListState()
    var showsSources by rememberSaveable { mutableStateOf(false) }
    val sources = prefs.sources
    val names = remember(sources.order, allSources) { sources.arranged(allSources) }
    val order = rememberRowOrder(names, { all -> all.map { Keyed(it, it) } }, list) { from, to ->
        onChange(prefs.copy(sources = sources.copy(order = names.toMutableList().apply { add(to, removeAt(from)) })))
    }
    val on = sources.on(allSources)
    LazyColumn(
        state = list,
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = PAGE_EDGE, end = PAGE_EDGE, top = 8.dp, bottom = DOCK_ROOM),
    ) {
        item("look") {
            Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                SettingPicture { LyricsPicture(prefs) }
                val rows = buildList<@Composable () -> Unit> {
                    add {
                        SettingChoiceRow(R.drawable.ic_text_size, words.textSize, LyricSize.entries, prefs.size, { onChange(prefs.copy(size = it)) }) { sizeLabel(it, strings) }
                    }
                    if (canBlur) add { SettingToggleRow(R.drawable.ic_soft_lines, words.softLines, null, prefs.softLines) { onChange(prefs.copy(softLines = it)) } }
                    add { SettingToggleRow(R.drawable.ic_translate, words.readings, null, prefs.readings) { onChange(prefs.copy(readings = it)) } }
                }
                SettingsGroup(*rows.toTypedArray())
                if (playing != null) {
                    SettingsGroup({
                        CoverRow(
                            title = playing.title,
                            detail = strings.screens.lyricsOptions,
                            modifier = Modifier.padding(6.dp),
                            onClick = { openOptions(playing) },
                            trailing = { Glyph(R.drawable.ic_chevron, null, NatkiTheme.colors.textTertiary, 16.dp, Modifier.padding(end = 8.dp)) },
                        ) { ArtworkBox(url = playing.thumbnail, size = 44.dp, cornerRadius = 8.dp) }
                    })
                }
                val turn by animateFloatAsState(if (showsSources) 90f else 0f, tween(if (NatkiTheme.reduceMotion) 0 else NatkiMotion.TOGGLE_MS), label = "sources")
                SettingsGroup({
                    SettingRow(R.drawable.ic_lyrics, strings.lyricsSourceLabel, Modifier.clickable { showsSources = !showsSources }, words.sourcesOn(on.size)) {
                        Glyph(R.drawable.ic_chevron, null, NatkiTheme.colors.textTertiary, 16.dp, Modifier.graphicsLayer { rotationZ = turn })
                    }
                })
            }
        }
        if (showsSources) {
            item("order") {
                Box(stepsAside().padding(top = 8.dp, bottom = 4.dp)) {
                    SettingsGroup({
                        SettingToggleRow(R.drawable.ic_list, words.ownOrder, null, sources.inOrder) { onChange(prefs.copy(sources = sources.copy(inOrder = it))) }
                    })
                }
            }
            items(order.rows, key = { it.key }) { row ->
                val isOn = row.item !in sources.off
                // The last one stays on, without any there would be no lyrics at all
                SourceRow(row, order, isOn, canChange = !isOn || on.size > 1, isOrdered = sources.inOrder) {
                    onChange(prefs.copy(sources = sources.copy(off = if (it) sources.off - row.item else sources.off + row.item)))
                }
            }
        }
    }
}

@Composable
private fun LazyItemScope.SourceRow(row: Keyed<String>, order: RowOrder<String>, isOn: Boolean, canChange: Boolean, isOrdered: Boolean, onChange: (Boolean) -> Unit) {
    val colors = NatkiTheme.colors
    Row(
        modifier = (if (isOrdered) draggedRow(order, row.key) else stepsAside().fillMaxWidth())
            .toggleable(value = isOn, enabled = canChange, role = Role.Switch, onValueChange = onChange)
            .heightIn(min = 52.dp)
            .padding(start = 14.dp, end = if (isOrdered) 0.dp else 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(
            text = row.item,
            color = if (isOn) colors.textPrimary else colors.textTertiary,
            fontSize = 14.5.sp,
            fontWeight = FontWeight.Medium,
            modifier = Modifier.weight(1f),
        )
        NatkiSwitch(isOn)
        if (isOrdered) DragHandle(order, row.key)
    }
}
