package app.natki.mobile.core.offline

import app.natki.mobile.core.Track
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.StateFlow

enum class DownloadOrigin {
    MANUAL,
    SMART,
}

enum class OfflineStatus {
    QUEUED,
    DOWNLOADING,
    READY,
    FAILED,
}

data class OfflineSong(
    val track: Track,
    val status: OfflineStatus,
    val origin: DownloadOrigin,
    val addedAtMs: Long,
    val downloadedAtMs: Long = 0L,
    val lastPlayedAtMs: Long = 0L,
    val bytes: Long = 0L,
    val uri: String = "",
    val isHls: Boolean = false,
    val formatLabel: String = "",
    /** Null for songs downloaded before it was kept, they play as loud as they are. */
    val loudnessDb: Double? = null,
    /** Every cache entry this song owns; HLS songs own one per segment plus the playlist. */
    val cacheKeys: List<String> = emptyList(),
)

enum class SmartSource {
    BOTH,
    RECENT,
    LIKED,
}

data class SmartConfig(
    val enabled: Boolean = false,
    val source: SmartSource = SmartSource.BOTH,
    val maxMb: Int = 1024,
    val maxSongs: Int = 100,
) {
    val maxBytes: Long get() = maxMb * 1024L * 1024L
}

/** Whether Smart Downloads is at work, or was asked to and waits for Wi-Fi. */
enum class SmartRun { IDLE, WAITING, RUNNING }

/** [isHeldUp] when YouTube or the connection stopped it before the end. */
data class SmartUpdate(val downloaded: Int = 0, val isHeldUp: Boolean = false)

data class PlayRecord(val track: Track, val playedAtMs: Long, val listenedMs: Long = 0L)

/** Snapshot of listening signals; [liked] is newest first and [latestSkips] maps song id to skip time. */
data class ListeningSnapshot(
    val plays: List<PlayRecord> = emptyList(),
    val liked: List<Track> = emptyList(),
    val latestSkips: Map<String, Long> = emptyMap(),
)

/** What the UI needs from offline storage, kept apart from Media3 so it can be faked in JVM tests. */
interface OfflineManager {
    val songs: StateFlow<List<OfflineSong>>
    val progress: StateFlow<Map<String, Float>>
    val isPaused: StateFlow<Boolean>

    suspend fun download(tracks: List<Track>): Int
    /** Also calls off the ones that are still on their way. */
    suspend fun remove(songIds: Set<String>)
    /** Songs in the queue wait until [resume], or until something new is asked for. */
    fun pause()
    fun resume()
    suspend fun keepPermanently(songId: String)
    suspend fun clearSmart(): Int
    val smartRun: Flow<SmartRun>
    /** Lets Smart Downloads look for songs right away, and returns when it is done. */
    suspend fun updateSmart(): SmartUpdate
    fun protectQueue(songIds: Set<String>)
    fun applySettings(smart: SmartConfig, wifiOnly: Boolean)
}
