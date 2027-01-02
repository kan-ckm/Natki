package app.natki.mobile

import app.natki.mobile.core.Track
import app.natki.mobile.ui.components.WaveShape
import app.natki.mobile.ui.components.keyed
import app.natki.mobile.ui.theme.largeCover
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

class PlayerPiecesTest {
    @Test
    fun aSongHasTheSameWaveAsOnTheDesktop() {
        // Worked out from wave_height in native/src/shell/player.rs
        val heights = WaveShape.heights("zeDsSQir8CM", 44)
        assertArrayEquals(floatArrayOf(0.3986f, 0.4982f, 0.4014f, 0.2183f), floatArrayOf(heights[0], heights[1], heights[22], heights[43]), 0.0002f)
        assertEquals("A narrow bar keeps its bars", 44, WaveShape.bars(100f))
        assertEquals(56, WaveShape.bars(348f))
    }

    @Test
    fun aSongTwiceInAQueueGetsTwoKeys() {
        val song = Track(id = "a", title = "A", artist = "B")
        assertEquals(listOf("a#1", "b#1", "a#2"), keyed(listOf(song, song.copy(id = "b"), song)).map { it.key })
    }

    @Test
    fun onlyResizableCoversAreAskedForLarger() {
        assertEquals("https://lh3.googleusercontent.com/x=w1000-h1000-l90-rj", largeCover("https://lh3.googleusercontent.com/x=w120-h120-l90-rj"))
        assertEquals("https://lh3.googleusercontent.com/x=w1400-h1400-l90-rj", largeCover("https://lh3.googleusercontent.com/x=w120-h120-l90-rj", 1264))
        assertEquals("https://lh3.googleusercontent.com/x=w1800-h1800", largeCover("https://lh3.googleusercontent.com/x=w544-h544", 4000))
        assertEquals("https://i.ytimg.com/vi/a-_1/maxresdefault.jpg", largeCover("https://i.ytimg.com/vi/a-_1/hq720.jpg?sqp=-oaymwE&rs=AMz"))
        assertEquals("https://i.ytimg.com/vi/a/maxresdefault.jpg", largeCover("https://i.ytimg.com/vi_webp/a/hqdefault.webp"))
        assertEquals("/data/covers/own.jpg", largeCover("/data/covers/own.jpg", 1264))
    }
}
