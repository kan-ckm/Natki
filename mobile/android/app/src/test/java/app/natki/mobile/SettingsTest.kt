package app.natki.mobile

import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.HomeSection
import app.natki.mobile.core.LyricSources
import app.natki.mobile.core.SettingEntry
import app.natki.mobile.core.SettingSearch
import app.natki.mobile.core.SuggestionFilter
import app.natki.mobile.core.Track
import app.natki.mobile.playback.QueueLogic
import app.natki.mobile.playback.evenedVolume
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class SettingsTest {
    private fun song(id: String, title: String = id, explicit: Boolean = false) = Track(id, title, "artist", explicit = explicit)

    private val sections = listOf(
        HomeSection("a", "Mixed", listOf(HomeItem.Song(song("1")), HomeItem.Song(song("2", explicit = true)), HomeItem.Song(song("3", "AI cover")))),
        HomeSection("b", "Only AI", listOf(HomeItem.Collection("x", "AI cover hits", "", "", CollectionKind.YT_PLAYLIST))),
    )
    private val looksAi = { title: String, _: String -> title.startsWith("AI cover") }

    private fun ids(filter: SuggestionFilter) = filter.apply(sections, looksAi).map { section -> section.id to section.items.size }

    @Test
    fun suggestionsLeaveOutWhatSomeoneDoesNotWant() {
        assertSame(sections, SuggestionFilter(hideExplicit = false, hideAi = false).apply(sections, looksAi))
        assertEquals(listOf("a" to 2, "b" to 1), ids(SuggestionFilter(hideExplicit = true, hideAi = false)))
        assertEquals("A shelf with nothing left goes too", listOf("a" to 2), ids(SuggestionFilter(hideExplicit = false, hideAi = true)))
        assertEquals(listOf("a" to 1), ids(SuggestionFilter(hideExplicit = true, hideAi = true)))
    }

    @Test
    fun loudSongsAreTurnedDownAndQuietOnesLeftAlone() {
        assertEquals(1f, evenedVolume(null), 0f)
        assertEquals(1f, evenedVolume(-5.0), 0f)
        assertEquals(0.501f, evenedVolume(6.0), 0.001f)
        assertEquals("Never so quiet that the song seems gone", 0.18f, evenedVolume(40.0), 0f)
    }

    @Test
    fun aSettingIsFoundWithoutAccentsAndByItsEnglishName() {
        val search = SettingSearch(listOf(SettingEntry("playback", "Bỏ khoảng lặng", "Skip silence"), SettingEntry("lyrics", "Cỡ chữ", "Text size"), SettingEntry("home", "Ẩn nhạc do AI tạo", "Hide AI-generated music")))
        fun found(query: String) = search.find(query).map { it.page }
        assertEquals(listOf("playback"), found("khoang lang"))
        assertEquals(listOf("lyrics"), found("size"))
        assertEquals(listOf("home"), found("AI nhạc"))
        assertEquals(emptyList<String>(), found("  "))
        assertEquals(emptyList<String>(), found("bluetooth"))
    }

    @Test
    fun moreSongsJoinBeforeTheQueueRunsOut() {
        assertFalse(QueueLogic.runsLow(queueSize = 0, currentIndex = -1))
        assertFalse(QueueLogic.runsLow(queueSize = 10, currentIndex = 6))
        assertTrue(QueueLogic.runsLow(queueSize = 10, currentIndex = 7))
        assertEquals(listOf("3", "4"), QueueLogic.newSongs(listOf(song("1"), song("2")), listOf(song("2"), song("3"), song("3"), song("4"))).map { it.id })
    }

    @Test
    fun sourcesKeepTheirOrderWhenTheCoreGainsAndLosesSome() {
        val kept = LyricSources(order = listOf("C", "Gone", "A"), off = setOf("A", "Gone"))
        assertEquals(listOf("C", "A", "B", "New"), kept.arranged(listOf("A", "B", "C", "New")))
        assertEquals(listOf("C", "B", "New"), kept.on(listOf("A", "B", "C", "New")))
        assertEquals(listOf("A", "B"), LyricSources().on(listOf("A", "B")))
    }

    @Test
    fun onlyAChoiceThatFindsOtherLyricsHasAnotherStamp() {
        assertEquals("", LyricSources().stamp)
        assertEquals("An order nobody goes by changes nothing", "", LyricSources(order = listOf("B", "A")).stamp)
        val stamps = listOf(
            LyricSources(off = setOf("A")),
            LyricSources(inOrder = true),
            LyricSources(order = listOf("B", "A"), inOrder = true),
            LyricSources(order = listOf("A", "B"), inOrder = true),
        ).map { it.stamp }
        assertEquals(stamps.size, (stamps - "").toSet().size)
    }
}
