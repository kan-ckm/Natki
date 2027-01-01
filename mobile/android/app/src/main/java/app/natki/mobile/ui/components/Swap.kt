package app.natki.mobile.ui.components

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedContentTransitionScope
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.natki.mobile.ui.Glyph
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlinx.coroutines.delay

typealias Comes = AnimatedContentTransitionScope<Any>.() -> EnterTransition

/** What lies further in comes up from below, the way back comes down again. For states that are an enum in that order. */
val RisesIn: Comes = {
    val deeper = (targetState as Enum<*>).ordinal > (initialState as Enum<*>).ordinal
    slideInVertically(NatkiMotion.close()) { if (deeper) it / 28 else -it / 28 }
}

/**
 * A page, or a part of one, that turns into something else where it is. The old goes first, then the new one comes.
 * A change that leaves [key] as it was is shown at once. What is on its way out still shows what it did.
 * [keeps] is for states that are found again the way they were left.
 */
@Composable
fun <T : Any> Swap(
    state: T,
    modifier: Modifier = Modifier,
    key: (T) -> Any = { it },
    keeps: (T) -> Boolean = { false },
    align: Alignment = Alignment.TopStart,
    comes: Comes = { EnterTransition.None },
    leaves: () -> ExitTransition = NatkiMotion::textOut,
    content: @Composable (T) -> Unit,
) {
    val calm = NatkiTheme.reduceMotion
    val kept = rememberSaveableStateHolder()
    val now = key(state)
    AnimatedContent(
        targetState = now,
        transitionSpec = {
            if (calm) {
                EnterTransition.None togetherWith ExitTransition.None using null
            } else {
                NatkiMotion.textIn() + comes() togetherWith leaves() using SizeTransform(clip = false) { _, _ -> NatkiMotion.close() }
            }
        },
        contentAlignment = align,
        label = "swap",
        modifier = modifier,
    ) { shown ->
        val last = remember { arrayOf<Any>(state) }
        if (shown == now) last[0] = state
        @Suppress("UNCHECKED_CAST")
        val own = last[0] as T
        if (keeps(own)) kept.SaveableStateProvider(shown) { content(own) } else content(own)
    }
}

/** An icon that gives a little jump when it turns into another: liked, downloaded. */
@Composable
fun LivelyGlyph(icon: Int, label: String?, tint: Color, size: Dp, modifier: Modifier = Modifier) {
    val calm = NatkiTheme.reduceMotion
    val scale = remember { Animatable(1f) }
    var seen by remember { mutableStateOf(icon) }
    LaunchedEffect(icon) {
        if (seen == icon) return@LaunchedEffect
        seen = icon
        if (calm) return@LaunchedEffect
        scale.snapTo(0.6f)
        scale.animateTo(1f, spring(dampingRatio = 0.42f, stiffness = 620f))
    }
    Glyph(
        icon, label, tint, size,
        modifier.graphicsLayer {
            scaleX = scale.value
            scaleY = scale.value
        },
    )
}

/** What a row gets at its end while a page is being edited slides in, all rows together. [share] is from [rememberArrival]. */
fun Modifier.arrives(share: () -> Float): Modifier = graphicsLayer {
    val at = share()
    alpha = NatkiMotion.ease(at, 0f, 0.8f)
    translationX = (1f - at) * 28.dp.toPx()
}

/** From 0 to 1 once, when it first becomes part of the screen. */
@Composable
fun rememberArrival(): () -> Float {
    val calm = NatkiTheme.reduceMotion
    val at = remember { Animatable(if (calm) 1f else 0f) }
    LaunchedEffect(Unit) {
        // The page it is on has to be seen first
        delay(60)
        at.animateTo(1f, NatkiMotion.open())
    }
    return remember { { at.value } }
}
