package app.natki.mobile.offline

import android.content.Context
import android.content.SharedPreferences
import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.MediaItem
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.hls.offline.HlsDownloader
import androidx.media3.exoplayer.offline.Downloader
import androidx.media3.exoplayer.offline.ProgressiveDownloader
import app.natki.mobile.core.LyricsData
import app.natki.mobile.core.ResolvedStream
import app.natki.mobile.core.Track
import app.natki.mobile.core.db.OfflineStore
import app.natki.mobile.core.lyrics.KeptLyrics
import app.natki.mobile.core.offline.SmartRun
import app.natki.mobile.core.offline.SmartUpdate
import app.natki.mobile.core.phone.isOnPhone
import app.natki.mobile.core.offline.DownloadOrigin
import app.natki.mobile.core.offline.OfflineManager
import app.natki.mobile.core.offline.OfflineSong
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.core.offline.SmartConfig
import app.natki.mobile.core.net.NatkiHttp
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import app.natki.mobile.playback.RangedDataSource
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

private const val DISMISS_WINDOW_MS = 30L * 24 * 60 * 60 * 1000

/** Smart Downloads looks twice a day, a song that can't be had would cost a try each time. */
private const val FAILED_WINDOW_MS = 3L * 24 * 60 * 60 * 1000

class NotEnoughStorageException : IOException("Not enough free storage.")

/** The listener took the song off the list while it was coming in. */
class CalledOffException : IOException("The download was called off.")

