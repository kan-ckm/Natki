package app.natki.mobile.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Ease
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import app.natki.mobile.R
import app.natki.mobile.ui.components.OpeningLap
import app.natki.mobile.ui.components.PlanetFilm
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlinx.coroutines.flow.first

/** As long as the desktop's, LAP_SECS in native/src/shell/launch_splash.rs. */
private const val LAP_MS = 1_500
private const val FLIGHT_MS = 620

/** The size Android shows the icon in while it starts the app, so the planet is already there. */
private val START_SIDE = 192.dp

/**
 * The app opens with the notes going once round the planet and colouring its ring. Then the planet flies to its place in
 * the dock while the page, which was loading underneath all along, comes up. A tap sends it off early. It waits until the app
 * [isReady]: the first time it goes to the guide instead.
 */
@Composable
fun OpeningScene(isReady: Boolean) {
    val calm = NatkiTheme.reduceMotion
    if (calm) LaunchedEffect(Unit) { OpeningLap.isDone = true }
    if (calm || OpeningLap.isDone) return
    val colors = NatkiTheme.colors
    val resources = LocalContext.current.resources
    val film = remember { PlanetFilm.load(resources, R.drawable.planet_lap) }
    val lap = remember { Animatable(0f) }
    val flight = remember { Animatable(0f) }
    var isLeaving by remember { mutableStateOf(false) }
    val ready by rememberUpdatedState(isReady)
    LaunchedEffect(Unit) {
        // The first frames of the app take long, and the lap would be seen to skip over them
        repeat(3) { withFrameNanos { } }
        lap.animateTo(1f, tween(LAP_MS, easing = Ease))
        isLeaving = true
    }
    LaunchedEffect(isLeaving) {
        if (!isLeaving) return@LaunchedEffect
        snapshotFlow { ready }.first { it }
        // Whatever it goes to has to be there first
        withFrameNanos { }
        flight.animateTo(1f, tween(FLIGHT_MS, easing = NatkiMotion.IosEasing))
        OpeningLap.isDone = true
    }
    val touch = if (isLeaving) Modifier else Modifier.pointerInput(Unit) { detectTapGestures { isLeaving = true } }
    Canvas(modifier = Modifier.fillMaxSize().then(touch)) {
        val t = flight.value
        val start = Rect(center, START_SIDE.toPx() / 2)
        val veil = 1f - NatkiMotion.ease(t, 0.1f, 0.75f)
        drawRect(colors.canvas, alpha = veil)
        val glow = Brush.radialGradient(listOf(colors.planetGlow, Color.Transparent), center, start.width)
        drawCircle(glow, start.width, center, alpha = 0.2f * veil * NatkiMotion.ease(lap.value, 0f, 0.3f))
        with(PlanetFilm) { drawPlanet(film, lap.value, lerp(start, OpeningLap.stop ?: OpeningLap.home ?: start, t)) }
    }
}
