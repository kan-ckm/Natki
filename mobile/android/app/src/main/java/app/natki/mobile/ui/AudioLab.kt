package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.Crossfeed
import app.natki.mobile.core.EqPrefs
import app.natki.mobile.core.EqPreset
import app.natki.mobile.core.LoudnessPrefs
import app.natki.mobile.core.OrbitPrefs
import app.natki.mobile.core.OrbitPreset
import app.natki.mobile.core.RoomPrefs
import app.natki.mobile.core.RoomPreset
import app.natki.mobile.core.SoundPrefs
import app.natki.mobile.core.StereoPrefs
import app.natki.mobile.i18n.SoundStrings
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.components.Swap
import app.natki.mobile.ui.components.rememberPress
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt

enum class LabTool { EQUALIZER, ORBIT, ROOM, STEREO, LOUDNESS }

internal fun labTitle(tool: LabTool, words: SoundStrings): String = when (tool) {
    LabTool.EQUALIZER -> words.equalizer
    LabTool.ORBIT -> words.orbit
    LabTool.ROOM -> words.room
    LabTool.STEREO -> words.stereo
    LabTool.LOUDNESS -> words.loudness
}

private fun isOn(tool: LabTool, sound: SoundPrefs): Boolean = when (tool) {
    LabTool.EQUALIZER -> sound.eq.isOn
    LabTool.ORBIT -> sound.orbit.isOn
    LabTool.ROOM -> sound.room.isOn
    LabTool.STEREO -> !sound.stereo.isPlain
    LabTool.LOUDNESS -> sound.loudness.isOn
}

private fun labNote(tool: LabTool, sound: SoundPrefs, words: SoundStrings): String = when {
    !isOn(tool, sound) -> words.off
    tool == LabTool.EQUALIZER -> eqLabel(sound.eq, words)
    tool == LabTool.ORBIT -> sound.orbit.preset?.let(words.orbitPreset) ?: words.ownMix
    tool == LabTool.ROOM -> sound.room.preset?.let(words.roomPreset) ?: words.ownMix
    tool == LabTool.LOUDNESS -> "+${decibels(sound.loudness.boostDb)}"
    sound.stereo.mono -> words.mono
    sound.stereo.crossfeed != Crossfeed.OFF && sound.stereo == StereoPrefs(sound.stereo.crossfeed) -> "Crossfeed"
    else -> words.ownMix
}

/** What is on, by name, or null for the sound as it is. */
internal fun SoundPrefs.label(words: SoundStrings): String? = LabTool.entries.filter { isOn(it, this) }.joinToString(" · ") { labTitle(it, words) }.ifEmpty { null }

/** One card for each thing that can be done to the sound, showing what it does to it right now. */
@Composable
fun LabCards(lab: Lab, open: (LabTool) -> Unit, openTuning: () -> Unit) {
    val prefs = lab.now
    val sound = lab.sound
    val words = NatkiTheme.strings.screens.settings.sound
    val live = rememberLabLive(sound)
    val cards = buildList<@Composable (Modifier) -> Unit> {
        LabTool.entries.forEach { tool ->
            add { modifier ->
                LabCard(labTitle(tool, words), labNote(tool, prefs, words), isOn(tool, prefs), { open(tool) }, modifier) {
                    val whole = Modifier.fillMaxSize()
                    when (tool) {
                        LabTool.EQUALIZER -> EqPicture(prefs.eq, live, whole)
                        LabTool.ORBIT -> OrbitPicture(prefs.orbit, live, sound.song, whole)
                        LabTool.ROOM -> RoomPicture(prefs.room, live, whole)
                        LabTool.STEREO -> StereoPicture(prefs.stereo, live, whole)
                        LabTool.LOUDNESS -> LoudnessPicture(prefs.loudness, live, whole)
                    }
                }
            }
        }
        if (sound.song != null) add { modifier ->
            val tuning = LocalPersonal.current.tuning(sound.song.id)
            LabCard(words.tuning, tuning.label() ?: words.normal, !tuning.isUsualTempo, openTuning, modifier) { TuningPicture(tuning, live, Modifier.fillMaxSize()) }
        }
    }
    Column {
        NowHeard(lab, live)
        LabHeading(words.quick)
        MixShelf(lab)
        LabHeading(words.byHand)
        // Set as they are, but the main switch is off
        val shows by animateFloatAsState(if (prefs.isBypassed) 0.45f else 1f, tween(if (NatkiTheme.reduceMotion) 0 else NatkiMotion.TOGGLE_MS), label = "labTools")
        Column(Modifier.graphicsLayer { alpha = shows }, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            // One left over takes all of the row
            cards.chunked(2).forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { row.forEach { it(Modifier.weight(1f)) } }
            }
        }
    }
}

