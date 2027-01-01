package app.natki.mobile

import app.natki.mobile.core.Track
import app.natki.mobile.playback.PlaybackUiState
import app.natki.mobile.playback.RepeatUiMode
import app.natki.mobile.ui.CoverReel
import app.natki.mobile.ui.besideCurrent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class CoverReelTest {
    private val songs = listOf("a", "b", "c").map { Track(id = it, title = it, artist = "", thumbnail = "") }
    private fun playing(index: Int, queue: List<Track> = songs, repeat: RepeatUiMode = RepeatUiMode.OFF) =
        PlaybackUiState(currentTrack = queue[index], queue = queue, currentIndex = index, repeatMode = repeat)

    @Test
    fun theQueueOnlyGoesRoundWhenItRepeats() {
        assertEquals(1, playing(0).besideCurrent(1))
        assertNull(playing(0).besideCurrent(-1))
        assertEquals(2, playing(0, repeat = RepeatUiMode.ALL).besideCurrent(-1))
        assertNull("A single song has nothing beside it", playing(0, songs.take(1), RepeatUiMode.ALL).besideCurrent(1))
    }

    @Test
    fun theNextCoverComesFromItsSide() {
        val reel = CoverReel()
        assertEquals("The first song is just there", 0f, reel.next(playing(0)).value, 0f)
        assertEquals("One on comes from the right", 1f, reel.next(playing(1)).value, 0f)
        assertEquals("And back again while still under way", 0f, reel.next(playing(0)).value, 0f)
    }

    @Test
    fun aShuffleOrAnotherListMovesNothing() {
        val reel = CoverReel()
        reel.next(playing(0))
        assertEquals("The same song elsewhere in the queue", 0f, reel.next(playing(2, songs.reversed())).value, 0f)
        reel.next(playing(0))
        assertEquals("Two songs on is a jump", 0f, CoverReel().apply { next(playing(0)) }.next(playing(2)).value, 0f)
    }

    @Test
    fun aSwipeGoesTheWayItWentEvenWhenBothSidesAreTheSameSong() {
        val two = songs.take(2)
        val reel = CoverReel()
        reel.next(playing(0, two, RepeatUiMode.ALL))
        reel.going = -1
        assertEquals(-1f, reel.next(playing(1, two, RepeatUiMode.ALL)).value, 0f)
    }

    @Test
    fun turningBackKeepsTheSong() {
        assertEquals(1, CoverReel.wayOf(2f, 0.1f))
        assertEquals(-1, CoverReel.wayOf(0f, -0.3f))
        assertEquals(0, CoverReel.wayOf(-2f, 0.3f))
        assertEquals("A flick that hardly moved", 0, CoverReel.wayOf(2f, 0.02f))
    }
}
