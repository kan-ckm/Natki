package app.natki.mobile

import app.natki.mobile.core.LyricLineUi
import app.natki.mobile.core.offline.OfflineLyricsText
import org.junit.Assert.assertEquals
import org.junit.Test

class OfflineLyricsTextTest {
    @Test
    fun linesComeBackAsTheyWereKept() {
        val lines = listOf(LyricLineUi(0, ""), LyricLineUi(12_340, "Ch\u00fang ta\tc\u1ee7a"), LyricLineUi(15_000, "end"))
        assertEquals(lines, OfflineLyricsText.read(OfflineLyricsText.write(lines)))
        assertEquals(emptyList<LyricLineUi>(), OfflineLyricsText.read(""))
        val chosen = OfflineLyricsText.write(lines, "1a2b")
        assertEquals(lines, OfflineLyricsText.read(chosen))
        assertEquals(listOf("1a2b", ""), listOf(chosen, OfflineLyricsText.write(lines)).map(OfflineLyricsText::sourcesStamp))
    }
}