@Composable
private fun Appears(isThere: Boolean, content: @Composable () -> Unit) = AnimatedVisibility(
    visible = isThere,
    enter = fadeIn() + expandVertically(NatkiMotion.makeRoom()),
    exit = fadeOut() + shrinkVertically(NatkiMotion.close()),
) { content() }

@Composable
private fun LabCard(title: String, note: String, isOn: Boolean, onClick: () -> Unit, modifier: Modifier, picture: @Composable () -> Unit) {
    val colors = NatkiTheme.colors
    val press = rememberPress(0.97f)
    val shape = RoundedCornerShape(20.dp)
    val lit by animateFloatAsState(if (isOn) 1f else 0f, tween(if (NatkiTheme.reduceMotion) 0 else NatkiMotion.TOGGLE_MS), label = "labCard")
    Column(
        modifier = modifier
            .showsItself(title)
            .then(press.modifier)
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.accent.copy(alpha = 0.06f + 0.34f * lit), shape)
            .clickable(press.source, indication = null, role = Role.Button, onClick = onClick)
            .padding(8.dp),
    ) {
        Box(Modifier.fillMaxWidth().height(84.dp).clip(RoundedCornerShape(14.dp)).background(colors.canvas.copy(alpha = 0.45f)).padding(10.dp).clearAndSetSemantics {}) { picture() }
        Row(Modifier.padding(start = 6.dp, end = 6.dp, top = 10.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(title, color = colors.textPrimary, fontSize = 14.5.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(note, color = if (isOn) colors.textPrimary else colors.textSecondary, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Box(Modifier.size(7.dp).clip(CircleShape).background(colors.accent.copy(alpha = lit)))
        }
    }
}

/** The lab over whatever is open. Without [start] it shows all of its cards first. */
@Composable
fun LabSheet(start: LabTool?, lab: Lab, openTuning: () -> Unit, onDismiss: () -> Unit) {
    val prefs = lab.now
    val sound = lab.sound
    val change = lab::set
    val words = NatkiTheme.strings.screens.settings.sound
    var tool by remember { mutableStateOf(start) }
    NatkiSheet(onDismiss) {
        // In here, as the sheet has a window of its own that hears the key first
        BackHandler(enabled = start == null && tool != null) { tool = null }
        Swap(tool?.name.orEmpty()) { name ->
            val shown = LabTool.entries.firstOrNull { it.name == name }
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(Modifier.fillMaxWidth().heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically) {
                    if (shown != null && start == null) GlyphButton(R.drawable.ic_arrow_left, NatkiTheme.strings.back, { tool = null })
                    Text(
                        shown?.let { labTitle(it, words) } ?: words.lab,
                        style = NatkiTypography.display(20f, NatkiTheme.colors.textPrimary),
                        modifier = Modifier.weight(1f).padding(horizontal = 8.dp),
                    )
                    if (shown != null && canReset(shown, prefs)) NatkiPill({ change(reset(shown, prefs)) }, label = words.reset)
                }
                when (shown) {
                    null -> LabCards(lab, { tool = it }, openTuning)
                    LabTool.EQUALIZER -> EqualizerTool(prefs.eq, sound) { change(prefs.copy(eq = it)) }
                    LabTool.ORBIT -> OrbitTool(prefs.orbit, sound) { change(prefs.copy(orbit = it)) }
                    LabTool.ROOM -> RoomTool(prefs.room, sound) { change(prefs.copy(room = it)) }
                    LabTool.STEREO -> StereoTool(prefs.stereo, sound) { change(prefs.copy(stereo = it)) }
                    LabTool.LOUDNESS -> LoudnessTool(prefs.loudness, sound) { change(prefs.copy(loudness = it)) }
                }
            }
        }
    }
}

/** Back to how the part was before anyone touched it. It stays on or off. */
private fun reset(tool: LabTool, sound: SoundPrefs): SoundPrefs = when (tool) {
    LabTool.EQUALIZER -> sound.copy(eq = EqPrefs(sound.eq.isOn))
    LabTool.ORBIT -> sound.copy(orbit = OrbitPrefs(sound.orbit.isOn))
    LabTool.ROOM -> sound.copy(room = RoomPrefs(sound.room.isOn))
    LabTool.STEREO -> sound.copy(stereo = StereoPrefs())
    LabTool.LOUDNESS -> sound.copy(loudness = LoudnessPrefs(sound.loudness.isOn))
}

private fun canReset(tool: LabTool, sound: SoundPrefs) = reset(tool, sound) != sound

/** Where a picture is looked at and taken hold of. */
@Composable
internal fun LabStage(modifier: Modifier = Modifier, picture: @Composable () -> Unit) {
    val shape = RoundedCornerShape(18.dp)
    Box(
        Modifier.fillMaxWidth().clip(shape).background(NatkiTheme.colors.canvas.copy(alpha = 0.3f)).border(1.dp, NatkiTheme.colors.borderSubtle, shape).then(modifier).clearAndSetSemantics {}.padding(16.dp),
    ) { picture() }
}

private val STAGE = Modifier.fillMaxWidth().height(164.dp)
private val STAGE_EDGE = 16.dp

/** Tells where on the picture the finger is, for as long as it moves sideways. Up and down still belong to the sheet. */
@Composable
private fun Modifier.dragged(tell: (at: Offset, size: Size) -> Unit): Modifier {
    val now by rememberUpdatedState(tell)
    return pointerInput(Unit) {
        val edge = Offset(STAGE_EDGE.toPx(), STAGE_EDGE.toPx())
        detectHorizontalDragGestures { change, _ ->
            change.consume()
            now(change.position - edge, Size(size.width - edge.x * 2f, size.height - edge.y * 2f))
        }
    }
}

@Composable
private fun EqualizerTool(eq: EqPrefs, sound: LabSound, change: (EqPrefs) -> Unit) {
    val words = NatkiTheme.strings.screens.settings.sound
    val live = rememberLabLive(sound)
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SheetGroup { SettingToggleRow(R.drawable.ic_equalizer, words.equalizer, eqLabel(eq, words), eq.isOn) { change(eq.copy(isOn = it)) } }
        // Whoever moves something wants to hear it
        EqBands(eq, live) { band, gain -> change(EqPrefs(true, eq.gains.toMutableList().also { it[band] = gain })) }
        Presets(EqPreset.entries, eq.preset.takeIf { eq.isOn }, words.preset) { change(EqPrefs(true, it.gains)) }
    }
}

