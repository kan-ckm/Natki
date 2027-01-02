package app.natki.mobile

import app.natki.mobile.core.Track
import app.natki.mobile.core.offline.DownloadOrigin
import app.natki.mobile.core.offline.ListeningSnapshot
import app.natki.mobile.core.offline.OfflineSong
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.core.offline.PlayRecord
import app.natki.mobile.core.offline.SmartConfig
import app.natki.mobile.core.offline.SmartDownloadPlanner
import app.natki.mobile.core.offline.SmartSource
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SmartDownloadPlannerTest {
    private val hour = 3_600_000L
    private val day = 24 * hour
    private val mb = 1024L * 1024L
    private val now = 20 * day

    private fun track(id: String) = Track(id = id, title = id, artist = "Artist", durationSecs = 180)

    private fun offline(
        id: String,
        touchedAt: Long,
        origin: DownloadOrigin = DownloadOrigin.SMART,
        bytes: Long = 10 * mb,
    ) = OfflineSong(
        track = track(id),
        status = OfflineStatus.READY,
        origin = origin,
        addedAtMs = touchedAt,
        downloadedAtMs = touchedAt,
        lastPlayedAtMs = touchedAt,
        bytes = bytes,
    )

    @Test
    fun candidatesFollowSourceAndLeaveOutExistingAndRecentlySkippedSongs() {
        val listening = ListeningSnapshot(
            plays = listOf(
                PlayRecord(track("fav"), now - 1_000),
                PlayRecord(track("fav"), now - 2_000),
                PlayRecord(track("skipped"), now - 10_000),
                PlayRecord(track("have"), now - 1_000),
            ),
            liked = listOf(track("liked")),
            latestSkips = mapOf("skipped" to now - 5_000),
        )
        fun pick(source: SmartSource) = SmartDownloadPlanner
            .selectCandidates(SmartConfig(enabled = true, source = source), listening, setOf("have"), now)
            .map { it.track.id }

        assertEquals(listOf("fav", "liked"), pick(SmartSource.BOTH))
        assertEquals(listOf("fav"), pick(SmartSource.RECENT))
        assertEquals(listOf("liked"), pick(SmartSource.LIKED))
        assertTrue(SmartDownloadPlanner.selectCandidates(SmartConfig(), listening, emptySet(), now).isEmpty())
    }

    @Test
    fun aSongThatIsHereAsAFileIsNotDownloaded() {
        val listening = ListeningSnapshot(liked = listOf(Track("yt1", "Ấm Áp", "Mây"), Track("yt2", "Ấm Áp", "Ann")))
        val files = listOf(Track("phone:1", "ấm áp", "MÂY"))
        val picked = SmartDownloadPlanner.selectCandidates(SmartConfig(enabled = true), listening, emptySet(), now, files)
        assertEquals(listOf("yt2"), picked.map { it.track.id })
    }

    @Test
    fun loweringTheLimitDropsSkippedThenOldestButNeverManualOrQueuedSongs() {
        val old = now - 10 * day
        val songs = listOf(
            offline("manual", old, DownloadOrigin.MANUAL, bytes = 50 * mb),
            offline("old", old),
            offline("queued", old),
            offline("skipped", now - hour),
            offline("fresh", now - hour),
        )
        val listening = ListeningSnapshot(latestSkips = mapOf("skipped" to now))
        fun evict(config: SmartConfig) =
            SmartDownloadPlanner.planEvictions(songs, config, listening, setOf("queued"), now)

        assertEquals(emptyList<String>(), evict(SmartConfig(true, maxSongs = 10, maxMb = 100)))
        assertEquals(listOf("skipped", "old"), evict(SmartConfig(true, maxSongs = 2, maxMb = 100)))
        assertEquals(listOf("skipped"), evict(SmartConfig(true, maxSongs = 10, maxMb = 35)))
    }

    @Test
    fun newSongOnlyReplacesWeakerSongsPastTheGraceWindow() {
        val config = SmartConfig(enabled = true, source = SmartSource.RECENT, maxSongs = 1)
        val listening = ListeningSnapshot(
            plays = List(5) { PlayRecord(track("new"), now - hour) } + PlayRecord(track("weak"), now - 9 * day),
        )
        val incoming = SmartDownloadPlanner.selectCandidates(config, listening, setOf("weak"), now).single()

        fun evictFor(existing: OfflineSong) = SmartDownloadPlanner
            .planEvictions(listOf(existing), config, listening, emptySet(), now, incoming)

        assertEquals(listOf("weak"), evictFor(offline("weak", now - 9 * day)))
        assertNull("Songs added within 48 h stay", evictFor(offline("weak", now - hour)))
    }

    @Test
    fun likedLibraryLargerThanTheLimitSettlesInsteadOfRedownloadingForever() {
        val config = SmartConfig(enabled = true, source = SmartSource.LIKED, maxSongs = 5)
        val listening = ListeningSnapshot(liked = List(20) { track("s%02d".format(it)) })
        var songs = emptyList<OfflineSong>()
        var downloads = 0

        // Two months of twice-daily runs; every download costs the user data and battery
        repeat(120) { run ->
            val at = now + run * 12 * hour
            val existing = songs.map { it.track.id }.toSet()
            for (candidate in SmartDownloadPlanner.selectCandidates(config, listening, existing, at)) {
                val evict = SmartDownloadPlanner
                    .planEvictions(songs, config, listening, emptySet(), at, candidate) ?: break
                songs = songs.filterNot { it.track.id in evict } + offline(candidate.track.id, at)
                downloads += 1
            }
        }
        assertEquals(5, downloads)
        assertEquals(listOf("s00", "s01", "s02", "s03", "s04"), songs.map { it.track.id }.sorted())
    }
}
