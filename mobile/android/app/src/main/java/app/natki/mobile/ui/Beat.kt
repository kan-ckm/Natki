package app.natki.mobile.ui

import androidx.compose.animation.core.animate
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.currentStateAsState
import app.natki.mobile.playback.BeatMeter
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme

/** How hard the bass hits right now, 0 to 1. Changes with every frame, so it is only to be read while drawing. */
val LocalBeat = staticCompositionLocalOf<() -> Float> { { 0f } }

/** What is drawn now is seen about a frame later. */
internal const val SEEN_LATER_NS = 16_000_000L

/** Whether something may move along with the song: not while nobody can see it, and not for someone who saves battery or wants less motion. */
@Composable
internal fun rememberCanFollow(isOn: Boolean): Boolean {
    val context = LocalContext.current
    val savesBattery by remember(context) { batterySaver(context) }.collectAsState(true)
    val isAwake = LocalLifecycleOwner.current.lifecycle.currentStateAsState().value.isAtLeast(Lifecycle.State.STARTED)
    return isOn && isAwake && !savesBattery && !NatkiTheme.reduceMotion
}

/** Follows the song while [isOn] and someone can see it, and rests without drawing anything otherwise. */
@Composable
internal fun rememberBeat(meter: BeatMeter, isOn: Boolean): () -> Float {
    val beat = remember { mutableFloatStateOf(0f) }
    val follows = rememberCanFollow(isOn)
    LaunchedEffect(meter, follows) {
        if (!follows) {
            if (beat.floatValue > 0f) animate(beat.floatValue, 0f, animationSpec = tween(NatkiMotion.MICRO_MS)) { value, _ -> beat.floatValue = value }
            return@LaunchedEffect
        }
        meter.watch()
        try {
            while (true) withFrameNanos { beat.floatValue = meter.at(System.nanoTime() + SEEN_LATER_NS) }
        } finally {
            meter.unwatch()
        }
    }
    return remember { { beat.floatValue } }
}
