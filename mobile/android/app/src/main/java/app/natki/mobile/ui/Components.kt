package app.natki.mobile.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.MusicNote
import androidx.compose.material.icons.automirrored.outlined.PlaylistAdd
import androidx.compose.material.icons.automirrored.outlined.PlaylistPlay
import androidx.compose.material.icons.automirrored.outlined.QueueMusic
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.core.Track
import app.natki.mobile.ui.components.Backdrop
import app.natki.mobile.ui.components.blurredBackdrop
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.formatDurationMs
import coil.compose.AsyncImage
import coil.request.ImageRequest

@Composable
fun ArtworkBox(
    url: String,
    size: Dp,
    cornerRadius: Dp = 10.dp,
    modifier: Modifier = Modifier,
) {
    val colors = NatkiTheme.colors
    val reduceMotion = NatkiTheme.reduceMotion
    val shape = RoundedCornerShape(cornerRadius)
    val context = LocalContext.current

    Box(
        modifier = modifier
            .size(size)
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.borderSubtle, shape),
        contentAlignment = Alignment.Center,
    ) {
        if (url.isNotBlank()) {
            val request = remember(url, reduceMotion) {
                ImageRequest.Builder(context)
                    .data(url)
                    .crossfade(if (reduceMotion) 0 else NatkiMotion.COVER_FADE_MS)
                    .build()
            }
            AsyncImage(
                model = request,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.matchParentSize(),
            )
        } else {
            Icon(
                imageVector = Icons.Outlined.MusicNote,
                contentDescription = null,
                tint = colors.textTertiary,
                modifier = Modifier.size(size * 0.42f),
            )
        }
    }
}

/**
 * Standard opaque content-layer card (per Apple HIG Liquid Glass layer separation).
 */
@Composable
fun SurfaceCard(
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    val colors = NatkiTheme.colors
    val shape = RoundedCornerShape(16.dp)
    Box(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.borderSubtle, shape)
            .padding(16.dp),
    ) {
        content()
    }
}

private val GLASS_BLUR = 24.dp

/**
 * Translucent functional-layer surface reserved strictly for floating chrome
 * (unified bottom dock, sticky bars, capsule toasts). Never stack inside another GlassSurface.
 * With a [backdrop] it blurs what is behind it, which lets the tint be thinner.
 */
@Composable
fun GlassSurface(
    modifier: Modifier = Modifier,
    cornerRadius: Dp = 20.dp,
    elevated: Boolean = true,
    backdrop: Backdrop? = null,
    content: @Composable () -> Unit,
) {
    val colors = NatkiTheme.colors
    val shape = RoundedCornerShape(cornerRadius)
    Box(
        modifier = modifier
            .clip(shape)
            .then(if (backdrop != null) Modifier.blurredBackdrop(backdrop, GLASS_BLUR) else Modifier)
            .background(if (elevated && backdrop == null) colors.glassElevated else colors.glassTint)
            .border(1.dp, colors.borderGlass, shape),
    ) {
        content()
    }
}