/** Single source of truth for downloaded songs: the SQLite index plus the audio in [cache]. */
@OptIn(UnstableApi::class)
class OfflineRepository(
    context: Context,
    private val store: OfflineStore,
    val cache: OfflineCache,
    private val scope: CoroutineScope,
) : OfflineManager, KeptLyrics {
    private val appContext = context.applicationContext
    private val dismissed by lazy { appContext.getSharedPreferences("natki_offline_dismissed", Context.MODE_PRIVATE) }
    private val smartFailures by lazy { appContext.getSharedPreferences("natki_smart_failures", Context.MODE_PRIVATE) }
    private val indexLock = Mutex()
    private val downloadLock = Mutex()

    private val queuePrefs by lazy { appContext.getSharedPreferences("natki_offline_queue", Context.MODE_PRIVATE) }
    private val _isPaused = MutableStateFlow(false)
    override val isPaused: StateFlow<Boolean> = _isPaused.asStateFlow()

    private class Running(val songId: String, val downloader: Downloader) {
        @Volatile
        var isCalledOff = false
    }

    @Volatile
    private var running: Running? = null

    private val _songs = MutableStateFlow<List<OfflineSong>>(emptyList())
    override val songs: StateFlow<List<OfflineSong>> = _songs.asStateFlow()

    private val _progress = MutableStateFlow<Map<String, Float>>(emptyMap())
    override val progress: StateFlow<Map<String, Float>> = _progress.asStateFlow()

    @Volatile
    var protectedIds: Set<String> = emptySet()
        private set

    private val loaded = scope.async(Dispatchers.IO) { loadAndReconcile() }

    /** Drops index rows whose audio is gone and audio no row owns, e.g. after a restore or a killed download. */
    private suspend fun loadAndReconcile() = indexLock.withLock {
        _isPaused.value = queuePrefs.getBoolean(KEY_PAUSED, false)
        val present = cache.keys()
        val requeue = mutableListOf<OfflineSong>()
        val songs = store.all().mapNotNull { song ->
            val intact = song.cacheKeys.isNotEmpty() && present.containsAll(song.cacheKeys)
            when {
                // The next Smart Downloads run picks again; these must not reach the manual queue
                song.origin == DownloadOrigin.SMART && song.status != OfflineStatus.READY -> null
                song.status == OfflineStatus.FAILED || song.status == OfflineStatus.QUEUED -> song
                song.status == OfflineStatus.READY && intact -> song
                song.status == OfflineStatus.READY && song.origin == DownloadOrigin.SMART -> null
                else -> song.asQueued().also { requeue += it }
            }
        }
        val kept = songs.map { it.track.id }.toSet()
        store.delete(store.all().map { it.track.id }.filterNot(kept::contains))
        store.upsert(requeue)
        val owned = songs.flatMap { it.cacheKeys }.toSet()
        cache.remove(present - owned)
        _songs.value = songs
        if (!_isPaused.value && songs.any { it.status == OfflineStatus.QUEUED }) OfflineScheduler.drainQueue(appContext)
    }

    suspend fun awaitLoaded() = loaded.await()

    fun find(songId: String): OfflineSong? = _songs.value.firstOrNull { it.track.id == songId }

    private suspend fun edit(transform: (List<OfflineSong>) -> List<OfflineSong>) {
        awaitLoaded()
        withContext(Dispatchers.IO) {
            indexLock.withLock {
                val before = _songs.value
                val after = transform(before)
                val beforeById = before.associateBy { it.track.id }
                val afterIds = after.map { it.track.id }.toSet()
                store.upsert(after.filter { beforeById[it.track.id] != it })
                store.delete(beforeById.keys - afterIds)
                _songs.value = after
            }
        }
    }

    private suspend fun editSong(songId: String, transform: (OfflineSong) -> OfflineSong) =
        edit { list -> list.map { if (it.track.id == songId) transform(it) else it } }

    override suspend fun download(tracks: List<Track>): Int {
        val now = System.currentTimeMillis()
        var added = 0
        edit { list ->
            added = 0
            val byId = list.associateByTo(LinkedHashMap()) { it.track.id }
            for (track in tracks) {
                if (track.id.isBlank() || isOnPhone(track.id)) continue
                val existing = byId[track.id]
                byId[track.id] = when {
                    existing == null -> OfflineSong(track, OfflineStatus.QUEUED, DownloadOrigin.MANUAL, now)
                    existing.status == OfflineStatus.FAILED ->
                        existing.asQueued().copy(origin = DownloadOrigin.MANUAL)
                    // Asking for a song Smart Downloads already has means the user wants to keep it
                    existing.origin == DownloadOrigin.SMART -> existing.copy(origin = DownloadOrigin.MANUAL)
                    else -> continue
                }
                added += 1
            }
            byId.values.sortedByDescending { it.addedAtMs }
        }
        // Whoever asks for a song wants it to come, paused or not
        if (added > 0) resume()
        return added
    }

    override suspend fun remove(songIds: Set<String>) {
        removeAll(songIds)
        withContext(Dispatchers.IO) {
            val now = System.currentTimeMillis()
            dismissed.edit().apply { songIds.forEach { putLong(it, now) } }.apply()
        }
    }

    override fun pause() {
        setPaused(true)
        OfflineScheduler.stopQueue(appContext)
    }

    override fun resume() {
        setPaused(false)
        OfflineScheduler.drainQueue(appContext)
    }

    private fun setPaused(paused: Boolean) {
        _isPaused.value = paused
        queuePrefs.edit().putBoolean(KEY_PAUSED, paused).apply()
    }

    /** Songs the user removed by hand; Smart Downloads bringing them straight back would undo that choice. */
    private fun recentlyDismissed(nowMs: Long): Set<String> = dismissed.idsSince(nowMs - DISMISS_WINDOW_MS)

    private fun SharedPreferences.idsSince(atMs: Long): Set<String> {
        val (recent, expired) = all.entries.partition { (it.value as? Long ?: 0L) > atMs }
        if (expired.isNotEmpty()) edit().apply { expired.forEach { remove(it.key) } }.apply()
        return recent.mapTo(HashSet()) { it.key }
    }

    /** What Smart Downloads leaves alone: songs that are here, were removed by hand, or couldn't be had lately. */
    suspend fun notForSmart(nowMs: Long): Set<String> = withContext(Dispatchers.IO) {
        awaitLoaded()
        _songs.value.mapTo(HashSet()) { it.track.id } + recentlyDismissed(nowMs) + smartFailures.idsSince(nowMs - FAILED_WINDOW_MS)
    }

    fun noteSmartFailure(songId: String) = smartFailures.edit().putLong(songId, System.currentTimeMillis()).apply()

    suspend fun removeAll(songIds: Set<String>) {
        var keys = emptyList<String>()
        edit { list ->
            keys = list.filter { it.track.id in songIds }.flatMap { it.cacheKeys }
            list.filterNot { it.track.id in songIds }
        }
        // Off the list it would still come in to the end, on the listener's data
        running?.takeIf { it.songId in songIds }?.let {
            it.isCalledOff = true
            it.downloader.cancel()
        }
        withContext(Dispatchers.IO) { cache.remove(keys) }
    }

    override suspend fun keepPermanently(songId: String) =
        editSong(songId) { it.copy(origin = DownloadOrigin.MANUAL) }

    override suspend fun clearSmart(): Int {
        awaitLoaded()
        val ids = _songs.value.filter { it.origin == DownloadOrigin.SMART }.map { it.track.id }.toSet()
        removeAll(ids)
        return ids.size
    }

    override val smartRun: Flow<SmartRun> get() = OfflineScheduler.smartRun(appContext)

    override suspend fun updateSmart(): SmartUpdate = OfflineScheduler.runSmartNow(appContext)

    override fun protectQueue(songIds: Set<String>) {
        protectedIds = songIds
    }

    override fun applySettings(smart: SmartConfig, wifiOnly: Boolean) =
        OfflineScheduler.applySettings(appContext, smart, wifiOnly)

    /** Local copy of a song, or null when it has to be streamed. */
    suspend fun streamFor(songId: String): ResolvedStream? {
        awaitLoaded()
        val song = find(songId)?.takeIf { it.status == OfflineStatus.READY } ?: return null
        scope.launch { editSong(songId) { it.copy(lastPlayedAtMs = System.currentTimeMillis()) } }
        return ResolvedStream(
            url = song.uri,
            codec = "",
            formatLabel = song.formatLabel,
            isHls = song.isHls,
            approxDurationSecs = song.track.durationSecs?.toDouble(),
            headers = emptyMap(),
            loudnessDb = song.loudnessDb,
            cacheKey = if (song.isHls) null else song.cacheKeys.first(),
        )
    }

    override suspend fun lyricsFor(songId: String): LyricsData? {
        awaitLoaded()
        if (find(songId)?.status != OfflineStatus.READY) return null
        return withContext(Dispatchers.IO) { store.lyrics(songId) }
    }

    override suspend fun keepLyrics(songId: String, lyrics: LyricsData) {
        awaitLoaded()
        withContext(Dispatchers.IO) {
            // Under the lock, so a song removed meanwhile can't leave its lyrics behind
            indexLock.withLock { if (find(songId)?.status == OfflineStatus.READY) store.saveLyrics(songId, lyrics) }
        }
    }

    suspend fun nextQueued(): OfflineSong? {
        awaitLoaded()
        if (_isPaused.value) return null
        return _songs.value.lastOrNull {
            it.status == OfflineStatus.QUEUED && it.origin == DownloadOrigin.MANUAL
        }
    }

    suspend fun markFailed(songId: String) = editSong(songId) { it.copy(status = OfflineStatus.FAILED) }

    /** Adds a Smart Downloads pick; false when the user queued or removed it in the meantime. */
    suspend fun addSmart(track: Track): Boolean {
        var added = false
        edit { list ->
            added = list.none { it.track.id == track.id }
            val song = OfflineSong(track, OfflineStatus.QUEUED, DownloadOrigin.SMART, System.currentTimeMillis())
            if (added) listOf(song) + list else list
        }
        return added
    }

    /**
     * Fetches [song] into the cache. Downloads run one at a time, so every key that appears while
     * this runs belongs to this song; that also covers HLS, where Media3 picks the segment keys.
     */
    suspend fun fetch(song: OfflineSong, stream: ResolvedStream) = downloadLock.withLock {
        val id = song.track.id
        // Smart Downloads and the manual queue can both be waiting here for the same song
        val known = find(id) ?: throw CalledOffException()
        if (known.status == OfflineStatus.READY) return@withLock
        if (cache.freeBytes < MIN_FREE_BYTES) throw NotEnoughStorageException()
        editSong(id) { it.copy(status = OfflineStatus.DOWNLOADING) }
        val before = withContext(Dispatchers.IO) { cache.keys() }
        var finished = false
        try {
            runDownloader(id, stream)
            val keys = withContext(Dispatchers.IO) { (cache.keys() - before).toList() }
            val bytes = withContext(Dispatchers.IO) { keys.sumOf(cache::bytesOf) }
            if (keys.isEmpty() || bytes <= 0L) throw IOException("Nothing was downloaded.")
            editSong(id) {
                it.copy(
                    status = OfflineStatus.READY,
                    downloadedAtMs = System.currentTimeMillis(),
                    bytes = bytes,
                    uri = stream.url,
                    isHls = stream.isHls,
                    formatLabel = stream.formatLabel,
                    loudnessDb = stream.loudnessDb,
                    cacheKeys = keys,
                )
            }
            // The user may have removed the song while it was downloading
            finished = find(id) != null
            NatkiLog.info(LogCategory.CORE, "Downloaded $id", "${bytes / 1024} KB, ${stream.formatLabel}, ${song.origin}")
        } finally {
            _progress.update { it - id }
            if (!finished) {
                withContext(NonCancellable + Dispatchers.IO) {
                    cache.remove(cache.keys() - before)
                    editSong(id) { if (it.status == OfflineStatus.DOWNLOADING) it.asQueued() else it }
                }
            }
        }
    }

    private suspend fun runDownloader(songId: String, stream: ResolvedStream) {
        val upstream = OkHttpDataSource.Factory(NatkiHttp.client).setDefaultRequestProperties(stream.headers)
        val factory = cache.downloadFactory(RangedDataSource.Factory(upstream))
        val item = MediaItem.Builder().setUri(Uri.parse(stream.url))
        val downloader: Downloader = if (stream.isHls) {
            HlsDownloader(item.build(), factory)
        } else {
            ProgressiveDownloader(item.setCustomCacheKey("song:$songId").build(), factory)
        }
        val own = Running(songId, downloader)
        running = own
        try {
            // Taken off the list between the last look at it and now
            if (find(songId) == null) throw CalledOffException()
            coroutineScope {
                val job = async(Dispatchers.IO) {
                    downloader.download { _, _, percent ->
                        // Whole 5% steps keep a fast download from recomposing the list on every buffer
                        val step = (percent.coerceIn(0f, 100f) / 5f).toInt() / 20f
                        if (_progress.value[songId] != step) _progress.update { it + (songId to step) }
                    }
                }
                try {
                    job.await()
                } catch (e: CancellationException) {
                    downloader.cancel()
                    throw e
                }
            }
        } catch (e: Exception) {
            // However the downloader words it, this is no failure and the next song may come
            if (own.isCalledOff) throw CalledOffException()
            throw e
        } finally {
            running = null
        }
    }

    private fun OfflineSong.asQueued() = copy(
        status = OfflineStatus.QUEUED,
        downloadedAtMs = 0L,
        bytes = 0L,
        uri = "",
        cacheKeys = emptyList(),
    )

    private companion object {
        const val KEY_PAUSED = "paused"
        const val MIN_FREE_BYTES = 200L * 1024L * 1024L
    }
}
