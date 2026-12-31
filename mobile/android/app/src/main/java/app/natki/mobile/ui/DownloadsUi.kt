package app.natki.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.Track
import app.natki.mobile.core.offline.DownloadOrigin
import app.natki.mobile.core.offline.OfflineSong
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.core.offline.SmartConfig
import app.natki.mobile.core.offline.SmartSource
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.components.SheetCard
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import app.natki.mobile.update.formatBytesMb
import kotlinx.coroutines.flow.map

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
    val modifier = Modifier.size(12.dp)
    when (song.status) {
        OfflineStatus.READY -> Glyph(R.drawable.ic_download, strings.statusDownloaded, colors.textSecondary, 12.dp)
        OfflineStatus.QUEUED -> Glyph(R.drawable.ic_clock, strings.statusQueued, colors.textTertiary, 12.dp)
        OfflineStatus.FAILED -> Glyph(R.drawable.ic_info, strings.statusFailed, colors.errorText, 12.dp)
        OfflineStatus.DOWNLOADING -> CircularProgressIndicator(
            progress = { offline.progress[songId] ?: 0f },
            color = colors.accent,
            trackColor = colors.borderSubtle,
            strokeWidth = 1.5.dp,
            modifier = modifier.semantics { contentDescription = strings.statusDownloading },
        )
    }
}

/** The download half of a song's menu, or what became of it. */
@Composable
fun RowScope.DownloadCard(track: Track, close: (() -> Unit) -> Unit) {
    val offline = LocalOfflineUi.current ?: return
    val strings = NatkiTheme.strings.downloads
    val status = offline.songs[track.id]?.status
    val (icon, label) = when (status) {
        null -> R.drawable.ic_download to strings.download
        OfflineStatus.FAILED -> R.drawable.ic_download to strings.retryDownload
        OfflineStatus.READY -> R.drawable.ic_check to strings.statusDownloaded
        OfflineStatus.QUEUED -> R.drawable.ic_clock to strings.statusQueued
        OfflineStatus.DOWNLOADING -> R.drawable.ic_clock to strings.statusDownloading
    }
    SheetCard(icon, label, enabled = status == null || status == OfflineStatus.FAILED) {
        close { offline.actions.onDownload(listOf(track)) }
    }
}

@Composable
fun DownloadRows(track: Track, close: (() -> Unit) -> Unit) {
    val offline = LocalOfflineUi.current ?: return
    val song = offline.songs[track.id] ?: return
    val strings = NatkiTheme.strings.downloads
    SheetGroup {
        if (song.origin == DownloadOrigin.SMART && song.status == OfflineStatus.READY) {
            SheetRow(R.drawable.ic_pin, strings.keepPermanently, { close { offline.actions.onKeep(track.id) } })
        }
        val pending = song.status == OfflineStatus.QUEUED || song.status == OfflineStatus.DOWNLOADING
        SheetRow(
            icon = R.drawable.ic_close,
            label = if (pending) strings.cancelDownload else strings.removeDownload,
            onClick = { close { offline.actions.onRemove(track.id) } },
        )
    }
}

/** Icon-only so Play and Shuffle stay the two labelled actions of a collection. */
@Composable
fun DownloadAllButton(tracks: List<Track>) {
    val offline = LocalOfflineUi.current ?: return
    val strings = NatkiTheme.strings.downloads
    val allReady = tracks.isNotEmpty() && tracks.all { offline.songs[it.id]?.status == OfflineStatus.READY }
    NatkiPill(
        onClick = { offline.actions.onDownload(tracks) },
        icon = if (allReady) R.drawable.ic_check else R.drawable.ic_download,
        iconLabel = if (allReady) strings.statusDownloaded else strings.download,
        enabled = tracks.isNotEmpty() && !allReady,
    )
}

