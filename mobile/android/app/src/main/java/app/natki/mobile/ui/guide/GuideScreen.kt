package app.natki.mobile.ui.guide

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import app.natki.mobile.R
import app.natki.mobile.i18n.AppLanguage
import app.natki.mobile.core.PlayerLook
import app.natki.mobile.core.link.ComputerLink
import app.natki.mobile.core.link.LibrarySync
import app.natki.mobile.ui.NatkiUiState
import app.natki.mobile.ui.PlayerHint
import app.natki.mobile.ui.ProfileActions
import app.natki.mobile.ui.components.OpeningLap
import app.natki.mobile.ui.components.PlanetFilm
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme

class GuideActions(
    val go: (Guide) -> Unit,
    val close: (isOver: Boolean) -> Unit,
    val learn: (PlayerHint) -> Unit,
    val lessonDone: (Lesson) -> Unit,
    val setLanguage: (AppLanguage) -> Unit,
    val setLook: (PlayerLook) -> Unit,
    val profile: ProfileActions,
    val importLink: (String) -> Unit,
    val link: ComputerLink,
    val sync: LibrarySync,
)

/** How much of the app the guide hides. On its way out it still shows what it did. */
@Stable
class GuideCover(startsOpen: Guide?) {
    internal val presence = Animatable(if (startsOpen == null) 0f else 1f)
    internal var shown by mutableStateOf(startsOpen)

    val isWhole: Boolean get() = presence.value == 1f
}

@Composable
fun rememberGuideCover(guide: Guide?): GuideCover {
    val cover = remember { GuideCover(guide) }
    val calm = NatkiTheme.reduceMotion
    SideEffect { if (guide != null) cover.shown = guide }
    LaunchedEffect(guide == null) {
        if (guide != null) {
            // The first time the opening is still over it, and the app was never seen
            if (calm || !OpeningLap.isDone) cover.presence.snapTo(1f) else cover.presence.animateTo(1f, tween(240))
        } else if (cover.shown != null) {
            cover.presence.animateTo(0f, tween(if (calm) 0 else 620, easing = NatkiMotion.IosEasing))
            cover.shown = null
        }
    }
    return cover
}

/** The first run: a hello, the music, a name, a look, and then everything that has no button, tried out in the app itself. */
@Composable
fun GuideScreen(cover: GuideCover, ui: NatkiUiState, actions: GuideActions) {
    val canvas = NatkiTheme.colors.canvas
    // Before it is known whether there is one, nobody should see the app come and go
    if (!ui.isGuideDecided) Box(Modifier.fillMaxSize().background(canvas))
    val guide = cover.shown ?: return
    val isOpen = ui.guide != null
    val planet = remember { GuidePlanet() }
    BackHandler(enabled = isOpen) {
        when (guide) {
            is Guide.Drill -> actions.close(false)
            is Guide.Tour -> guide.step.before?.let { actions.go(Guide.Tour(it)) } ?: if (ui.lessonsDone.isNotEmpty()) actions.close(false) else Unit
        }
    }
    Box(Modifier.fillMaxSize().then(if (isOpen) Modifier.pointerInput(Unit) { detectTapGestures {} } else Modifier)) {
        Box(Modifier.fillMaxSize().graphicsLayer { alpha = NatkiMotion.ease(cover.presence.value, 0.2f, 1f) }.background(canvas)) {
            CompositionLocalProvider(LocalGuidePlanet provides planet) {
                val lesson = (guide as? Guide.Drill)?.lesson ?: (guide as Guide.Tour).step.lesson
                if (lesson == null) WelcomePages((guide as Guide.Tour).step, ui, actions) else PracticePage(guide, lesson, ui.playbackPrefs.look, actions)
            }
        }
        PlanetOnItsWay(planet, step = guide, isLeaving = !isOpen) { cover.presence.value }
    }
}

/** One planet goes through all of it. The pages only say where it stands and how much of its ring is lit. */
@Stable
internal class GuidePlanet {
    var place by mutableStateOf<Rect?>(null)
    var lit by mutableStateOf(1f)
}

internal val LocalGuidePlanet = staticCompositionLocalOf { GuidePlanet() }

@Composable
private fun PlanetOnItsWay(planet: GuidePlanet, step: Guide, isLeaving: Boolean, presence: () -> Float) {
    val colors = NatkiTheme.colors
    val calm = NatkiTheme.reduceMotion
    val resources = LocalContext.current.resources
    val lap = remember { PlanetFilm.load(resources, R.drawable.planet_lap) }
    val ride = remember { PlanetFilm.load(resources, R.drawable.planet_ride) }
    val place = planet.place ?: return
    val at = remember { Animatable(place, Rect.VectorConverter) }
    val lit = remember { Animatable(planet.lit) }
    val spin = remember { Animatable(1f) }
    var seen by remember { mutableStateOf(step) }
    SideEffect { if (!OpeningLap.isDone) OpeningLap.stop = place }
    LaunchedEffect(place) { if (calm || !OpeningLap.isDone) at.snapTo(place) else at.animateTo(place, NatkiMotion.open()) }
    LaunchedEffect(planet.lit) { if (calm) lit.snapTo(planet.lit) else lit.animateTo(planet.lit, tween(520, easing = NatkiMotion.IosEasing)) }
    LaunchedEffect(step) {
        if (seen == step || calm) return@LaunchedEffect
        seen = step
        spin.snapTo(0f)
        spin.animateTo(1f, tween(1_100, easing = LinearEasing))
    }
    Canvas(Modifier.fillMaxSize()) {
        // Until then the opening draws it
        if (!OpeningLap.isDone) return@Canvas
        val shown = presence()
        val home = OpeningLap.home.takeIf { isLeaving }
        val now = if (home == null) at.value else lerp(home, at.value, shown)
        val alpha = if (home == null) shown else NatkiMotion.ease(shown, 0f, 0.12f)
        drawCircle(Brush.radialGradient(listOf(colors.planetGlow, Color.Transparent), now.center, now.width), now.width, now.center, alpha = 0.2f * shown)
        val isRiding = spin.value < 1f && lit.value == 1f
        with(PlanetFilm) { if (isRiding) drawPlanet(ride, spin.value, now, alpha) else drawPlanet(lap, lit.value, now, alpha) }
    }
}
