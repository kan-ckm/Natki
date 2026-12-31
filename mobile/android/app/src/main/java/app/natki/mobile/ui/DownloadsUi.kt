package app.natki.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.outlined.DownloadDone
import androidx.compose.material.icons.outlined.ErrorOutline
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.core.Track
import app.natki.mobile.core.offline.DownloadOrigin
import app.natki.mobile.core.offline.OfflineSong
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.core.offline.SmartConfig
import app.natki.mobile.core.offline.SmartSource
import app.natki.mobile.ui.components.DropletStyle
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.update.formatBytesMb

@Immutable
data class OfflineActions(
    val onDownload: (List<Track>) -> Unit,
    val onRemove: (String) -> Unit,
    val onKeep: (String) -> Unit,
)

@Immutable
data class OfflineUi(
    val songs: Map<String, OfflineSong>,
    val progress: Map<String, Float>,
    val actions: OfflineActions,
)

/** Every track row in the app shows download state, so it travels here rather than through each screen. */
val LocalOfflineUi = compositionLocalOf<OfflineUi?> { null }

@Composable
fun OfflineBadge(songId: String) {
    val offline = LocalOfflineUi.current ?: return
    val song = offline.songs[songId] ?: return
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings.downloads
    val modifier = Modifier.size(13.dp)
    when (song.status) {
        OfflineStatus.READY ->
            Icon(Icons.Outlined.DownloadDone, strings.statusDownloaded, modifier, colors.textSecondary)
        OfflineStatus.QUEUED ->
            Icon(Icons.Outlined.Schedule, strings.statusQueued, modifier, colors.textTertiary)
        OfflineStatus.FAILED ->
            Icon(Icons.Outlined.ErrorOutline, strings.statusFailed, modifier, colors.errorText)
        OfflineStatus.DOWNLOADING -> CircularProgressIndicator(
            progress = { offline.progress[songId] ?: 0f },
            color = colors.accent,
            trackColor = colors.borderSubtle,
            strokeWidth = 1.5.dp,
            modifier = modifier.semantics { contentDescription = strings.statusDownloading },
        )
    }
}

@Composable
fun OfflineMenuItems(track: Track, onDone: () -> Unit) {
    val offline = LocalOfflineUi.current ?: return
    val strings = NatkiTheme.strings.downloads
    val song = offline.songs[track.id]
    val actions = offline.actions

    if (song == null || song.status == OfflineStatus.FAILED) {
        OfflineMenuItem(
            label = if (song == null) strings.download else strings.retryDownload,
            icon = Icons.Outlined.Download,
        ) {
            onDone()
            actions.onDownload(listOf(track))
        }
    }
    if (song != null && song.origin == DownloadOrigin.SMART && song.status == OfflineStatus.READY) {
        OfflineMenuItem(strings.keepPermanently, Icons.Outlined.PushPin) {
            onDone()
            actions.onKeep(track.id)
        }
    }
    if (song != null) {
        val pending = song.status == OfflineStatus.QUEUED || song.status == OfflineStatus.DOWNLOADING
        OfflineMenuItem(
            label = if (pending) strings.cancelDownload else strings.removeDownload,
            icon = Icons.Outlined.DeleteOutline,
        ) {
            onDone()
            actions.onRemove(track.id)
        }
    }
}

@Composable
private fun OfflineMenuItem(label: String, icon: ImageVector, onClick: () -> Unit) {
    val colors = NatkiTheme.colors
    DropdownMenuItem(
        text = { Text(label, color = colors.textPrimary) },
        leadingIcon = { Icon(icon, contentDescription = null, tint = colors.textSecondary) },
        onClick = onClick,
    )
}

/** Icon-only so Play and Shuffle stay the two labelled actions of a collection. */
@Composable
fun DownloadAllButton(tracks: List<Track>) {
    val offline = LocalOfflineUi.current ?: return
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings.downloads
    val allReady = tracks.isNotEmpty() && tracks.all { offline.songs[it.id]?.status == OfflineStatus.READY }
    IconButton(
        onClick = { offline.actions.onDownload(tracks) },
        enabled = tracks.isNotEmpty() && !allReady,
        modifier = Modifier.size(48.dp),
    ) {
        Icon(
            imageVector = if (allReady) Icons.Outlined.DownloadDone else Icons.Outlined.Download,
            contentDescription = if (allReady) strings.statusDownloaded else strings.download,
            tint = if (allReady) colors.textTertiary else colors.textPrimary,
        )
    }
}