@Composable
private fun OrbitTool(orbit: OrbitPrefs, sound: LabSound, change: (OrbitPrefs) -> Unit) {
    val words = NatkiTheme.strings.screens.settings.sound
    val live = rememberLabLive(sound)
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        LabStage(
            Modifier.dragged { at, size ->
                val reach = abs(at.x - size.width / 2f) / orbitReach(size)
                change(orbit.copy(isOn = true, depth = ((reach - LEAST_ORBIT) / (1f - LEAST_ORBIT)).onStep(0.01f)).clamped())
            },
        ) { OrbitPicture(orbit, live, sound.song, STAGE) }
        SheetGroup { SettingToggleRow(R.drawable.ic_orbit, words.orbit, words.bestWithHeadphones, orbit.isOn) { change(orbit.copy(isOn = it)) } }
        Presets(OrbitPreset.entries, orbit.preset.takeIf { orbit.isOn }, words.orbitPreset) { change(it.prefs) }
        val usual = OrbitPrefs()
        Sliders(
            { Slider(words.turnSpeed, orbit.turnsPerSec, OrbitPrefs.SLOWEST..OrbitPrefs.FASTEST, usual.turnsPerSec, 0.01f, words.turnEvery(oneDigit(1f / orbit.turnsPerSec))) { change(orbit.copy(isOn = true, turnsPerSec = it)) } },
            { Slider(words.orbitDepth, orbit.depth, 0f..1f, usual.depth, 0.01f, percent(orbit.depth)) { change(orbit.copy(isOn = true, depth = it)) } },
            { Slider(words.room, orbit.room, 0f..1f, usual.room, 0.01f, percent(orbit.room)) { change(orbit.copy(isOn = true, room = it)) } },
        )
    }
}

