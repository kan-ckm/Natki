package app.natki.mobile

import app.natki.mobile.core.Track
import app.natki.mobile.core.phone.PhoneLibrary
import app.natki.mobile.core.phone.PhoneSong
import app.natki.mobile.core.phone.embeddedCover
import app.natki.mobile.core.phone.keepPhoneSongs
import app.natki.mobile.core.phone.nameOf
import app.natki.mobile.core.phone.phoneSongId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PhoneLibraryTest {
    private fun song(path: String, title: String, artist: String = "", album: String = "", albumId: Long = 0, place: Int = 0, added: Long = 0) =
        PhoneSong(Track(phoneSongId(path), title, artist, album), "content://$path", path.substringBeforeLast('/'), "FLAC", kbps = 900, addedAtSecs = added, albumId = albumId, place = place)

    private val library = PhoneLibrary(
        listOf(
            song("/music/b/2.flac", "Zwei", "Ann, Bob", "Album", 7, place = 2, added = 5),
            song("/music/b/1.flac", "Eins", "Ann", "Album", 7, place = 1, added = 9),
            song("/download/x.mp3", "Ấm", added = 7),
        ),
        isAllowed = true,
        isRead = true,
    )

    @Test
    fun aFileKeepsItsIdAndIsNoSongOfYouTube() {
        assertEquals(phoneSongId("/music/a.mp3"), phoneSongId("/music/a.mp3"))
        assertTrue(phoneSongId("/music/a.mp3") != phoneSongId("/music/b.mp3"))
        // As the desktop's hash, known from FNV's own test values
        assertEquals("phone:af63dc4c8601ec8c", phoneSongId("a"))
    }

    @Test
    fun filesAreFoundByAlbumArtistAndFolder() {
        val album = library.albums.single()
        assertEquals("Album" to "Ann", album.name to album.detail.substringBefore(","))
        assertEquals(listOf("Eins", "Zwei"), album.songs.map { it.track.title })
        assertEquals(listOf("Ann" to 2, "Bob" to 1), library.artists.map { it.name to it.songs.size })
        assertEquals(listOf("b", "download"), library.folders.map { it.name })
        assertEquals(listOf("Eins", "Ấm", "Zwei"), library.newest.map { it.track.title })
        // Accents don't send a name to the end
        assertEquals(listOf("Ấm", "Eins", "Zwei"), library.byName.map { it.track.title })
        assertEquals(album.songs.map { it.track }, library.collection(album.id).songs)
        assertTrue(library.collection("phone:album:99").songs.isEmpty())
        assertEquals(album, library.albumOf(phoneSongId("/music/b/1.flac")))
        assertNull(library.artistOf(phoneSongId("/download/x.mp3")))
    }

    @Test
    fun aFileWithoutTagsIsNamedByItsFileName() {
        assertEquals("Numb" to "Linkin Park", nameOf("Linkin Park - Numb", "<unknown>"))
        assertEquals("Recording" to "", nameOf("Recording", ""))
        assertEquals("A - B" to "Ann, Bob", nameOf("A - B", "Ann; Bob"))
    }

    @Test
    fun aSyncLeavesTheFilesInAPlaylist() {
        val (a, b, c) = listOf("a", "b", "c").map { Track(it, it, "") }
        val (one, two, three) = (1..3).map { Track("phone:$it", "$it", "") }
        // The computer moved c up, took b out and never heard of the files
        assertEquals(listOf(one, c, a, two, three), keepPhoneSongs(listOf(one, a, two, three, b, c), listOf(c, a)))
        assertEquals(listOf(one, two), keepPhoneSongs(listOf(one, a, two), emptyList()))
        assertEquals(listOf(c, a), keepPhoneSongs(listOf(a, b), listOf(c, a)))
    }

    @Test
    fun aLargePlaceGetsThePictureInTheFile() {
        assertEquals("natki-embedded:34", embeddedCover("content://media/external/audio/albumart/12?song=34"))
        assertNull(embeddedCover("https://lh3.googleusercontent.com/x=w60-h60"))
    }
}
