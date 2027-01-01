package app.natki.mobile

import app.natki.mobile.core.LibrarySearch
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class LibrarySearchTest {
    private val run = Track("1", "Chạy Ngay Đi", "Sơn Tùng M-TP")
    private val rain = Track("2", "Mưa Chạy", "Ai Đó")
    private val hello = Track("3", "Hello", "Adele")
    private val search = LibrarySearch(
        playlists = listOf(UserPlaylist("p", "Chạy bộ", 2, listOf(rain, hello)), UserPlaylist("q", "Buổi sáng", 0, emptyList())),
        songs = listOf(rain, run),
    )

    @Test
    fun marksAndCaseDontMatterAndABeginningComesFirst() {
        val found = search.find("chay")
        assertEquals(listOf("p"), found.playlists.map { it.id })
        assertEquals(listOf("1", "2"), found.songs.map { it.id })
    }

    @Test
    fun wordsMayComeFromTitleAndArtistInAnyOrder() {
        assertEquals(listOf("1"), search.find("tùng chạy").songs.map { it.id })
    }

    @Test
    fun aSongThatIsOnlyInAPlaylistIsFoundOnce() {
        assertEquals(listOf("3"), search.find("adele").songs.map { it.id })
    }

    @Test
    fun nothingTypedFindsNothing() {
        assertTrue(search.find("  ").isEmpty)
    }
}