@Composable
private fun RoomTool(room: RoomPrefs, sound: LabSound, change: (RoomPrefs) -> Unit) {
    val words = NatkiTheme.strings.screens.settings.sound
    val live = rememberLabLive(sound)
    var showsMore by remember { mutableStateOf(false) }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        LabStage(Modifier.dragged { at, size -> change(room.copy(isOn = true, size = roomSize(at.x / size.width).onStep(0.01f)).clamped()) }) { RoomPicture(room, live, STAGE) }
        SheetGroup { SettingToggleRow(R.drawable.ic_reverb, words.room, labNote(LabTool.ROOM, SoundPrefs(room = room), words), room.isOn) { change(room.copy(isOn = it)) } }
        Presets(RoomPreset.entries, room.preset.takeIf { room.isOn }, words.roomPreset) { change(it.prefs) }
        val usual = RoomPrefs()
        Sliders(
            { Slider(words.amount, room.mix, 0f..1f, usual.mix, 0.01f, percent(room.mix)) { change(room.copy(isOn = true, mix = it)) } },
            { Slider(words.roomSize, room.size, 0f..1f, usual.size, 0.01f, percent(room.size)) { change(room.copy(isOn = true, size = it)) } },
            { Slider(words.damping, room.damping, 0f..1f, usual.damping, 0.01f, percent(room.damping)) { change(room.copy(isOn = true, damping = it)) } },
        )
        Appears(!showsMore) { NatkiPill({ showsMore = true }, Modifier.fillMaxWidth(), label = words.more) }
        Appears(showsMore) {
            Sliders(
                { Slider(words.width, room.width, 0f..1f, usual.width, 0.01f, percent(room.width)) { change(room.copy(isOn = true, width = it)) } },
                { Slider(words.preDelay, room.preDelayMs, 0f..RoomPrefs.MOST_DELAY_MS, usual.preDelayMs, 1f, "${room.preDelayMs.roundToInt()} ms") { change(room.copy(isOn = true, preDelayMs = it)) } },
                { Slider(words.lowCut, room.lowCutHz, 20f..1_000f, usual.lowCutHz, 10f, "${room.lowCutHz.roundToInt()} Hz") { change(room.copy(isOn = true, lowCutHz = it)) } },
            )
        }
    }
}

