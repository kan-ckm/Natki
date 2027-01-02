package app.natki.mobile.ui

import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.Track
import app.natki.mobile.core.offline.DownloadOrigin
import app.natki.mobile.core.offline.OfflineSong
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.core.offline.SmartConfig
import app.natki.mobile.core.offline.SmartRun
import app.natki.mobile.core.offline.SmartSource
import app.natki.mobile.core.phone.isOnPhone
import app.natki.mobile.ui.components.NatkiDialog
import app.natki.mobile.ui.components.SheetCard
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.components.Swap
import app.natki.mobile.ui.components.stepsAside
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import app.natki.mobile.update.formatBytesMb
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.withContext

@Immutable
data class OfflineActions(
    val onDownload: (List<Track>) -> Unit,
    val onRemove: (Set<String>) -> Unit,
    val onKeep: (String) -> Unit,
    val onPause: (Boolean) -> Unit,
)

@Immutable
data class OfflineUi(
    val songs: Map<String, OfflineSong>,
    /** Read only where it is drawn, it moves many times a song. */
    val progress: State<Map<String, Float>>,
    val isPaused: Boolean,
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
            progress = { offline.progress.value[songId] ?: 0f },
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
    when (status) {
        null -> SheetCard(R.drawable.ic_download, strings.download) { close { offline.actions.onDownload(listOf(track)) } }
        OfflineStatus.FAILED -> SheetCard(R.drawable.ic_download, strings.retryDownload) { close { offline.actions.onDownload(listOf(track)) } }
        OfflineStatus.READY -> SheetCard(R.drawable.ic_download_done, strings.statusDownloaded, enabled = false, isActive = true) {}
        OfflineStatus.QUEUED, OfflineStatus.DOWNLOADING ->
            SheetCard(R.drawable.ic_close, strings.cancelDownload, isActive = true, progress = offline.progress.value[track.id] ?: 0f) {
                close { offline.actions.onRemove(setOf(track.id)) }
            }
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
            icon = if (pending) R.drawable.ic_close else R.drawable.ic_trash,
            label = if (pending) strings.cancelDownload else strings.removeDownload,
            onClick = { close { offline.actions.onRemove(setOf(track.id)) } },
        )
    }
}

/** Where a playlist or an album stands as a whole. */
enum class DownloadStep { NONE, RUNNING, DONE }

fun OfflineUi.stepOf(tracks: List<Track>): DownloadStep {
    val states = tracks.map { songs[it.id]?.status }
    return when {
        states.isEmpty() -> DownloadStep.NONE
        states.any { it == OfflineStatus.QUEUED || it == OfflineStatus.DOWNLOADING } -> DownloadStep.RUNNING
        states.all { it == OfflineStatus.READY } -> DownloadStep.DONE
        else -> DownloadStep.NONE
    }
}

private fun OfflineUi.onTheWay(tracks: List<Track>): Set<String> =
    tracks.map { it.id }.filterTo(HashSet()) { id -> songs[id]?.status.let { it != null && it != OfflineStatus.READY } }

/** Downloads everything, stops that again, or takes it off the phone: the same place for all three. */
@Composable
fun DownloadAllButton(all: List<Track>) {
    val offline = LocalOfflineUi.current ?: return
    val tracks = remember(all) { all.filterNot { isOnPhone(it.id) } }
    // Nothing but files that are here already
    if (tracks.isEmpty() && all.isNotEmpty()) return
    val strings = NatkiTheme.strings.downloads
    var confirm by remember { mutableStateOf(false) }
    when (offline.stepOf(tracks)) {
        DownloadStep.NONE -> CircleAction(R.drawable.ic_download, strings.download, { offline.actions.onDownload(tracks) }, enabled = tracks.isNotEmpty())
        DownloadStep.RUNNING -> {
            val done = tracks.count { offline.songs[it.id]?.status == OfflineStatus.READY } / tracks.size.coerceAtLeast(1).toFloat()
            CircleAction(R.drawable.ic_close, strings.cancelDownload, { offline.actions.onRemove(offline.onTheWay(tracks)) }, progress = done)
        }
        DownloadStep.DONE -> CircleAction(R.drawable.ic_download_done, strings.removeDownload, { confirm = true }, isActive = true)
    }
    if (confirm) RemoveDialog(tracks.mapNotNull { offline.songs[it.id] }, offline.actions.onRemove) { confirm = false }
}

