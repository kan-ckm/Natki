package app.natki.mobile.ui.components

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.IndicationNodeFactory
import androidx.compose.foundation.interaction.FocusInteraction
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.layout
import androidx.compose.ui.node.DelegatableNode
import androidx.compose.ui.node.DrawModifierNode
import androidx.compose.ui.node.LayoutModifierNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.requireLayoutCoordinates
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.natki.mobile.R
import app.natki.mobile.ui.Glyph
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.launch

/** What a touch looks like all over the app: the desktop's thin wash of light instead of Android's ripple. */
object PressWash : IndicationNodeFactory {
    override fun create(interactionSource: InteractionSource): DelegatableNode = WashNode(interactionSource)
    override fun equals(other: Any?): Boolean = other === this
    override fun hashCode(): Int = javaClass.hashCode()

    private class WashNode(private val source: InteractionSource) : Modifier.Node(), DrawModifierNode {
        private val light = Animatable(0f)

        override fun onAttach() {
            coroutineScope.launch {
                source.interactions.collectLatest {
                    when (it) {
                        is PressInteraction.Press -> {
                            Touched.note(requireLayoutCoordinates(), coverInside())
                            light.animateTo(0.08f, tween(60))
                        }
                        is FocusInteraction.Focus -> light.animateTo(0.12f, tween(NatkiMotion.MICRO_MS))
                        is PressInteraction.Release, is PressInteraction.Cancel, is FocusInteraction.Unfocus -> light.animateTo(0f, tween(NatkiMotion.TOGGLE_MS))
                    }
                }
            }
        }

        override fun ContentDrawScope.draw() {
            drawContent()
            if (light.value > 0f) drawRect(Color.White, alpha = light.value)
        }
    }
}

/** A button gives a little under the finger and springs back. [modifier] goes before the clip, [source] into the clickable. */
class Press(val source: MutableInteractionSource, val modifier: Modifier)

@Composable
fun rememberPress(deepest: Float = 0.94f): Press {
    val calm = NatkiTheme.reduceMotion
    return remember(deepest, calm) {
        val source = MutableInteractionSource()
        Press(source, SinkElement(source, if (calm) 1f else deepest))
    }
}

private data class SinkElement(private val source: InteractionSource, private val deepest: Float) : ModifierNodeElement<SinkNode>() {
    override fun create() = SinkNode(source, deepest)
    override fun update(node: SinkNode) = node.update(source, deepest)
}

/** One small node per button, a list has dozens of them. Nothing is put together again when it is pressed. */
private class SinkNode(private var source: InteractionSource, private var deepest: Float) : Modifier.Node(), LayoutModifierNode {
    private val scale = Animatable(1f)
    private var watching: Job? = null

    override fun onAttach() = watch()

    fun update(source: InteractionSource, deepest: Float) {
        this.source = source
        this.deepest = deepest
        watch()
    }

    private fun watch() {
        watching?.cancel()
        watching = coroutineScope.launch {
            source.interactions.filterIsInstance<PressInteraction>().collectLatest {
                if (it is PressInteraction.Press) Touched.note(requireLayoutCoordinates(), coverInside())
                scale.animateTo(if (it is PressInteraction.Press) deepest else 1f, spring(dampingRatio = 0.55f, stiffness = 700f))
            }
        }
    }

    override fun MeasureScope.measure(measurable: Measurable, constraints: Constraints): MeasureResult {
        val content = measurable.measure(constraints)
        return layout(content.width, content.height) {
            content.placeWithLayer(0, 0) {
                scaleX = scale.value
                scaleY = scale.value
            }
        }
    }
}

private enum class PlayFace { PLAY, PAUSE, WAIT }

/** Play turns into pause and back instead of being swapped, in the bar and in the player alike. */
@Composable
fun PlayGlyph(isPlaying: Boolean, isWaiting: Boolean, tint: Color, size: Dp) {
    val strings = NatkiTheme.strings
    val ms = if (NatkiTheme.reduceMotion) 0 else NatkiMotion.MICRO_MS
    AnimatedContent(
        targetState = if (isWaiting) PlayFace.WAIT else if (isPlaying) PlayFace.PAUSE else PlayFace.PLAY,
        transitionSpec = { fadeIn(tween(ms)) + scaleIn(tween(ms), 0.6f) togetherWith fadeOut(tween(ms)) + scaleOut(tween(ms), 0.6f) },
        contentAlignment = Alignment.Center,
        label = "playGlyph",
    ) { face ->
        when (face) {
            PlayFace.WAIT -> CircularProgressIndicator(color = tint, strokeWidth = 2.dp, modifier = Modifier.size(size))
            PlayFace.PAUSE -> Glyph(R.drawable.ic_pause, strings.pause, tint, size)
            PlayFace.PLAY -> Glyph(R.drawable.ic_play, strings.play, tint, size)
        }
    }
}