@Composable
private fun StereoTool(stereo: StereoPrefs, sound: LabSound, change: (StereoPrefs) -> Unit) {
    val words = NatkiTheme.strings.screens.settings.sound
    val live = rememberLabLive(sound)
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        LabStage(Modifier.dragged { at, size -> change(stereo.copy(width = (abs(at.x - size.width / 2f) / stereoReach(size) * 2f).caught(1f, 0.06f).onStep(0.02f), mono = false).clamped()) }) {
            StereoPicture(stereo, live, STAGE)
        }
        SheetGroup {
            SettingRow(R.drawable.ic_headphones, words.crossfeed, note = words.crossfeedNote)
            NatkiDropletSegmentedBar(
                items = Crossfeed.entries,
                selected = stereo.crossfeed,
                onSelect = { change(stereo.copy(crossfeed = it)) },
                label = words.crossfeedStrength,
                modifier = Modifier.padding(horizontal = 14.dp).padding(bottom = 14.dp),
            )
        }
        Sliders(
            { Slider(words.width, if (stereo.mono) 0f else stereo.width, 0f..2f, 1f, 0.02f, percent(if (stereo.mono) 0f else stereo.width)) { change(stereo.copy(width = it, mono = false)) } },
            {
                val side = (stereo.balance * 100).roundToInt()
                Slider(words.balance, stereo.balance, -1f..1f, 0f, 0.02f, if (side == 0) words.center else if (side < 0) words.left(-side) else words.right(side), from = 0f) { change(stereo.copy(balance = it)) }
            },
            {
                Slider(words.monoBass, stereo.monoBassHz, 0f..StereoPrefs.MOST_BASS, 0f, 10f, if (stereo.monoBassHz == 0f) words.off else "${stereo.monoBassHz.roundToInt()} Hz") {
                    change(stereo.copy(monoBassHz = it).clamped())
                }
            },
        )
        SheetGroup {
            SettingToggleRow(null, words.mono, null, stereo.mono) { change(stereo.copy(mono = it)) }
            HorizontalDivider(color = NatkiTheme.colors.borderSubtle)
            SettingToggleRow(null, words.swapSides, null, stereo.isSwapped) { change(stereo.copy(isSwapped = it)) }
        }
    }
}

@Composable
private fun LoudnessTool(loudness: LoudnessPrefs, sound: LabSound, change: (LoudnessPrefs) -> Unit) {
    val words = NatkiTheme.strings.screens.settings.sound
    val live = rememberLabLive(sound)
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        LabStage { LoudnessPicture(loudness, live, STAGE) }
        SheetGroup { SettingToggleRow(R.drawable.ic_volume, words.loudness, words.loudnessNote, loudness.isOn) { change(loudness.copy(isOn = it)) } }
        val usual = LoudnessPrefs()
        Sliders(
            { Slider(words.compression, loudness.compression, 0f..1f, usual.compression, 0.01f, percent(loudness.compression)) { change(loudness.copy(isOn = true, compression = it)) } },
            { Slider(words.boost, loudness.boostDb, 0f..LoudnessPrefs.MOST_BOOST, usual.boostDb, 0.1f, "+${decibels(loudness.boostDb)}") { change(loudness.copy(isOn = true, boostDb = it)) } },
        )
    }
}

/** Ready-made ones in a row that may be longer than the screen. None is marked once something was moved by hand. */
@Composable
private fun <T> Presets(all: List<T>, chosen: T?, label: (T) -> String, choose: (T) -> Unit) {
    Row(Modifier.toTheEdges(12.dp).horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        all.forEach { NatkiPill({ choose(it) }, label = label(it), tone = if (it == chosen) PillTone.MAIN else PillTone.QUIET) }
    }
}

@Composable
private fun Sliders(vararg rows: @Composable () -> Unit) = SheetGroup { Column(Modifier.padding(vertical = 6.dp)) { rows.forEach { it() } } }