fun LazyListScope.downloadsContent(songs: List<OfflineSong>, wifiOnly: Boolean, onPlayQueue: (List<Track>, Int) -> Unit) {
    item(key = "downloads-summary") {
        val colors = NatkiTheme.colors
        val strings = NatkiTheme.strings.downloads
        if (songs.isEmpty()) {
            PlanetNote(title = strings.emptyDownloadsHint)
        } else {
            val ready = songs.filter { it.status == OfflineStatus.READY }
            val pending = songs.count { it.status == OfflineStatus.QUEUED || it.status == OfflineStatus.DOWNLOADING }
            Column(modifier = Modifier.padding(start = 8.dp, bottom = 6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(
                    text = strings.downloadsSummary(ready.size, formatBytesMb(ready.sumOf { it.bytes }).ifBlank { "0 MB" }),
                    style = NatkiTypography.mono(12f, colors.textSecondary),
                )
                if (pending > 0) {
                    Text(strings.downloadsInProgress(pending), color = colors.textSecondary, fontSize = 12.5.sp)
                    if (wifiOnly && songs.none { it.status == OfflineStatus.DOWNLOADING }) {
                        Text(strings.downloadsWaitingWifi, color = colors.textSecondary, fontSize = 12.5.sp)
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
                    color = NatkiTheme.colors.textSecondary,
                    fontSize = 13.sp,
                    modifier = Modifier.padding(start = 8.dp, top = 10.dp, bottom = 4.dp),
                )
            }
        }
        itemsIndexed(group, key = { _, song -> "download-${song.track.id}" }) { _, song ->
            val track = song.track
            TrackRow(
                track = track,
                onPlay = {
                    // A pending song still plays, streamed on its own; finished ones queue up together
                    val index = playable.indexOf(track)
                    if (index >= 0) onPlayQueue(playable, index) else onPlayQueue(listOf(track), 0)
                },
            )
        }
    }
}

private val SMART_LIMITS_MB = listOf(512, 1024, 2048, 4096)

@Composable
fun DownloadSettings(
    state: NatkiUiState,
    onWifiOnlyChange: (Boolean) -> Unit,
    onSmartChange: (SmartConfig) -> Unit,
    onClearSmart: () -> Unit,
) {
    val strings = NatkiTheme.strings.downloads
    val smart = state.smartDownloads
    val smartSongs = state.offlineSongs.filter { it.origin == DownloadOrigin.SMART }
    val rows = buildList<@Composable () -> Unit> {
        add {
            SettingToggleRow(R.drawable.ic_download, strings.downloadWifiOnlyLabel, strings.downloadWifiOnlyDesc, state.downloadWifiOnly, onWifiOnlyChange)
        }
        add {
            SettingToggleRow(R.drawable.ic_update, strings.smartDownloadsLabel, strings.smartDownloadsDesc, smart.enabled) {
                onSmartChange(smart.copy(enabled = it))
            }
        }
        if (smart.enabled) {
            add {
                SettingChoiceRow(
                    icon = R.drawable.ic_playlist_play,
                    title = strings.smartSourceLabel,
                    items = SmartSource.entries,
                    selected = smart.source,
                    onSelect = { onSmartChange(smart.copy(source = it)) },
                ) { source ->
                    when (source) {
                        SmartSource.BOTH -> strings.smartSourceBoth
                        SmartSource.RECENT -> strings.smartSourceRecent
                        SmartSource.LIKED -> strings.smartSourceLiked
                    }
                }
            }
            add {
                SettingChoiceRow(
                    icon = R.drawable.ic_folder,
                    title = strings.smartLimitLabel,
                    items = SMART_LIMITS_MB,
                    selected = smart.maxMb,
                    onSelect = { onSmartChange(smart.copy(maxMb = it)) },
                ) { mb -> if (mb < 1024) "$mb MB" else "${mb / 1024} GB" }
            }
        }
        if (smartSongs.isNotEmpty()) {
            add {
                val size = formatBytesMb(smartSongs.sumOf { it.bytes }).ifBlank { "0 MB" }
                SettingRow(
                    icon = R.drawable.ic_close,
                    title = strings.clearSmartTitle,
                    note = "${strings.downloadsSummary(smartSongs.size, size)}\n${strings.clearSmartDesc}",
                ) { NatkiPill(onClick = onClearSmart, label = NatkiTheme.strings.clear) }
            }
        }
    }
    SettingsGroup(strings.settingsDownloadsSection, *rows.toTypedArray())
}
