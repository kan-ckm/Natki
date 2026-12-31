package app.natki.mobile.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.QueueMusic
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.outlined.History
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.ui.components.DropletStyle
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.PlanetLoading
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography

private enum class HomeMode {
    DESK,
    ZEN,
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HomeScreen(
    state: NatkiUiState,
    currentTrackId: String?,
    onSetZenMode: (Boolean) -> Unit,
    onPlayQueue: (List<Track>, Int) -> Unit,
    onOpenLiked: () -> Unit,
    onOpenUserPlaylist: (UserPlaylist) -> Unit,
    onOpenCollection: (String, CollectionKind, String, String) -> Unit,
    onToggleLike: (Track) -> Unit,
    onAddToPlaylist: (Track) -> Unit,
    onPlayNext: (Track) -> Unit,
    onAddToQueue: (Track) -> Unit,
    onRefresh: () -> Unit,
    onOpenSettings: () -> Unit,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val mode = if (state.homeZenMode) HomeMode.ZEN else HomeMode.DESK

    PullToRefreshBox(
        isRefreshing = state.isLoadingHome && state.homeSections.isNotEmpty(),
        onRefresh = onRefresh,
        modifier = Modifier.fillMaxSize(),
    ) {
        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 164.dp),
            verticalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            item {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .size(38.dp)
                                .clip(RoundedCornerShape(10.dp))
                                .background(colors.artworkScrim)
                                .border(1.dp, colors.borderSubtle, RoundedCornerShape(10.dp)),
                            contentAlignment = Alignment.Center,
                        ) {
                            Image(
                                painter = painterResource(R.drawable.natki_logo),
                                contentDescription = "Natki",
                                contentScale = ContentScale.Fit,
                                modifier = Modifier.size(36.dp),
                            )
                        }
                        Column {
                            Text(
                                text = "Natki",
                                style = NatkiTypography.display(24f, colors.textPrimary),
                            )
                            Text(
                                text = state.version,
                                style = NatkiTypography.mono(11f, colors.textTertiary),
                            )
                        }
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        NatkiDropletSegmentedBar(
                            items = HomeMode.entries,
                            selected = mode,
                            onSelect = { onSetZenMode(it == HomeMode.ZEN) },
                            label = { if (it == HomeMode.DESK) strings.modeDesk else strings.modeZen },
                            style = DropletStyle.PILL,
                            containerHeight = 40.dp,
                            cornerRadius = 12.dp,
                            modifier = Modifier.width(156.dp),
                        )
                        IconButton(onClick = onOpenSettings, modifier = Modifier.size(48.dp)) {
                            Icon(
                                imageVector = Icons.Outlined.Settings,
                                contentDescription = strings.navSettings,
                                tint = colors.textSecondary,
                            )
                        }
                    }
                }
            }

            // Personal Music Desk Bento Quick Resume (2-column compact tiles)
            item {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        BentoTile(
                            title = strings.filterLiked,
                            subtitle = strings.songsCount(state.likedSongs.size),
                            modifier = Modifier.weight(1f),
                            onClick = onOpenLiked,
                            leading = {
                                Box(
                                    modifier = Modifier
                                        .size(42.dp)
                                        .clip(RoundedCornerShape(10.dp))
                                        .background(colors.accent),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Icon(
                                        imageVector = Icons.Filled.Favorite,
                                        contentDescription = null,
                                        tint = colors.accentInk,
                                        modifier = Modifier.size(20.dp),
                                    )
                                }
                            },
                        )
                        BentoTile(
                            title = strings.filterHistory,
                            subtitle = strings.songsCount(state.recentSongs.size),
                            modifier = Modifier.weight(1f),
                            onClick = {
                                if (state.recentSongs.isNotEmpty()) {
                                    onPlayQueue(state.recentSongs, 0)
                                }
                            },
                            leading = {
                                val recentThumb = state.recentSongs.firstOrNull()?.thumbnail.orEmpty()
                                if (recentThumb.isNotBlank()) {
                                    ArtworkBox(url = recentThumb, size = 42.dp, cornerRadius = 10.dp)
                                } else {
                                    Box(
                                        modifier = Modifier
                                            .size(42.dp)
                                            .clip(RoundedCornerShape(10.dp))
                                            .background(colors.surfaceHover),
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        Icon(
                                            imageVector = Icons.Outlined.History,
                                            contentDescription = null,
                                            tint = colors.textSecondary,
                                            modifier = Modifier.size(20.dp),
                                        )
                                    }
                                }
                            },
                        )
                    }

                    val quickPlaylists = state.playlists.take(2)
                    if (quickPlaylists.isNotEmpty()) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            quickPlaylists.forEach { pl ->
                                BentoTile(
                                    title = pl.name,
                                    subtitle = if (pl.isPinned) {
                                        "${strings.pinnedLabel} · ${strings.songsCount(pl.songCount)}"
                                    } else {
                                        strings.songsCount(pl.songCount)
                                    },
                                    modifier = Modifier.weight(1f),
                                    onClick = { onOpenUserPlaylist(pl) },
                                    leading = {
                                        val thumb = pl.songs.firstOrNull()?.thumbnail.orEmpty()
                                        if (thumb.isNotBlank()) {
                                            ArtworkBox(url = thumb, size = 42.dp, cornerRadius = 10.dp)
                                        } else {
                                            Box(
                                                modifier = Modifier
                                                    .size(42.dp)
                                                    .clip(RoundedCornerShape(10.dp))
                                                    .background(colors.surfaceHover),
                                                contentAlignment = Alignment.Center,
                                            ) {
                                                Icon(
                                                    imageVector = if (pl.isPinned) Icons.Outlined.PushPin else Icons.AutoMirrored.Outlined.QueueMusic,
                                                    contentDescription = null,
                                                    tint = colors.textSecondary,
                                                    modifier = Modifier.size(19.dp),
                                                )
                                            }
                                        }
                                    },
                                )
                            }
                            if (quickPlaylists.size == 1) {
                                Spacer(modifier = Modifier.weight(1f))
                            }
                        }
                    }
                }
            }

            if (state.recentSongs.isNotEmpty()) {
                item {
                    Text(
                        text = strings.recentlyPlayed,
                        color = colors.textPrimary,
                        fontSize = 17.sp,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.padding(bottom = 10.dp),
                    )
                    LazyRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        itemsIndexed(state.recentSongs.take(12)) { index, track ->
                            Column(
                                modifier = Modifier
                                    .width(126.dp)
                                    .clickable { onPlayQueue(state.recentSongs, index) },
                            ) {
                                ArtworkBox(url = track.thumbnail, size = 126.dp, cornerRadius = 12.dp)
                                Spacer(Modifier.height(6.dp))
                                Text(
                                    text = track.title,
                                    color = colors.textPrimary,
                                    fontSize = 13.sp,
                                    fontWeight = FontWeight.Medium,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    text = track.artist.ifBlank { strings.unknownArtist },
                                    color = colors.textSecondary,
                                    fontSize = 11.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                    }
                }
            }

            if (state.homeZenMode) {
                item {
                    SurfaceCard {
                        Text(
                            text = strings.zenModeHint,
                            color = colors.textSecondary,
                            fontSize = 13.sp,
                            lineHeight = 18.sp,
                        )
                    }
                }
            } else {
                if (state.isLoadingHome && state.homeSections.isEmpty()) {
                    item {
                        PlanetLoading()
                    }
                }

                if (!state.isLoadingHome && state.homeSections.isEmpty()) {
                    item {
                        PlanetNote(
                            title = if (state.homeError != null) strings.homeLoadErrorTitle else strings.homeEmptyTitle,
                            hint = state.homeError ?: strings.homeEmptyHint,
                            actions = { HomeRetry(onRefresh, onSetZenMode) },
                        )
                    }
                }

                itemsIndexed(state.homeSections, key = { _, s -> s.id }) { sectionIndex, section ->
                    val collections = section.items.filterIsInstance<HomeItem.Collection>()
                    val songs = section.items.filterIsInstance<HomeItem.Song>().map { it.track }

                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(
                                text = String.format(java.util.Locale.US, "%02d", sectionIndex + 1),
                                style = NatkiTypography.mono(11f, colors.textTertiary),
                            )
                            Text(
                                text = section.title,
                                style = NatkiTypography.display(17f, colors.textPrimary, FontWeight.SemiBold),
                            )
                        }
                        if (collections.isNotEmpty()) {
                            LazyRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                items(collections, key = { it.key }) { item ->
                                    CollectionCard(
                                        item = item,
                                        onClick = {
                                            onOpenCollection(item.id, item.kind, item.title, item.thumbnail)
                                        },
                                    )
                                }
                            }
                        }
                        if (songs.isNotEmpty()) {
                            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                songs.take(6).forEachIndexed { index, track ->
                                    TrackRow(
                                        track = track,
                                        isActive = track.id == currentTrackId,
                                        isLiked = track.id in state.likedIds,
                                        onPlay = { onPlayQueue(songs, index) },
                                        onToggleLike = { onToggleLike(track) },
                                        onAddToPlaylist = { onAddToPlaylist(track) },
                                        onPlayNext = { onPlayNext(track) },
                                        onAddToQueue = { onAddToQueue(track) },
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/** Try again, or carry on with what is on the phone. */
@Composable
private fun HomeRetry(onRefresh: () -> Unit, onSetZenMode: (Boolean) -> Unit) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Button(
            onClick = onRefresh,
            colors = ButtonDefaults.buttonColors(containerColor = colors.accent, contentColor = colors.accentInk),
        ) {
            Text(strings.retry)
        }
        Button(
            onClick = { onSetZenMode(true) },
            colors = ButtonDefaults.buttonColors(containerColor = colors.surfaceHover, contentColor = colors.textPrimary),
        ) {
            Text(strings.switchToZen)
        }
    }
}

@Composable
private fun BentoTile(
    title: String,
    subtitle: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    leading: @Composable () -> Unit,
) {
    val colors = NatkiTheme.colors
    val shape = RoundedCornerShape(14.dp)
    Row(
        modifier = modifier
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.borderSubtle, shape)
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        leading()
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                color = colors.textPrimary,
                fontSize = 13.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = subtitle,
                color = colors.textSecondary,
                fontSize = 11.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun CollectionCard(
    item: HomeItem.Collection,
    onClick: () -> Unit,
) {
    val colors = NatkiTheme.colors
    Column(
        modifier = Modifier
            .width(142.dp)
            .clickable(onClick = onClick),
    ) {
        ArtworkBox(url = item.thumbnail, size = 142.dp, cornerRadius = 14.dp)
        Spacer(Modifier.height(7.dp))
        Text(
            text = item.title,
            color = colors.textPrimary,
            fontSize = 13.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 2,
            lineHeight = 17.sp,
            overflow = TextOverflow.Ellipsis,
        )
        if (item.subtitle.isNotBlank()) {
            Text(
                text = item.subtitle,
                color = colors.textSecondary,
                fontSize = 11.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
