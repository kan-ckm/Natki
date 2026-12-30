package app.natki.mobile.ui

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
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.History
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.SearchScope
import app.natki.mobile.core.Track
import app.natki.mobile.ui.components.DropletStyle
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.theme.NatkiTheme

@Composable
fun SearchScreen(
    state: NatkiUiState,
    currentTrackId: String?,
    onQueryChange: (String) -> Unit,
    onScopeChange: (SearchScope) -> Unit,
    onSubmitSearch: (String?) -> Unit,
    onRemoveRecentSearch: (String) -> Unit,
    onClearRecentSearches: () -> Unit,
    onPlayQueue: (List<Track>, Int) -> Unit,
    onOpenCollection: (String, CollectionKind, String, String) -> Unit,
    onToggleLike: (Track) -> Unit,
    onAddToPlaylist: (Track) -> Unit,
    onPlayNext: (Track) -> Unit,
    onAddToQueue: (Track) -> Unit,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings

    Column(
        modifier = Modifier
            .fillMaxSize()
            .imePadding()
            .padding(horizontal = 16.dp),
    ) {
        Text(
            text = strings.navSearch,
            color = colors.textPrimary,
            fontSize = 26.sp,
            fontWeight = FontWeight.Bold,
            letterSpacing = (-0.5).sp,
            modifier = Modifier.padding(top = 12.dp, bottom = 12.dp),
        )
        OutlinedTextField(
            value = state.searchQuery,
            onValueChange = onQueryChange,
            modifier = Modifier.fillMaxWidth(),
            placeholder = { Text(strings.searchPlaceholder, color = colors.textTertiary) },
            leadingIcon = {
                Icon(
                    imageVector = Icons.Outlined.Search,
                    contentDescription = null,
                    tint = colors.textSecondary,
                )
            },
            trailingIcon = {
                if (state.searchQuery.isNotEmpty()) {
                    IconButton(onClick = { onQueryChange("") }, modifier = Modifier.size(48.dp)) {
                        Icon(
                            imageVector = Icons.Outlined.Close,
                            contentDescription = strings.clear,
                            tint = colors.textSecondary,
                        )
                    }
                }
            },
            singleLine = true,
            shape = RoundedCornerShape(14.dp),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { onSubmitSearch(null) }),
            colors = OutlinedTextFieldDefaults.colors(
                focusedContainerColor = colors.surface,
                unfocusedContainerColor = colors.surface,
                focusedBorderColor = colors.borderGlass,
                unfocusedBorderColor = colors.borderSubtle,
                focusedTextColor = colors.textPrimary,
                unfocusedTextColor = colors.textPrimary,
                cursorColor = colors.accent,
            ),
        )

        Spacer(Modifier.height(10.dp))
        NatkiDropletSegmentedBar(
            items = SearchScope.entries,
            selected = state.searchScope,
            onSelect = onScopeChange,
            label = { scope ->
                when (scope) {
                    SearchScope.SONGS -> strings.searchScopeSongs
                    SearchScope.PLAYLISTS -> strings.searchScopePlaylists
                    SearchScope.ALBUMS -> strings.searchScopeAlbums
                }
            },
            style = DropletStyle.PILL,
        )

        if (state.isSearching) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(vertical = 36.dp),
                contentAlignment = Alignment.Center,
            ) {
                CircularProgressIndicator(color = colors.accent, strokeWidth = 2.dp)
            }
        } else if (state.searchError != null) {
            Box(modifier = Modifier.padding(top = 16.dp)) {
                SurfaceCard {
                    Text(
                        text = state.searchError,
                        color = colors.errorText,
                        fontSize = 13.sp,
                    )
                }
            }
        } else if (state.searchItems.isEmpty()) {
            if (state.searchQuery.isBlank() && state.recentSearches.isNotEmpty()) {
                LazyColumn(
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(top = 12.dp),
                    contentPadding = PaddingValues(bottom = 164.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    item {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                text = strings.recentSearchesTitle,
                                color = colors.textTertiary,
                                fontSize = 12.sp,
                                fontWeight = FontWeight.SemiBold,
                            )
                            TextButton(onClick = onClearRecentSearches) {
                                Text(strings.clear, color = colors.textSecondary, fontSize = 12.sp)
                            }
                        }
                    }
                    items(state.recentSearches, key = { it }) { query ->
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(12.dp))
                                .clickable { onSubmitSearch(query) }
                                .padding(start = 8.dp, end = 2.dp, top = 4.dp, bottom = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Icon(
                                imageVector = Icons.Outlined.History,
                                contentDescription = null,
                                tint = colors.textTertiary,
                                modifier = Modifier.size(18.dp),
                            )
                            Spacer(Modifier.width(12.dp))
                            Text(
                                text = query,
                                color = colors.textPrimary,
                                fontSize = 14.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f),
                            )
                            IconButton(
                                onClick = { onRemoveRecentSearch(query) },
                                modifier = Modifier.size(48.dp),
                            ) {
                                Icon(
                                    imageVector = Icons.Outlined.Close,
                                    contentDescription = strings.delete,
                                    tint = colors.textTertiary,
                                    modifier = Modifier.size(16.dp),
                                )
                            }
                        }
                    }
                }
            } else {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(vertical = 48.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = if (state.searchQuery.isBlank()) strings.searchEmptyIdle else strings.searchEmptyReady,
                        color = colors.textTertiary,
                        fontSize = 13.sp,
                    )
                }
            }
        } else {
            val songPool = state.searchItems.filterIsInstance<HomeItem.Song>().map { it.track }
            LazyColumn(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(top = 12.dp),
                contentPadding = PaddingValues(bottom = 164.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                itemsIndexed(state.searchItems, key = { idx, item -> "${item.key}-$idx" }) { _, item ->
                    when (item) {
                        is HomeItem.Song -> {
                            val songIndex = songPool.indexOfFirst { it.id == item.track.id }.coerceAtLeast(0)
                            TrackRow(
                                track = item.track,
                                isActive = item.track.id == currentTrackId,
                                isLiked = item.track.id in state.likedIds,
                                onPlay = { onPlayQueue(songPool, songIndex) },
                                onToggleLike = { onToggleLike(item.track) },
                                onAddToPlaylist = { onAddToPlaylist(item.track) },
                                onPlayNext = { onPlayNext(item.track) },
                                onAddToQueue = { onAddToQueue(item.track) },
                            )
                        }
                        is HomeItem.Collection -> {
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(RoundedCornerShape(12.dp))
                                    .clickable {
                                        onOpenCollection(item.id, item.kind, item.title, item.thumbnail)
                                    }
                                    .padding(horizontal = 8.dp, vertical = 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                ArtworkBox(url = item.thumbnail, size = 54.dp, cornerRadius = 10.dp)
                                Spacer(Modifier.width(12.dp))
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(
                                        text = item.title,
                                        color = colors.textPrimary,
                                        fontSize = 14.sp,
                                        fontWeight = FontWeight.SemiBold,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    if (item.subtitle.isNotBlank()) {
                                        Text(
                                            text = item.subtitle,
                                            color = colors.textSecondary,
                                            fontSize = 12.sp,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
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
}
