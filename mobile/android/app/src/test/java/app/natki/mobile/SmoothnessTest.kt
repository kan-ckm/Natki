package app.natki.mobile

import app.natki.mobile.core.Track
import app.natki.mobile.playback.PlaybackUiState
import app.natki.mobile.playback.withoutPlace
import app.natki.mobile.ui.components.boxBlur
import app.natki.mobile.ui.songProgress
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

class SmoothnessTest {
    @Test
    fun aSongMovingOnIsNothingNewToTheScreens() {
        val now = PlaybackUiState(currentTrack = Track("a", "A", "B"), isPlaying = true, positionMs = 1_000L)
        assertEquals(now.withoutPlace(), now.copy(positionMs = 1_250L).withoutPlace())
        assertNotEquals(now.withoutPlace(), now.copy(isPlaying = false).withoutPlace())
        assertEquals(0.25f, songProgress(50_000L, 200_000L), 0.0001f)
        assertEquals("Without a length there is no place", 0f, songProgress(50_000L, 0L), 0f)
    }

    @Test
    fun blurringTwiceGivesThePictureBackTheRightWayUp() {
        val plain = IntArray(6 * 4) { 0xFF336699.toInt() }
        assertArrayEquals("One colour stays that colour", plain, boxBlur(boxBlur(plain, 6, 4), 4, 6))
        // Bright on the left stays bright on the left
        val split = IntArray(6 * 4) { if (it % 6 < 3) 0xFFFFFFFF.toInt() else 0xFF000000.toInt() }
        val soft = boxBlur(boxBlur(split, 6, 4, reach = 1), 4, 6, reach = 1)
        assertEquals(0xFFFFFFFF.toInt(), soft[0])
        assertEquals(0xFF000000.toInt(), soft[5])
    }
}
