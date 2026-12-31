package app.natki.mobile.ui.components

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme

enum class DropletStyle {
    PILL,
    SUBTLE,
    ACCENT,
}

/**
 * Spring-driven sliding pill indicator matching Natki Desktop's Liquid Droplet physics
 * (leading edge faster than trailing edge so the indicator stretches subtly mid-flight).
 */
@Composable
fun <T> NatkiDropletSegmentedBar(
    items: List<T>,
    selected: T,
    onSelect: (T) -> Unit,
    label: (T) -> String,
    modifier: Modifier = Modifier,
    style: DropletStyle = DropletStyle.PILL,
    containerHeight: Dp = 44.dp,
    cornerRadius: Dp = 14.dp,
    onReselect: (() -> Unit)? = null,
    itemContent: (@Composable (item: T, isSelected: Boolean, contentColor: Color) -> Unit)? = null,
) {
    if (items.isEmpty()) return
    val colors = NatkiTheme.colors
    val reduceMotion = NatkiTheme.reduceMotion
    val haptics = LocalHapticFeedback.current

    val selectedIndex = items.indexOf(selected).coerceAtLeast(0)
    val trackBg = when (style) {
        DropletStyle.SUBTLE -> Color.Transparent
        DropletStyle.PILL, DropletStyle.ACCENT -> colors.surface
    }
    val trackBorder = when (style) {
        DropletStyle.SUBTLE -> Color.Transparent
        DropletStyle.PILL, DropletStyle.ACCENT -> colors.borderSubtle
    }
    val dropletFill = when (style) {
        DropletStyle.PILL, DropletStyle.SUBTLE -> colors.pillActive
        DropletStyle.ACCENT -> colors.accent
    }
    val dropletBorder = when (style) {
        DropletStyle.PILL -> colors.borderGlass
        DropletStyle.SUBTLE, DropletStyle.ACCENT -> Color.Transparent
    }
    val activeContentColor = when (style) {
        DropletStyle.ACCENT -> colors.accentInk
        DropletStyle.PILL, DropletStyle.SUBTLE -> colors.textPrimary
    }

    val shape = RoundedCornerShape(cornerRadius)
    val innerRadius = (cornerRadius - 3.dp).coerceAtLeast(6.dp)
    val innerShape = RoundedCornerShape(innerRadius)
    val inset = 3.dp

    BoxWithConstraints(
        modifier = modifier
            .fillMaxWidth()
            .height(containerHeight.coerceAtLeast(48.dp))
            .clip(shape)
            .background(trackBg)
            .then(
                if (trackBorder != Color.Transparent) {
                    Modifier.border(1.dp, trackBorder, shape)
                } else {
                    Modifier
                },
            )
            .padding(inset),
    ) {
        val slotWidth = maxWidth / items.size
        val targetLeft = slotWidth * selectedIndex
        val targetRight = slotWidth * (selectedIndex + 1)

        val previousIndexRef = remember { intArrayOf(selectedIndex) }
        val movingForward = selectedIndex >= previousIndexRef[0]
        previousIndexRef[0] = selectedIndex

        val leadingSpec = if (reduceMotion) snap<Dp>() else spring(dampingRatio = 0.80f, stiffness = 460f)
        val trailingSpec = if (reduceMotion) snap<Dp>() else spring(dampingRatio = 0.85f, stiffness = 220f)

        val animatedLeft by animateDpAsState(
            targetValue = targetLeft,
            animationSpec = if (movingForward) trailingSpec else leadingSpec,
            label = "dropletLeft",
        )
        val animatedRight by animateDpAsState(
            targetValue = targetRight,
            animationSpec = if (movingForward) leadingSpec else trailingSpec,
            label = "dropletRight",
        )
        val pillWidth = (animatedRight - animatedLeft).coerceAtLeast(0.dp)

        Box(
            modifier = Modifier
                .offset(x = animatedLeft)
                .width(pillWidth)
                .fillMaxHeight()
                .clip(innerShape)
                .background(dropletFill)
                .then(
                    if (dropletBorder != Color.Transparent) {
                        Modifier.border(1.dp, dropletBorder, innerShape)
                    } else {
                        Modifier
                    },
                ),
        )

        Row(modifier = Modifier.fillMaxWidth().fillMaxHeight()) {
            items.forEach { item ->
                val isSelected = item == selected
                val color by animateColorAsState(
                    targetValue = if (isSelected) activeContentColor else colors.textSecondary,
                    animationSpec = tween(
                        durationMillis = if (reduceMotion) 0 else NatkiMotion.TOGGLE_MS,
                        easing = NatkiMotion.IosEasing,
                    ),
                    label = "dropletTextColor",
                )
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .clip(innerShape)
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            onClick = {
                                if (!isSelected) {
                                    haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                    onSelect(item)
                                } else {
                                    onReselect?.invoke()
                                }
                            },
                        ),
                    contentAlignment = Alignment.Center,
                ) {
                    if (itemContent != null) {
                        itemContent(item, isSelected, color)
                    } else {
                        Text(
                            text = label(item),
                            color = color,
                            fontSize = 13.sp,
                            fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Medium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.padding(horizontal = 6.dp),
                        )
                    }
                }
            }
        }
    }
}
