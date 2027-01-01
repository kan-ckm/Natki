package app.natki.mobile.ui.guide

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.displayCutoutPadding
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.core.PlayerLook
import app.natki.mobile.ui.NatkiPill
import app.natki.mobile.ui.PillTone
import app.natki.mobile.ui.components.Swap
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography

private val CORNER = 30.dp

/** The app to practise in, and below it, or beside it on a phone held sideways, what to do there. */
@Composable
internal fun PracticePage(guide: Guide, lesson: Lesson, look: PlayerLook, actions: GuideActions) {
    val practice = rememberSaveable(lesson, saver = Saver({ it.done }, { Practice(lesson, it) })) { Practice(lesson) }
    val planet = LocalGuidePlanet.current
    val haptics = LocalHapticFeedback.current
    SideEffect { planet.lit = practice.done / lesson.tasks.size.toFloat() }
    var felt by remember(practice) { mutableStateOf(practice.done) }
    LaunchedEffect(practice.done) {
        if (practice.done == felt) return@LaunchedEffect
        felt = practice.done
        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
        if (practice.isDone) actions.lessonDone(lesson)
    }
    val step = (guide as? Guide.Tour)?.step
    val goOn = { step?.next?.let { actions.go(Guide.Tour(it)) } ?: actions.close(true) }
    BoxWithConstraints(Modifier.fillMaxSize().background(NatkiTheme.colors.surface)) {
        if (maxWidth > maxHeight) {
            Row(Modifier.fillMaxSize()) {
                PracticeApp(practice, look, actions.learn, Modifier.weight(1f).fillMaxHeight().clip(RoundedCornerShape(topEnd = CORNER, bottomEnd = CORNER)))
                Column(Modifier.width(230.dp).fillMaxHeight().displayCutoutPadding().navigationBarsPadding().padding(20.dp), Arrangement.spacedBy(16.dp, Alignment.CenterVertically)) {
                    PlanetPlace(Modifier.size(72.dp))
                    Words(practice)
                    GoOn(practice, step, goOn)
                }
            }
        } else {
            Column(Modifier.fillMaxSize()) {
                PracticeApp(
                    practice, look, actions.learn,
                    Modifier.weight(1f).fillMaxWidth().clip(RoundedCornerShape(bottomStart = CORNER, bottomEnd = CORNER)).consumeWindowInsets(WindowInsets.navigationBars),
                )
                Row(
                    modifier = Modifier.fillMaxWidth().navigationBarsPadding().heightIn(min = 92.dp).padding(start = 16.dp, end = 14.dp, top = 12.dp, bottom = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    PlanetPlace(Modifier.size(60.dp))
                    Words(practice, Modifier.weight(1f))
                    GoOn(practice, step, goOn)
                }
            }
        }
    }
}

/** Keeps room for the planet, which is drawn over all of it. */
@Composable
private fun PlanetPlace(modifier: Modifier) {
    val planet = LocalGuidePlanet.current
    Box(modifier.onGloballyPositioned { planet.place = it.boundsInRoot() })
}

@Composable
private fun Words(practice: Practice, modifier: Modifier = Modifier) {
    val colors = NatkiTheme.colors
    val words = NatkiTheme.strings.guide
    val text = practice.ask?.let(words.ask) ?: words.lessonDone
    Column(modifier, verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Text("${words.lesson(practice.lesson)} · ${practice.done}/${practice.lesson.tasks.size}", style = NatkiTypography.mono(11f, colors.textTertiary))
        Swap(text, align = Alignment.CenterStart) {
            Text(
                text = it,
                color = colors.textPrimary,
                fontSize = 15.5.sp,
                lineHeight = 20.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
    }
}

@Composable
private fun GoOn(practice: Practice, step: GuideStep?, go: () -> Unit) {
    val strings = NatkiTheme.strings
    val words = strings.guide
    Swap(practice.isDone, align = Alignment.CenterEnd) { isDone ->
        if (isDone) NatkiPill(go, label = if (step?.next == null) strings.screens.done else words.next, tone = PillTone.MAIN) else NatkiPill(go, label = if (step == null) strings.close else words.skip)
    }
}