@Composable
fun TrackRow(
    track: Track,
    isActive: Boolean,
    isLiked: Boolean,
    onPlay: () -> Unit,
    onToggleLike: () -> Unit,
    onAddToPlaylist: (() -> Unit)? = null,
    onPlayNext: (() -> Unit)? = null,
    onAddToQueue: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val reduceMotion = NatkiTheme.reduceMotion
    val haptics = LocalHapticFeedback.current
    val shape = RoundedCornerShape(12.dp)
    var menuExpanded by remember { mutableStateOf(false) }

    val animMs = if (reduceMotion) 0 else NatkiMotion.TOGGLE_MS
    val rowBg by animateColorAsState(
        targetValue = if (isActive) colors.surfaceHover else Color.Transparent,
        animationSpec = tween(animMs, easing = NatkiMotion.IosEasing),
        label = "trackRowBg",
    )
    val rowBorder by animateColorAsState(
        targetValue = if (isActive) colors.borderGlass else Color.Transparent,
        animationSpec = tween(animMs, easing = NatkiMotion.IosEasing),
        label = "trackRowBorder",
    )
    val titleColor by animateColorAsState(
        targetValue = if (isActive) colors.accent else colors.textPrimary,
        animationSpec = tween(animMs, easing = NatkiMotion.IosEasing),
        label = "trackRowTitle",
    )
    val likeColor by animateColorAsState(
        targetValue = if (isLiked) colors.accent else colors.textSecondary,
        animationSpec = tween(animMs, easing = NatkiMotion.IosEasing),
        label = "trackRowLike",
    )

    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(rowBg)
            .border(1.dp, rowBorder, shape)
            .clickable(onClick = onPlay)
            .padding(start = 10.dp, end = 4.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ArtworkBox(url = track.thumbnail, size = 48.dp, cornerRadius = 8.dp)
        Spacer(Modifier.width(12.dp))
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                text = track.title,
                color = titleColor,
                fontSize = 14.sp,
                fontWeight = if (isActive) FontWeight.SemiBold else FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            val meta = buildString {
                append(track.artist.ifBlank { strings.unknownArtist })
                track.durationSecs?.takeIf { it > 0L }?.let { secs ->
                    append(" · ")
                    append(formatDurationMs(secs * 1000L))
                }
            }
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(5.dp),
            ) {
                OfflineBadge(track.id)
                Text(
                    text = meta,
                    style = TextStyle(fontFeatureSettings = "tnum"),
                    color = colors.textSecondary,
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        IconButton(
            onClick = {
                haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                onToggleLike()
            },
            modifier = Modifier.size(48.dp),
        ) {
            Icon(
                imageVector = if (isLiked) Icons.Filled.Favorite else Icons.Outlined.FavoriteBorder,
                contentDescription = if (isLiked) strings.unlike else strings.like,
                tint = likeColor,
                modifier = Modifier.size(20.dp),
            )
        }
        if (onAddToPlaylist != null || onPlayNext != null || onAddToQueue != null) {
            Box {
                IconButton(
                    onClick = { menuExpanded = true },
                    modifier = Modifier.size(48.dp),
                ) {
                    Icon(
                        imageVector = Icons.Outlined.MoreVert,
                        contentDescription = strings.moreOptions,
                        tint = colors.textSecondary,
                        modifier = Modifier.size(20.dp),
                    )
                }
                DropdownMenu(
                    expanded = menuExpanded,
                    onDismissRequest = { menuExpanded = false },
                    containerColor = colors.surfaceHover,
                ) {
                    if (onPlayNext != null) {
                        DropdownMenuItem(
                            text = { Text(strings.playNext, color = colors.textPrimary) },
                            leadingIcon = {
                                Icon(Icons.AutoMirrored.Outlined.PlaylistPlay, contentDescription = null, tint = colors.textSecondary)
                            },
                            onClick = {
                                menuExpanded = false
                                onPlayNext()
                            },
                        )
                    }
                    if (onAddToQueue != null) {
                        DropdownMenuItem(
                            text = { Text(strings.addToQueue, color = colors.textPrimary) },
                            leadingIcon = {
                                Icon(Icons.AutoMirrored.Outlined.QueueMusic, contentDescription = null, tint = colors.textSecondary)
                            },
                            onClick = {
                                menuExpanded = false
                                onAddToQueue()
                            },
                        )
                    }
                    if (onAddToPlaylist != null) {
                        DropdownMenuItem(
                            text = { Text(strings.addToPlaylist, color = colors.textPrimary) },
                            leadingIcon = {
                                Icon(Icons.AutoMirrored.Outlined.PlaylistAdd, contentDescription = null, tint = colors.textSecondary)
                            },
                            onClick = {
                                menuExpanded = false
                                onAddToPlaylist()
                            },
                        )
                    }
                    OfflineMenuItems(track, onDone = { menuExpanded = false })
                }
            }
        }
    }
}