/** The same as a row, for the menu of a playlist. */
@Composable
fun DownloadAllRow(all: List<Track>, close: (() -> Unit) -> Unit, askToRemove: () -> Unit) {
    val offline = LocalOfflineUi.current ?: return
    val tracks = remember(all) { all.filterNot { isOnPhone(it.id) } }
    val strings = NatkiTheme.strings.downloads
    if (tracks.isEmpty()) return
    when (offline.stepOf(tracks)) {
        DownloadStep.NONE -> SheetRow(R.drawable.ic_download, strings.download, { close { offline.actions.onDownload(tracks) } })
        DownloadStep.RUNNING -> SheetRow(R.drawable.ic_close, strings.cancelDownload, { close { offline.actions.onRemove(offline.onTheWay(tracks)) } })
        DownloadStep.DONE -> SheetRow(R.drawable.ic_trash, strings.removeDownload, { close(askToRemove) })
    }
}

@Composable
fun RemoveDialog(songs: List<OfflineSong>, remove: (Set<String>) -> Unit, onDismiss: () -> Unit) {
    val strings = NatkiTheme.strings
    val words = strings.downloads
    NatkiDialog(
        title = words.removeTitle(songs.size),
        onDismiss = onDismiss,
        confirm = strings.delete,
        onConfirm = {
            onDismiss()
            remove(songs.mapTo(HashSet()) { it.track.id })
        },
        danger = true,
        dismiss = strings.screens.keepIt,
    ) {
        Text(words.removeNote(formatStorage(songs.sumOf { it.bytes })), color = NatkiTheme.colors.textSecondary, fontSize = 14.sp, lineHeight = 20.sp)
    }
}

