package app.natki.mobile

import app.natki.mobile.core.LyricLineUi
import app.natki.mobile.core.LyricWordUi
import app.natki.mobile.core.LyricsData
import app.natki.mobile.core.lyrics.placeWords
import app.natki.mobile.core.offline.OfflineLyricsText
import app.natki.mobile.ui.LyricRow
import app.natki.mobile.ui.SmoothPlace
import app.natki.mobile.ui.components.likedColors
import app.natki.mobile.ui.components.mostTelling
import app.natki.mobile.ui.dotFill
import app.natki.mobile.ui.heldSwell
import app.natki.mobile.ui.lyricRows
import app.natki.mobile.ui.risen
import app.natki.mobile.ui.rowAt
import app.natki.mobile.ui.sungShare
import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.natki_ffi.LyricsWord

class SungWordsTest {
    private fun line(at: Long, text: String, end: Long? = null) = LyricLineUi(at, text, endMs = end)
    private fun timed(vararg lines: LyricLineUi) = LyricsData("x", true, lines.toList())

    @Test
    fun wordsAreFoundInTheirLineInOrder() {
        val words = listOf("no ", "no ", "gone", "way").mapIndexed { i, text -> LyricsWord(text, i * 100L, i * 100L + 90) }
        assertEquals(
            listOf(LyricWordUi(0, 90, 0, 2), LyricWordUi(100, 190, 4, 6), LyricWordUi(300, 390, 7, 10)),
            placeWords("no, no way", words),
        )
    }

    @Test
    fun wordTimesAreKeptWithADownloadAndOlderLinesStillRead() {
        val lines = listOf(LyricLineUi(1_000, "Xin chào", listOf(LyricWordUi(1_000, 1_400, 0, 3), LyricWordUi(1_400, 2_000, 4, 8)), 2_100), line(3_000, "x", 4_000))
        val kept = OfflineLyricsText.write(lines)
        assertEquals(lines, OfflineLyricsText.read(kept))
        assertTrue(OfflineLyricsText.isNewest(kept))
        val older = "1000\tXin chào\n3000\tx"
        assertFalse(OfflineLyricsText.isNewest(older))
        assertEquals(listOf(line(1_000, "Xin chào"), line(3_000, "x")), OfflineLyricsText.read(older))
        // A word past the end of its line would crash the page
        assertEquals(emptyList<LyricWordUi>(), OfflineLyricsText.read("5||5-9-0-40\tshort")[0].words)
    }

    @Test
    fun voicesAndReadingsStayWithTheirLine() {
        val backing = LyricLineUi(1_500, "(ah)", listOf(LyricWordUi(1_500, 1_900, 1, 3)), 2_600)
        val lines = listOf(LyricLineUi(1_000, "사랑해", backing = backing, reading = "saranghae"), line(3_000, "x"))
        assertEquals(lines, OfflineLyricsText.read(OfflineLyricsText.write(lines)))
        assertEquals("The choice of an older one is known too", "1a2b", OfflineLyricsText.sourcesStamp("v3 1a2b\n1000\tx"))
        // Singing goes on behind the line, so there is no pause yet
        assertEquals(2, lyricRows(timed(line(0, "a", 1_000).copy(backing = line(900, "b", 5_000)), line(8_000, "c"))).size)
    }

    @Test
    fun dotsStandOnlyInLongPauses() {
        val rows = lyricRows(timed(line(6_000, "a", 8_000), line(9_000, "b"), line(10_000, ""), line(15_000, "c"), line(30_000, "d"), line(31_000, "")))
        assertEquals(listOf(0L, 6_000L, 9_000L, 10_000L, 15_000L, 30_000L), rows.map { it.fromMs })
        assertEquals(listOf(0, 3), rows.indices.filter { rows[it] is LyricRow.Pause })
        assertEquals(1, rowAt(rows, 8_500))
        assertEquals(3, rowAt(rows, 12_000))
        assertEquals(0, rowAt(lyricRows(timed(line(2_000, "a"))), 0))
    }

    @Test
    fun aWordLightsUpRisesAndSwellsOnlyWhenHeld() {
        val quick = LyricWordUi(1_000, 1_200, 0, 5)
        assertEquals(0f, sungShare(quick, 900))
        assertEquals(0.5f, sungShare(quick, 1_100), 0.001f)
        assertEquals(1f, sungShare(LyricWordUi(5, 5, 0, 1), 5))
        assertEquals(0f, risen(quick, 1_000))
        assertTrue(risen(quick, 1_200) < 1f)
        assertEquals(1f, risen(quick, 1_300))
        assertEquals(0f, heldSwell(quick, "hello", 1_100))
        val held = LyricWordUi(1_000, 3_000, 0, 2)
        assertTrue(heldSwell(held, "oh", 2_000) > 0.9f)
        assertEquals(0f, heldSwell(held, "oh", 3_000))
        assertTrue(heldSwell(LyricWordUi(0, 400, 0, 1), "愛", 200) < heldSwell(LyricWordUi(0, 400, 0, 1), "a", 200))
        assertEquals(listOf(1f, 0f, 0f), listOf(0, 1, 2).map { dotFill(it, 0.3f) })
    }

    @Test
    fun thePlaceRunsEvenlyBetweenWhatThePlayerTells() {
        val place = SmoothPlace(1_000.0)
        var last = 1_000L
        for (frame in 1..250) {
            val real = 1_000 + frame * 8L
            val now = place.step(1_000 + (frame * 8L) / 250 * 250, 8.0)
            assertTrue("step ${now - last}", now - last in 5..11)
            assertTrue("off by ${now - real}", abs(now - real) < 40)
            last = now
        }
        assertEquals(60_000L, place.step(60_000, 8.0))
        // Nothing more comes from the player: it waits
        repeat(1_000) { last = place.step(60_000, 8.0) }
        assertTrue(last <= 60_800)
    }

    @Test
    fun likedColorsComeFromTheCoversAndStayCalm() {
        val half = IntArray(64) { if (it % 8 < 4) 0xFF101010.toInt() else 0xFFE02020.toInt() }
        assertEquals(0xE02020, mostTelling(half, 8))
        val colors = likedColors(listOf(0xE02020))
        assertEquals(4, colors.distinct().size + 1)
        assertTrue(colors.all { it.red > it.green && it.red < 0.9f })
        val grey = likedColors(listOf(0x808080)).first()
        assertEquals(grey.red, grey.green, 0.01f)
        assertEquals(4, likedColors(emptyList()).distinct().size)
    }
}