/** A number to slide. It holds on for a moment at [usual], so the way back is easily found. The line is filled starting [from] there. */
@Composable
private fun Slider(
    title: String,
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    usual: Float,
    step: Float,
    label: String,
    from: Float = range.start,
    change: (Float) -> Unit,
) {
    val colors = NatkiTheme.colors
    val haptics = LocalHapticFeedback.current
    val now by rememberUpdatedState(value)
    val tell by rememberUpdatedState(change)
    var isHeld by remember { mutableStateOf(false) }
    val calm = NatkiTheme.reduceMotion
    val grown by animateFloatAsState(if (isHeld) 1f else 0f, if (calm) snap() else spring(0.6f, 600f), label = "sliderKnob")
    // A preset glides there, a finger is followed at once
    val place by animateFloatAsState(value, if (calm || isHeld) snap() else spring(0.9f, 420f), label = "slider")
    val long = range.endInclusive - range.start
    fun put(share: Float) {
        val to = (range.start + share.coerceIn(0f, 1f) * long).caught(usual, long * 0.025f).onStep(step).coerceIn(range)
        if (abs(to - now) < step / 2f) return
        if (to == usual || to == range.start || to == range.endInclusive) haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
        tell(to)
    }
    Column(
        Modifier
            .fillMaxWidth()
            .semantics(mergeDescendants = true) {
                contentDescription = title
                stateDescription = label
                progressBarRangeInfo = ProgressBarRangeInfo(value, range, steps = 19)
                setProgress { put((it - range.start) / long); true }
            }
            .pointerInput(Unit) { detectTapGestures { put((it.x - SLIDER_EDGE.toPx()) / (size.width - SLIDER_EDGE.toPx() * 2f)) } }
            .pointerInput(Unit) {
                detectHorizontalDragGestures(onDragStart = { isHeld = true }, onDragEnd = { isHeld = false }, onDragCancel = { isHeld = false }) { finger, _ ->
                    finger.consume()
                    put((finger.position.x - SLIDER_EDGE.toPx()) / (size.width - SLIDER_EDGE.toPx() * 2f))
                }
            }
            .padding(horizontal = 16.dp, vertical = 8.dp),
    ) {
        Row(Modifier.clearAndSetSemantics {}, verticalAlignment = Alignment.CenterVertically) {
            Text(title, color = colors.textPrimary, fontSize = 14.5.sp, fontWeight = FontWeight.Bold, modifier = Modifier.weight(1f))
            Text(label, style = NatkiTypography.mono(12f, colors.textSecondary))
        }
        Canvas(Modifier.fillMaxWidth().height(30.dp)) {
            val knob = 9.dp.toPx()
            val thick = (4f + 2f * grown).dp.toPx()
            val wide = size.width - knob * 2f
            fun x(at: Float) = knob + (at - range.start) / long * wide
            drawRoundRect(colors.textPrimary, Offset(0f, center.y - thick / 2f), Size(size.width, thick), CornerRadius(thick / 2f), alpha = 0.14f)
            val begin = if (from == range.start) 0f else x(from)
            val end = x(place)
            drawRoundRect(colors.accent, Offset(minOf(begin, end), center.y - thick / 2f), Size(abs(end - begin), thick), CornerRadius(thick / 2f))
            if (usual > range.start && abs(x(usual) - end) > knob * 1.6f) drawCircle(if (usual < place) colors.accentInk else colors.textPrimary, 1.5.dp.toPx(), Offset(x(usual), center.y), alpha = 0.6f)
            if (grown > 0.01f) drawCircle(colors.accent, knob * (1f + 0.9f * grown), Offset(end, center.y), alpha = 0.18f)
            drawCircle(colors.accent, knob * (0.9f + 0.1f * grown), Offset(end, center.y))
        }
    }
}

/** The row's own margin and half a knob, where the line really begins. */
private val SLIDER_EDGE = 25.dp

/** Divided where it can be: fifteen times 0.01 isn't 0.15, and would never be one of the ready-made ones again. */
internal fun Float.onStep(step: Float): Float = (this / step).roundToInt().let { if (step < 1f) it / (1f / step).roundToInt().toFloat() else it * step }

private fun Float.caught(by: Float, near: Float): Float = if (abs(this - by) < near) by else this

private fun percent(share: Float) = "${(share * 100).roundToInt()}%"

private fun oneDigit(number: Float) = String.format(Locale.ROOT, "%.1f", number).removeSuffix(".0")

private fun decibels(db: Float) = "${oneDigit(db)} dB"
