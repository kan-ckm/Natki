package app.natki.mobile

import app.natki.mobile.core.Track
import app.natki.mobile.playback.ListenTracker
import app.natki.mobile.playback.isSkip
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ListenTrackerTest {
    private var clock = 0L
    private val tracker = ListenTracker { clock }
    private val track = Track(id = "a", title = "A", artist = "Artist", durationSecs = 200)

    @Test
    fun countsOnlyTimeSpentPlaying() {
        tracker.start(track, startedAtMs = 777L, isPlaying = false)
        clock = 1_000L
        tracker.setPlaying(true)
        tracker.setPlaying(true)
        clock = 11_000L
        tracker.setPlaying(false)
        clock = 60_000L
        tracker.setPlaying(true)
        clock = 65_000L

        assertEquals(ListenTracker.Listen(track, 777L, 15_000L), tracker.finish())
        assertNull("A listen is reported once", tracker.finish())
    }

    @Test
    fun onlyAnEarlyLeaveCountsAsSkip() {
        assertTrue(isSkip(200, 10_000))
        assertTrue(isSkip(null, 10_000))
        assertFalse("Never heard", isSkip(200, 100))
        assertFalse("Past 30 s", isSkip(200, 31_000))
        assertFalse("Past halfway", isSkip(50, 26_000))
        assertFalse("Seeked ahead, then finished", isSkip(200, 10_000, reachedEnd = true))
        assertFalse("Short intro", isSkip(30, 5_000))
    }
}
