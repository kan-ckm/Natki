package app.natki.mobile.core.offline

import app.natki.mobile.core.TextFold
import app.natki.mobile.core.Track
import kotlin.math.ln

data class SmartCandidate(val track: Track, val score: Double)

/**
 * Smart Downloads planner ported from natki-pc `offline/smart.rs` (LRU + skip-aware scoring).
 *
 * As there, a new song may only push out songs that score lower than itself and are past the grace
 * window, or a library with more liked songs than the cap would be downloaded in circles.
 */
object SmartDownloadPlanner {
    const val BATCH_CAP = 8
    const val GRACE_MS = 48L * 3600L * 1000L
    const val SKIP_WINDOW_MS = 72L * 3600L * 1000L
    const val ESTIMATED_TRACK_BYTES = 5L * 1024L * 1024L
    private const val RECENT_WINDOW_MS = 30L * 24L * 3600L * 1000L
    private const val DAY_MS = 24.0 * 3600.0 * 1000.0

    private class PlayStats(var recentPlays: Int, var latestAt: Long)

    private fun playStats(listening: ListeningSnapshot, nowMs: Long): Map<String, PlayStats> {
        val cutoff = nowMs - RECENT_WINDOW_MS
        val stats = HashMap<String, PlayStats>()
        for ((track, at) in listening.plays) {
            val entry = stats.getOrPut(track.id) { PlayStats(0, at) }
            if (at >= cutoff) entry.recentPlays += 1
            if (at > entry.latestAt) entry.latestAt = at
        }
        return stats
    }

    /** Scores every song the user's listening makes worth keeping, best first. */
    fun rank(config: SmartConfig, listening: ListeningSnapshot, nowMs: Long): List<SmartCandidate> {
        val stats = playStats(listening, nowMs)
        val scores = LinkedHashMap<String, SmartCandidate>()

        if (config.source != SmartSource.LIKED) {
            for ((track, _) in listening.plays) {
                if (track.id.isEmpty() || track.id in scores) continue
                val stat = stats.getValue(track.id)
                val skipAt = listening.latestSkips[track.id]
                if (skipAt != null && skipAt >= stat.latestAt && nowMs - skipAt <= SKIP_WINDOW_MS) continue
                val ageDays = ((nowMs - stat.latestAt) / DAY_MS).coerceAtLeast(0.0)
                val recency = 1.0 / (1.0 + ageDays / 7.0)
                val score = 2.0 * ln(1.0 + stat.recentPlays.coerceAtMost(20)) + 3.0 * recency
                scores[track.id] = SmartCandidate(track, score)
            }
        }
        if (config.source != SmartSource.RECENT) {
            val total = listening.liked.size.coerceAtLeast(1).toDouble()
            listening.liked.forEachIndexed { index, track ->
                if (track.id.isEmpty()) return@forEachIndexed
                val latestPlay = stats[track.id]?.latestAt ?: 0L
                val skipAt = listening.latestSkips[track.id]
                if (skipAt != null && skipAt > latestPlay && nowMs - skipAt <= SKIP_WINDOW_MS) return@forEachIndexed
                val base = if (config.source == SmartSource.LIKED) 5.0 else 2.6
                val bonus = base + (1.0 - index / total) * 1.4
                val previous = scores[track.id]
                scores[track.id] = SmartCandidate(previous?.track ?: track, (previous?.score ?: 0.0) + bonus)
            }
        }
        return scores.values.sortedWith(compareByDescending<SmartCandidate> { it.score }.thenBy { it.track.id })
    }

    fun selectCandidates(
        config: SmartConfig,
        listening: ListeningSnapshot,
        existingIds: Set<String>,
        nowMs: Long,
        files: List<Track> = emptyList(),
    ): List<SmartCandidate> {
        if (!config.enabled) return emptyList()
        // What is here as a file of one's own needs no second copy
        val owned = files.mapTo(HashSet(), ::nameOf)
        return rank(config, listening, nowMs).filter { it.track.id !in existingIds && nameOf(it.track) !in owned }.take(BATCH_CAP)
    }

    private fun nameOf(track: Track) = TextFold.normalizeVi(track.title) to TextFold.normalizeVi(track.artist)

    /**
     * Songs to drop so usage fits the caps. Without [incoming] this trims an over-full library, e.g.
     * after the user lowers the limit. With [incoming] it makes room for that song, or returns null
     * when only better or freshly added songs are left to drop.
     */
    fun planEvictions(
        songs: List<OfflineSong>,
        config: SmartConfig,
        listening: ListeningSnapshot,
        protectedIds: Set<String>,
        nowMs: Long,
        incoming: SmartCandidate? = null,
    ): List<String>? {
        val smart = songs.filter { it.origin == DownloadOrigin.SMART && it.status == OfflineStatus.READY }
        var count = smart.size + if (incoming != null) 1 else 0
        var bytes = smart.sumOf { it.bytes } + if (incoming != null) ESTIMATED_TRACK_BYTES else 0L
        if (count <= config.maxSongs && bytes <= config.maxBytes) return emptyList()

        val stats = playStats(listening, nowMs)
        val scores = if (incoming != null) {
            rank(config, listening, nowMs).associate { it.track.id to it.score }
        } else {
            emptyMap()
        }

        class Victim(val song: OfflineSong, val skipped: Boolean, val inGrace: Boolean, val touch: Long, val plays: Int)

        val victims = smart
            .filter { it.track.id !in protectedIds }
            .map { song ->
                val stat = stats[song.track.id]
                val latestPlay = maxOf(stat?.latestAt ?: 0L, song.lastPlayedAtMs)
                val touch = maxOf(latestPlay, song.addedAtMs, song.downloadedAtMs)
                val skipAt = listening.latestSkips[song.track.id]
                Victim(
                    song = song,
                    skipped = skipAt != null && skipAt >= latestPlay,
                    inGrace = nowMs - touch < GRACE_MS,
                    touch = touch,
                    plays = stat?.recentPlays ?: 0,
                )
            }
            .filter { victim ->
                incoming == null || victim.skipped ||
                    (!victim.inGrace && (scores[victim.song.track.id] ?: 0.0) < incoming.score)
            }
            // Dropped first: skipped, then past grace, then oldest touch, then fewest recent plays
            .sortedWith(
                compareByDescending<Victim> { it.skipped }
                    .thenBy { it.inGrace }
                    .thenBy { it.touch }
                    .thenBy { it.plays }
                    .thenBy { it.song.track.id },
            )

        val evicted = mutableListOf<String>()
        for (victim in victims) {
            if (count <= config.maxSongs && bytes <= config.maxBytes) break
            evicted += victim.song.track.id
            count -= 1
            bytes -= victim.song.bytes
        }
        val fits = count <= config.maxSongs && bytes <= config.maxBytes
        return if (incoming != null && !fits) null else evicted
    }
}