/** What is still on its way comes first, then the songs that are there. */
@Composable
fun DownloadsPage(songs: List<OfflineSong>, wifiOnly: Boolean, isCovered: Boolean, play: (songs: List<Track>, start: Int, shuffle: Boolean?) -> Unit) {
    val offline = LocalOfflineUi.current ?: return
    val words = NatkiTheme.strings.downloads
    val (ready, pending) = remember(songs) {
        val (there, coming) = songs.partition { it.status == OfflineStatus.READY }
        // In the order they will come in
        there.sortedBy { it.origin } to coming.sortedWith(compareBy({ PENDING_ORDER.indexOf(it.status) }, { it.addedAtMs }))
    }
    val playable = remember(ready) { ready.map { it.track } }
    // Null while nothing is being chosen
    var picked by remember { mutableStateOf<Set<String>?>(null) }
    var removing by remember { mutableStateOf<List<OfflineSong>?>(null) }
    var cancelling by remember { mutableStateOf(false) }
    val chosen = picked?.let { ids -> ready.filter { it.track.id in ids } }
    LaunchedEffect(ready.isEmpty()) { if (ready.isEmpty()) picked = null }
    // The last song may come in while the question is still open
    LaunchedEffect(pending.isEmpty()) { if (pending.isEmpty()) cancelling = false }
    BackHandler(enabled = picked != null && !isCovered) { picked = null }
    EditsInDock(
        chosen?.takeIf { !isCovered }?.let { those ->
            val remove = ChosenTool(R.drawable.ic_trash, words.removeCount(those.size), enabled = those.isNotEmpty(), isDanger = true) { removing = those }
            Editing(those.size, listOf(remove)) { picked = null }
        },
    )

    SongList(rememberLazyListState()) {
        item(key = "storage") { StorageBar(ready) }
        if (ready.isNotEmpty()) {
            item(key = "tools") {
                val strings = NatkiTheme.strings
                Swap(chosen != null, Modifier.fillMaxWidth()) { isPicking ->
                    Row(
                        Modifier.padding(horizontal = TEXT_EDGE - PAGE_EDGE, vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        if (!isPicking) {
                            HeroPill(strings.play, R.drawable.ic_play, { play(playable, 0, false) })
                            CircleAction(R.drawable.ic_shuffle, strings.shuffle, { play(playable, 0, true) })
                            Spacer(Modifier.weight(1f))
                            ToolChip(R.drawable.ic_select, strings.screens.edit) { picked = emptySet() }
                        } else {
                            val all = chosen?.size == ready.size
                            Spacer(Modifier.weight(1f))
                            ToolChip(R.drawable.ic_select, if (all) words.selectNone else words.selectAll) { picked = if (all) emptySet() else playable.mapTo(HashSet()) { it.id } }
                        }
                    }
                }
            }
        }
        if (pending.isNotEmpty() && chosen == null) {
            item(key = "pending") { Box(stepsAside()) { PendingHeading(pending, wifiOnly, offline) { cancelling = true } } }
            items(pending, key = { "pending-${it.track.id}" }, contentType = { "pending" }) { song ->
                PendingRow(song, offline, stepsAside()) { play(listOf(song.track), 0, null) }
            }
        }
        for (origin in listOf(DownloadOrigin.MANUAL, DownloadOrigin.SMART)) {
            val group = ready.filter { it.origin == origin }
            if (group.isEmpty()) continue
            if (group.size < ready.size || pending.isNotEmpty() && chosen == null) {
                item(key = "header-$origin") { Box(stepsAside()) { ListHeading(if (origin == DownloadOrigin.SMART) words.smartSection else words.manualSection, isFirst = false) } }
            }
            items(group, key = { it.track.id }, contentType = { "song" }) { song ->
                val id = song.track.id
                TrackRow(
                    track = song.track,
                    onPlay = { play(playable, playable.indexOf(song.track), null) },
                    modifier = stepsAside(),
                    picking = Picking(isOn = chosen != null, isPicked = id in picked.orEmpty(), detail = formatStorage(song.bytes)) {
                        picked = picked.orEmpty().let { if (id in it) it - id else it + id }
                    },
                )
            }
        }
    }

    removing?.let { those ->
        RemoveDialog(those, remove = {
            picked = null
            offline.actions.onRemove(it)
        }) { removing = null }
    }
    if (cancelling) {
        val ids = pending.mapTo(HashSet()) { it.track.id }
        NatkiDialog(
            title = words.cancelTitle(ids.size),
            onDismiss = { cancelling = false },
            confirm = words.cancelAll,
            onConfirm = {
                cancelling = false
                offline.actions.onRemove(ids)
            },
            danger = true,
            dismiss = words.keepDownloading,
        ) {}
    }
}

@Composable
private fun PendingHeading(pending: List<OfflineSong>, wifiOnly: Boolean, offline: OfflineUi, cancelAll: () -> Unit) {
    val strings = NatkiTheme.strings
    val words = strings.downloads
    val allFailed = pending.all { it.status == OfflineStatus.FAILED }
    // Between two songs nothing is downloading either, that alone doesn't mean it waits
    val waits = wifiOnly && !onFreeNetwork()
    Column {
        ListHeading(
            title = when {
                allFailed -> words.statusFailed
                offline.isPaused -> words.downloadsPaused
                waits -> words.downloadsWaitingWifi
                else -> words.statusDownloading
            },
            isFirst = false,
        )
        // A single song that failed has the same two on its row
        if (allFailed && pending.size == 1) return@Column
        Row(Modifier.padding(start = TEXT_EDGE - PAGE_EDGE, bottom = 6.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            when {
                allFailed -> NatkiPill({ offline.actions.onDownload(pending.map { it.track }) }, label = words.retryAll, icon = R.drawable.ic_update)
                offline.isPaused -> NatkiPill({ offline.actions.onPause(false) }, label = words.resume, icon = R.drawable.ic_play, tone = PillTone.MAIN)
                else -> NatkiPill({ offline.actions.onPause(true) }, label = strings.pause, icon = R.drawable.ic_pause)
            }
            NatkiPill(cancelAll, label = words.cancelAll, icon = R.drawable.ic_close)
        }
    }
}

fun Modifier.picks(isPicked: Boolean): Modifier = semantics {
    selected = isPicked
    role = Role.Checkbox
}

@Composable
fun PickMark(isPicked: Boolean) {
    val colors = NatkiTheme.colors
    val on by animateFloatAsState(if (isPicked) 1f else 0f, if (NatkiTheme.reduceMotion) snap() else spring(dampingRatio = 0.6f, stiffness = 700f), label = "pick")
    Box(Modifier.padding(end = 6.dp).size(24.dp).border(1.5.dp, colors.textTertiary, CircleShape), contentAlignment = Alignment.Center) {
        // Fills from the middle, and a little too far before it settles
        Box(
            Modifier
                .fillMaxSize()
                .graphicsLayer {
                    scaleX = on.coerceAtLeast(0f)
                    scaleY = scaleX
                    alpha = on.coerceIn(0f, 1f)
                }
                .background(colors.accent, CircleShape),
            contentAlignment = Alignment.Center,
        ) { Glyph(R.drawable.ic_check, null, colors.accentInk, 14.dp) }
    }
}

private val PENDING_ORDER = listOf(OfflineStatus.DOWNLOADING, OfflineStatus.QUEUED, OfflineStatus.FAILED)

/** How far a song is shows on its cover; it still plays, streamed on its own. */
@Composable
private fun DownloadRing(offline: OfflineUi, songId: String) {
    val colors = NatkiTheme.colors
    val label = NatkiTheme.strings.downloads.statusDownloading
    val done by animateFloatAsState(offline.progress.value[songId] ?: 0f, label = "download")
    CircularProgressIndicator(
        progress = { done },
        color = colors.accent,
        trackColor = colors.textPrimary.copy(alpha = 0.2f),
        strokeWidth = 3.dp,
        modifier = Modifier.size(26.dp).semantics { contentDescription = label },
    )
}

/** The way to the downloads, which tells how they are going without being opened. */
@Composable
fun DownloadsTile(songs: List<OfflineSong>, modifier: Modifier, onClick: () -> Unit) {
    val offline = LocalOfflineUi.current ?: return
    val colors = NatkiTheme.colors
    val words = NatkiTheme.strings.downloads
    val ready = songs.filter { it.status == OfflineStatus.READY }
    val coming = songs.count { it.status == OfflineStatus.QUEUED || it.status == OfflineStatus.DOWNLOADING }
    val running = songs.firstOrNull { it.status == OfflineStatus.DOWNLOADING }
    QuickTile(
        title = words.tab,
        detail = when {
            songs.isEmpty() -> NatkiTheme.strings.songsCount(0)
            coming == 0 -> words.downloadsSummary(ready.size, formatStorage(ready.sumOf { it.bytes }))
            offline.isPaused -> "${words.downloadsPaused} · $coming"
            else -> "${words.statusDownloading} · $coming"
        },
        modifier = modifier,
        onClick = onClick,
    ) {
        Box(Modifier.size(44.dp).clip(RoundedCornerShape(9.dp)).background(colors.surfaceHover), contentAlignment = Alignment.Center) {
            when {
                coming > 0 && offline.isPaused -> Glyph(R.drawable.ic_pause, null, colors.textPrimary, 17.dp)
                running != null -> DownloadRing(offline, running.track.id)
                else -> Glyph(R.drawable.ic_download, null, colors.textPrimary, 17.dp)
            }
        }
    }
}

@Composable
private fun PendingRow(song: OfflineSong, offline: OfflineUi, modifier: Modifier, onPlay: () -> Unit) {
    val openMenu = LocalSongRows.current.openMenu
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings.downloads
    val track = song.track
    val shown = track.shown()
    val failed = song.status == OfflineStatus.FAILED
    CoverRow(
        title = shown.title,
        detail = if (failed) strings.statusFailed else shown.artist,
        modifier = modifier,
        onClick = onPlay,
        onLongClick = { openMenu(SongMenu(track)) },
        trailing = {
            if (failed) GlyphButton(R.drawable.ic_update, strings.retryDownload, { offline.actions.onDownload(listOf(track)) }, tint = colors.textSecondary, size = 18.dp)
            GlyphButton(
                icon = R.drawable.ic_close,
                label = if (failed) strings.removeDownload else strings.cancelDownload,
                onClick = { offline.actions.onRemove(setOf(track.id)) },
                tint = colors.textSecondary,
                size = 16.dp,
            )
        },
    ) {
        Box(contentAlignment = Alignment.Center) {
            ArtworkBox(shown.thumbnail, 46.dp, 8.dp)
            Box(Modifier.size(46.dp).clip(RoundedCornerShape(8.dp)).background(colors.artworkScrim.copy(alpha = 0.6f)), contentAlignment = Alignment.Center) {
                when (song.status) {
                    OfflineStatus.DOWNLOADING -> {
                        DownloadRing(offline, track.id)
                    }
                    OfflineStatus.FAILED -> Glyph(R.drawable.ic_info, null, colors.errorText, 18.dp)
                    else -> Glyph(if (offline.isPaused) R.drawable.ic_pause else R.drawable.ic_clock, strings.statusQueued, colors.textPrimary, 18.dp)
                }
            }
        }
    }
}

/** Whether the phone is on a network that downloads may use when they are kept to Wi-Fi. */
@Composable
private fun onFreeNetwork(): Boolean {
    val context = LocalContext.current
    val isFree by produceState(true) {
        val networks = context.getSystemService(ConnectivityManager::class.java)
        val watch = object : ConnectivityManager.NetworkCallback() {
            override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
                value = capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
            }

            override fun onLost(network: Network) {
                value = false
            }
        }
        // Without any network there is no first call
        value = networks.activeNetwork != null
        networks.registerDefaultNetworkCallback(watch)
        awaitDispose { networks.unregisterNetworkCallback(watch) }
    }
    return isFree
}

private class Room(val total: Long, val free: Long)

/** The phone's storage at a glance: downloads, whatever else is on it, and what is free. */
@Composable
private fun StorageBar(ready: List<OfflineSong>) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings.downloads
    val context = LocalContext.current
    val room by produceState<Room?>(null, ready.size) {
        value = withContext(Dispatchers.IO) { context.noBackupFilesDir.let { Room(it.totalSpace, it.usableSpace) } }
    }
    val own = ready.filter { it.origin == DownloadOrigin.MANUAL }.sumOf { it.bytes }
    val smart = ready.sumOf { it.bytes } - own
    Column(Modifier.padding(horizontal = TEXT_EDGE - PAGE_EDGE).padding(top = 8.dp, bottom = 4.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(
            Modifier.fillMaxWidth().height(8.dp).clip(CircleShape).background(colors.surfaceHover).drawBehind {
                val space = room?.takeIf { it.total > 0 } ?: return@drawBehind
                var x = 0f
                fun part(bytes: Long, color: Color, least: Dp) {
                    if (bytes <= 0) return
                    // A few songs are nothing next to a whole phone and would not be seen
                    val width = maxOf(size.width * (bytes.toDouble() / space.total).toFloat(), least.toPx())
                    drawRect(color, Offset(x, 0f), Size(width, size.height))
                    x += width + 2.dp.toPx()
                }
                part(own, colors.accent, 6.dp)
                part(smart, colors.accent.copy(alpha = 0.55f), 6.dp)
                part(space.total - space.free - own - smart, colors.textTertiary.copy(alpha = 0.45f), 0.dp)
            },
        )
        Row(horizontalArrangement = Arrangement.SpaceBetween, modifier = Modifier.fillMaxWidth()) {
            Text(strings.downloadsSummary(ready.size, formatStorage(own + smart)), style = NatkiTypography.mono(12f, colors.textSecondary))
            room?.let { Text(strings.storageFree(formatStorage(it.free)), style = NatkiTypography.mono(12f, colors.textTertiary)) }
        }
    }
}

internal fun formatStorage(bytes: Long): String {
    val mb = bytes / (1024.0 * 1024.0)
    return if (mb < 1000) "%.0f MB".format(mb) else "%.1f GB".format(mb / 1024)
}

private val SMART_LIMITS_MB = listOf(512, 1024, 2048, 4096)
private val SMART_LIMITS_SONGS = listOf(50, 100, 200, 500)

@Composable
fun DownloadSettings(state: NatkiUiState, actions: SettingsActions) {
    val onSmartChange = actions.setSmartDownloads
    val strings = NatkiTheme.strings.downloads
    val smart = state.smartDownloads
    val smartSongs = state.offlineSongs.filter { it.origin == DownloadOrigin.SMART }
    val rows = buildList<@Composable () -> Unit> {
        add {
            SettingToggleRow(R.drawable.ic_wifi, strings.downloadWifiOnlyLabel, null, state.downloadWifiOnly, actions.setWifiOnly)
        }
        add {
            SettingToggleRow(R.drawable.ic_download, strings.smartDownloadsLabel, strings.smartDownloadsDesc, smart.enabled) {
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
            add {
                SettingChoiceRow(
                    icon = R.drawable.ic_music,
                    title = strings.smartSongsLabel,
                    items = SMART_LIMITS_SONGS,
                    selected = smart.maxSongs,
                    onSelect = { onSmartChange(smart.copy(maxSongs = it)) },
                ) { "$it" }
            }
            add {
                SettingRow(
                    icon = R.drawable.ic_update,
                    title = strings.smartUpdateNow,
                    modifier = Modifier.clickable(enabled = state.smartRun == SmartRun.IDLE, onClick = actions.updateSmartDownloads),
                    note = when (state.smartRun) {
                        SmartRun.IDLE -> null
                        SmartRun.WAITING -> strings.downloadsWaitingWifi
                        SmartRun.RUNNING -> strings.statusDownloading
                    },
                )
            }
        }
        if (smartSongs.isNotEmpty()) {
            add {
                val size = formatBytesMb(smartSongs.sumOf { it.bytes }).ifBlank { "0 MB" }
                SettingRow(
                    icon = R.drawable.ic_trash,
                    title = strings.clearSmartTitle,
                    note = strings.downloadsSummary(smartSongs.size, size),
                ) { NatkiPill(onClick = actions.clearSmartDownloads, label = NatkiTheme.strings.clear) }
            }
        }
    }
    SettingsGroup(*rows.toTypedArray())
}
