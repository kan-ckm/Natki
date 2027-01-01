package app.natki.mobile.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.semantics.clearAndSetSemantics
import app.natki.mobile.ui.components.UnfoldState
import app.natki.mobile.ui.components.UnfoldingPage
import app.natki.mobile.ui.components.rememberUnfoldState

/** Which pages lie over what, so that nothing is drawn that can't be seen. */
@Stable
class PagePile {
    private class Layer(val key: Long, val state: UnfoldState)

    private val layers = mutableStateListOf<Layer>()

    /** Whether a page fills the screen in front of the one with this [key]. */
    fun covers(key: Long = Long.MIN_VALUE): Boolean = layers.any { it.key > key && it.state.isFull }

    internal fun put(key: Long, state: UnfoldState): () -> Unit {
        val layer = Layer(key, state)
        layers += layer
        return { layers -= layer }
    }
}

/**
 * The pages opened from each other. Only the top one and the one it goes back to are put together, a page further down
 * comes back as it was left. [on] is the tab they lie over.
 */
@Composable
fun PagesHost(pages: List<OpenPage>, pile: PagePile, on: Any, page: @Composable (OpenPage, isTop: Boolean) -> Unit) {
    val kept = rememberSaveableStateHolder()
    val there = remember { pages.mapTo(HashSet()) { it.key } }
    var before by remember { mutableStateOf(pages) }
    // The page that was just closed is still seen on its way out. With all of them gone only the top one is
    var leaving by remember { mutableStateOf<OpenPage?>(null) }
    if (before !== pages) {
        before.lastOrNull()?.takeIf { old -> pages.none { it.key == old.key } }?.let { old ->
            leaving?.let { kept.removeState(it.key) }
            leaving = old
        }
        before.filter { old -> pages.none { it.key == old.key } && old.key != leaving?.key }.forEach { kept.removeState(it.key) }
        before = pages
    }
    val top = pages.lastOrNull()
    (pages.takeLast(2) + listOfNotNull(leaving)).sortedBy { it.key }.forEach { layer ->
        key(layer.key) {
            val isTop = layer.key == top?.key
            // Only a page that is new on top has a way to come
            val state = rememberUnfoldState(isOpen = !isTop || layer.key in there)
            there += layer.key
            PageLayer(
                layer = layer,
                isOpen = layer !== leaving,
                isTop = isTop,
                state = state,
                pile = pile,
                on = on,
                onGone = {
                    leaving = null
                    kept.removeState(layer.key)
                },
            ) { kept.SaveableStateProvider(layer.key) { page(layer, isTop) } }
        }
    }
}

@Composable
private fun PageLayer(
    layer: OpenPage,
    isOpen: Boolean,
    isTop: Boolean,
    state: UnfoldState,
    pile: PagePile,
    on: Any,
    onGone: () -> Unit,
    page: @Composable () -> Unit,
) {
    DisposableEffect(state) {
        val take = pile.put(layer.key, state)
        onDispose { take() }
    }
    val hidden = if (isTop) Modifier else Modifier.clearAndSetSemantics {}
    val cover: (@Composable (OpenPage) -> Unit)? = if (layer is OpenCollection) { { CollectionCover(layer.detail, headerCoverSize()) } } else null
    Box(hidden.fillMaxSize().drawWithContent { if (!pile.covers(layer.key)) drawContent() }) {
        UnfoldingPage(page = layer.takeIf { isOpen }, state = state, on = on, cover = cover, onGone = onGone) { page() }
    }
}
