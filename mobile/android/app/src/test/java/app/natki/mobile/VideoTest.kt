package app.natki.mobile

import app.natki.mobile.core.VideoUse
import app.natki.mobile.playback.VideoMove
import app.natki.mobile.playback.VideoSync
import app.natki.mobile.ui.Connection
import app.natki.mobile.ui.sharpVideo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class VideoTest {
    private var now = 0L
    private val sync = VideoSync { now }

    /** The song plays on for [ms], and the video is [behind] it. */
    private fun after(ms: Long, song: Long, behind: Long): VideoMove {
        now += ms
        return sync.next(song, song - behind)
    }

    @Test
    fun aVideoThatIsALittleOffCatchesUpWithoutAJump() {
        assertEquals(VideoMove.Play(1f), after(0, 10_000, behind = 20))
        assertEquals(VideoMove.Play(1.2f), after(400, 10_400, behind = 400))
        assertEquals(VideoMove.Play(0.8f), after(400, 10_800, behind = -400))
        assertEquals("Never so fast that it shows", VideoMove.Play(1.25f), after(400, 11_200, behind = 1_100))
    }

    @Test
    fun itJumpsAfterTheSongAndThenGetsTimeToLoad() {
        after(0, 10_000, behind = 0)
        assertEquals(VideoMove.Jump(90_000 + VideoSync.LEAD_MS), after(400, 90_000, behind = 79_600))
        assertEquals(VideoMove.Play(1f), after(400, 90_400, behind = 2_000))
        assertEquals("Sought again, it goes along at once", VideoMove.Jump(30_000 + VideoSync.LEAD_MS), after(400, 30_000, behind = -60_000))
    }

    @Test
    fun itGivesUpWhenItKeepsFallingBehindButNotBecauseSomeoneSeeks() {
        after(0, 0, behind = 0)
        repeat(20) { assertTrue(after(5_000, if (it % 2 == 0) 100_000 else 0, behind = 50_000) is VideoMove.Jump) }
        var song = 0L
        val moves = List(5) {
            song += 5_000
            after(5_000, song, behind = 3_000)
        }
        assertTrue(moves.dropLast(1).all { it is VideoMove.Jump })
        assertEquals(VideoMove.GiveUp, moves.last())
    }

    @Test
    fun mobileDataIsOnlyUsedWhenAllowedAndThenSparingly() {
        assertEquals(null, sharpVideo(VideoUse.OFF, Connection.FREE))
        assertEquals(true, sharpVideo(VideoUse.WIFI, Connection.FREE))
        assertEquals(null, sharpVideo(VideoUse.WIFI, Connection.METERED))
        assertEquals(false, sharpVideo(VideoUse.ALWAYS, Connection.METERED))
        assertEquals(null, sharpVideo(VideoUse.ALWAYS, Connection.NONE))
    }
}