fun LazyListScope.downloadsContent(
    songs: List<OfflineSong>,
    wifiOnly: Boolean,
    currentTrackId: String?,
    likedIds: Set<String>,
    onPlayQueue: (List<Track>, Int) -> Unit,
    onToggleLike: (Track) -> Unit,
    onAddToPlaylist: (Track) -> Unit,
    onPlayNext: (Track) -> Unit,
    onAddToQueue: (Track) -> Unit,
) {
    item(key = "downloads-summary") {
        val colors = NatkiTheme.colors
        val strings = NatkiTheme.strings.downloads
        if (songs.isEmpty()) {
            PlanetNote(title = strings.emptyDownloadsHint)
        } else {
            SurfaceCard {
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    val ready = songs.filter { it.status == OfflineStatus.READY }
                    val pending = songs.count {
                        it.status == OfflineStatus.QUEUED || it.status == OfflineStatus.DOWNLOADING
                    }
                    Text(
                        text = strings.downloadsSummary(ready.size, formatBytesMb(ready.sumOf { it.bytes }).ifBlank { "0 MB" }),
                        color = colors.textPrimary,
                        fontSize = 15.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                    if (pending > 0) {
                        Text(strings.downloadsInProgress(pending), color = colors.textSecondary, fontSize = 12.sp)
                        if (wifiOnly && songs.none { it.status == OfflineStatus.DOWNLOADING }) {
                            Text(strings.downloadsWaitingWifi, color = colors.textSecondary, fontSize = 12.sp)
                        }
                    }
                }
            }
        }
    }

    val groups = listOf(DownloadOrigin.MANUAL, DownloadOrigin.SMART)
        .map { origin -> origin to songs.filter { it.origin == origin } }
        .filter { it.second.isNotEmpty() }
    val playable = groups.flatMap { it.second }.filter { it.status == OfflineStatus.READY }.map { it.track }

    for ((origin, group) in groups) {
        if (groups.size > 1) {
            item(key = "downloads-header-$origin") {
                val strings = NatkiTheme.strings.downloads
                Text(
                    text = if (origin == DownloadOrigin.SMART) strings.smartSection else strings.manualSection,
                    color = NatkiTheme.colors.textTertiary,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.padding(start = 4.dp, top = 8.dp),
                )
            }
        }
        itemsIndexed(group, key = { _, song -> "download-${song.track.id}" }) { _, song ->
            val track = song.track
            TrackRow(
                track = track,
                isActive = track.id == currentTrackId,
                isLiked = track.id in likedIds,
                onPlay = {
                    // A pending song still plays, streamed on its own; finished ones queue up together
                    val index = playable.indexOf(track)
                    if (index >= 0) onPlayQueue(playable, index) else onPlayQueue(listOf(track), 0)
                },
                onToggleLike = { onToggleLike(track) },
                onAddToPlaylist = { onAddToPlaylist(track) },
                onPlayNext = { onPlayNext(track) },
                onAddToQueue = { onAddToQueue(track) },
            )
        }
    }
}

private val SMART_LIMITS_MB = listOf(512, 1024, 2048, 4096)

@Composable
fun DownloadSettingsCard(
    state: NatkiUiState,
    onWifiOnlyChange: (Boolean) -> Unit,
    onSmartChange: (SmartConfig) -> Unit,
    onClearSmart: () -> Unit,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings.downloads
    val smart = state.smartDownloads
    val smartSongs = state.offlineSongs.filter { it.origin == DownloadOrigin.SMART }

    SurfaceCard {
        Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
            SettingToggleRow(
                title = strings.downloadWifiOnlyLabel,
                description = strings.downloadWifiOnlyDesc,
                checked = state.downloadWifiOnly,
                onCheckedChange = onWifiOnlyChange,
            )
            SettingToggleRow(
                title = strings.smartDownloadsLabel,
                description = strings.smartDownloadsDesc,
                checked = smart.enabled,
                onCheckedChange = { onSmartChange(smart.copy(enabled = it)) },
            )
            if (smart.enabled) {
                SettingPicker(strings.smartSourceLabel) {
                    NatkiDropletSegmentedBar(
                        items = SmartSource.entries,
                        selected = smart.source,
                        onSelect = { onSmartChange(smart.copy(source = it)) },
                        label = { source ->
                            when (source) {
                                SmartSource.BOTH -> strings.smartSourceBoth
                                SmartSource.RECENT -> strings.smartSourceRecent
                                SmartSource.LIKED -> strings.smartSourceLiked
                            }
                        },
                        style = DropletStyle.ACCENT,
                    )
                }
                SettingPicker(strings.smartLimitLabel) {
                    NatkiDropletSegmentedBar(
                        items = SMART_LIMITS_MB,
                        selected = smart.maxMb,
                        onSelect = { onSmartChange(smart.copy(maxMb = it)) },
                        label = { mb -> if (mb < 1024) "$mb MB" else "${mb / 1024} GB" },
                        style = DropletStyle.ACCENT,
                    )
                }
            }
            if (smartSongs.isNotEmpty()) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
                        Text(
                            text = strings.clearSmartTitle,
                            color = colors.textPrimary,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Medium,
                        )
                        Text(
                            text = strings.downloadsSummary(
                                smartSongs.size,
                                formatBytesMb(smartSongs.sumOf { it.bytes }).ifBlank { "0 MB" },
                            ),
                            color = colors.textSecondary,
                            fontSize = 12.sp,
                        )
                        Text(strings.clearSmartDesc, color = colors.textSecondary, fontSize = 12.sp)
                    }
                    Button(
                        onClick = onClearSmart,
                        colors = ButtonDefaults.buttonColors(
                            containerColor = colors.surfaceHover,
                            contentColor = colors.textPrimary,
                        ),
                    ) {
                        Text(NatkiTheme.strings.clear)
                    }
                }
            }
        }
    }
}

@Composable
private fun SettingPicker(label: String, content: @Composable () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(
            text = label,
            color = NatkiTheme.colors.textPrimary,
            fontSize = 14.sp,
            fontWeight = FontWeight.Medium,
        )
        content()
    }
}
