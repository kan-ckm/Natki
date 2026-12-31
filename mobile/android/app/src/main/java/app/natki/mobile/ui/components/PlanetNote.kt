package app.natki.mobile.ui.components

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.progressSemantics
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import kotlinx.coroutines.delay

@Composable
private fun Planet(size: Dp, modifier: Modifier = Modifier) {
    Image(painter = painterResource(R.drawable.natki_logo), contentDescription = null, modifier = modifier.size(size))
}

/** What a page says when it has nothing to show. */
@Composable
fun PlanetNote(
    title: String,
    modifier: Modifier = Modifier,
    hint: String? = null,
    actions: (@Composable () -> Unit)? = null,
) {
    val colors = NatkiTheme.colors
    Column(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 24.dp, vertical = 32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Planet(size = 112.dp)
        Text(
            text = title,
            color = colors.textPrimary,
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
            textAlign = TextAlign.Center,
        )
        if (hint != null) {
            Text(text = hint, color = colors.textSecondary, fontSize = 13.sp, lineHeight = 18.sp, textAlign = TextAlign.Center)
        }
        if (actions != null) {
            Box(modifier = Modifier.padding(top = 8.dp)) { actions() }
        }
    }
}

/** A page that is still loading. It keeps quiet at first, most pages are there before anyone wonders. */
@Composable
fun PlanetLoading(modifier: Modifier = Modifier) {
    val calm = NatkiTheme.reduceMotion
    val shown = remember { Animatable(0f) }
    LaunchedEffect(Unit) {
        delay(450)
        shown.animateTo(1f, tween(if (calm) 0 else NatkiMotion.TOGGLE_MS))
    }
    Box(
        modifier = modifier
            .fillMaxWidth()
            .padding(vertical = 40.dp)
            .progressSemantics()
            .graphicsLayer { alpha = shown.value },
        contentAlignment = Alignment.Center,
    ) {
        if (calm) {
            Planet(size = 84.dp)
        } else {
            val glow = rememberInfiniteTransition(label = "planet").animateFloat(
                initialValue = 0.35f,
                targetValue = 1f,
                animationSpec = infiniteRepeatable(tween(900, easing = LinearEasing), RepeatMode.Reverse),
                label = "planetGlow",
            )
            Planet(size = 84.dp, modifier = Modifier.graphicsLayer { alpha = glow.value })
        }
    }
}
