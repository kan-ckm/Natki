package app.natki.mobile.ui

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.EqPrefs
import app.natki.mobile.core.SongTuning
import app.natki.mobile.core.Track
import app.natki.mobile.i18n.SoundStrings
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt

internal fun eqLabel(eq: EqPrefs, words: SoundStrings): String = if (!eq.isOn) words.off else eq.preset?.let(words.preset) ?: words.ownMix

/** The sound as a line from low to high, pulled up or down at six places. */
@Composable
internal fun EqBands(eq: EqPrefs, live: LabLive, move: (band: Int, gain: Float) -> Unit) {
    val colors = NatkiTheme.colors
    var held by remember { mutableStateOf<Int?>(null) }
    Column {
        Box(Modifier.fillMaxWidth().height(200.dp)) {
            EqPicture(eq, live, Modifier.fillMaxSize(), hasKnobs = true, held = held)
            Row(Modifier.fillMaxSize()) {
                eq.gains.forEachIndexed { band, gain ->
                    BandHandle(EqPrefs.BANDS[band], gain, Modifier.weight(1f).fillMaxHeight(), { held = if (it) band else null }) { move(band, it) }
                }
            }
        }
        Row(Modifier.fillMaxWidth()) {
            EqPrefs.BANDS.forEach { hz -> Text(hzLabel(hz), style = NatkiTypography.mono(10.5f, colors.textTertiary), textAlign = TextAlign.Center, modifier = Modifier.weight(1f)) }
        }
    }
}

/** The whole height over a knob takes hold of it, wherever it is at the moment. */
@Composable
private fun BandHandle(hz: Int, gain: Float, modifier: Modifier, hold: (Boolean) -> Unit, move: (Float) -> Unit) {
    val now by rememberUpdatedState(gain)
    val tell by rememberUpdatedState(move)
    Box(
        modifier
            .semantics {
                contentDescription = hzLabel(hz)
                progressBarRangeInfo = ProgressBarRangeInfo(gain, -EqPrefs.MOST..EqPrefs.MOST, steps = 47)
                setProgress { tell(it.onStep()); true }
            }
            .pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    hold(true)
                    val from = now
                    val room = size.height / 2f - EQ_KNOB.toPx() * 2f
                    while (true) {
                        val finger = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                        finger.consume()
                        if (!finger.pressed) break
                        val to = (from + (down.position.y - finger.position.y) / room * EqPrefs.MOST).onStep()
                        if (to != now) tell(to)
                    }
                    hold(false)
                }
            },
    )
}

private fun Float.onStep(): Float = ((this * 2).roundToInt() / 2f).coerceIn(-EqPrefs.MOST, EqPrefs.MOST)

private fun hzLabel(hz: Int): String = if (hz < 1_000) "$hz" else String.format(Locale.ROOT, "%.1fk", hz / 1_000f).replace(".0", "")

internal fun speedLabel(speed: Float): String = String.format(Locale.ROOT, "%.2f", speed).trimEnd('0').trimEnd('.') + "×"

internal fun pitchLabel(semitones: Float): String = (if (semitones > 0) "+" else "") + String.format(Locale.ROOT, "%.1f", semitones).removeSuffix(".0")

/** How it differs from the song as it is, or null when it doesn't. */
internal fun SongTuning.label(): String? = listOfNotNull(speedLabel(speed).takeIf { abs(speed - 1f) >= 0.001f }, pitchLabel(semitones).takeIf { abs(semitones) >= 0.01f }).joinToString(" · ").ifEmpty { null }

/** Kept for this song alone, and heard at once while it plays. */
@Composable
fun TuningSheet(track: Track, sound: LabSound, change: (SongTuning) -> Unit, onDismiss: () -> Unit) {
    val words = NatkiTheme.strings.screens.settings.sound
    val tuning = LocalPersonal.current.tuning(track.id)
    val song = track.shown()
    val live = rememberLabLive(sound.takeIf { it.song?.id == track.id })
    NatkiSheet(onDismiss, title = words.tuning) {
        LabStage { TuningPicture(tuning, live, Modifier.fillMaxWidth().height(120.dp)) }
        CoverRow(song.title, song.artist, trailing = { if (!tuning.isUsualTempo) NatkiPill({ change(tuning.copy(speed = 1f, semitones = 0f)) }, label = words.reset) }) { ArtworkBox(song.thumbnail, 46.dp, 8.dp) }
        SheetGroup {
            Stepper(
                title = words.speed,
                value = if (speedLabel(tuning.speed) == "1×") words.normal else speedLabel(tuning.speed),
                less = words.slower,
                more = words.faster,
            ) { way -> change(tuning.copy(speed = ((tuning.speed * 20).roundToInt() + way) / 20f).clamped()) }
            Stepper(
                title = words.pitch,
                value = if (abs(tuning.semitones) < 0.01f) words.normal else pitchLabel(tuning.semitones),
                less = words.lower,
                more = words.higher,
            ) { way -> change(tuning.copy(semitones = ((tuning.semitones * 2).roundToInt() + way) / 2f).clamped()) }
        }
        Row(Modifier.toTheEdges(12.dp).horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            SPEEDS.forEach { speed ->
                NatkiPill({ change(tuning.copy(speed = speed)) }, label = speedLabel(speed), tone = if (abs(tuning.speed - speed) < 0.001f) PillTone.MAIN else PillTone.QUIET)
            }
        }
    }
}

/** SPEED_PRESETS of native/src/shell/song_tuning.rs. */
private val SPEEDS = listOf(0.75f, 0.85f, 1f, 1.25f, 1.5f)

@Composable
private fun Stepper(title: String, value: String, less: String, more: String, step: (Int) -> Unit) {
    val colors = NatkiTheme.colors
    Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp, top = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(title, color = colors.textPrimary, fontSize = 15.sp, fontWeight = FontWeight.Bold, modifier = Modifier.weight(1f))
        GlyphButton(R.drawable.ic_minus_circle, less, { step(-1) })
        Text(value, style = NatkiTypography.mono(12.5f, colors.textPrimary), textAlign = TextAlign.Center, modifier = Modifier.widthIn(min = 56.dp))
        GlyphButton(R.drawable.ic_plus, more, { step(1) })
    }
}
