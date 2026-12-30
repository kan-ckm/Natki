package app.natki.mobile

import app.natki.mobile.core.db.OldLibrary
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class OldLibraryTest {
    /** Shortened from the file beta-0.5 writes. */
    private val file = """
        {
          "songs": {
            "a": {"id": "a", "item": {"id": "a", "title": "Tarantino", "artists": [{"name": "LISA", "id": null}],
                  "album": {"name": "PRESS PLAY", "id": ""}, "duration": 172, "thumbnail": "https://example/a.jpg", "explicit": true},
                  "likedAt": 1798591530125, "lastPlayedAt": null, "playCount": 0, "listenedMs": 0},
            "b": {"id": "b", "item": {"id": "b", "title": "Đêm", "artists": [{"name": "X"}, {"name": "Y"}],
                  "album": null, "duration": null, "thumbnail": null, "explicit": false},
                  "likedAt": null, "lastPlayedAt": 5, "playCount": 1, "listenedMs": 90000}
          },
          "playlists": [{"id": "p", "name": "Focus", "createdAt": 7, "songIds": ["b", "gone", "a"], "isPinned": true}],
          "events": [{"songId": "b", "playedAt": 5, "playTime": 90000}, {"songId": "gone", "playedAt": 6}],
          "settings": {"recentSearches": ["lisa", ""]}
        }
    """

    @Test
    fun keepsLikesPlaylistsAndHistory() {
        val old = OldLibrary.parse(file)

        val (song, likedAt) = old.liked.single()
        assertEquals(listOf("a", "Tarantino", "LISA", "PRESS PLAY"), listOf(song.id, song.title, song.artist, song.album))
        assertEquals(172L, song.durationSecs)
        assertTrue(song.explicit)
        assertEquals(1798591530125, likedAt)

        val playlist = old.playlists.single()
        assertTrue(playlist.pinned)
        assertEquals(listOf("b", "a"), playlist.songs.map { it.id })

        val play = old.plays.single()
        assertEquals("X, Y", play.track.artist)
        assertEquals("", play.track.album)
        assertEquals("", play.track.thumbnail)
        assertNull(play.track.durationSecs)
        assertEquals(5L to 90_000L, play.at to play.listenedMs)
        assertEquals(listOf("lisa"), old.searches)
    }

    @Test
    fun anEmptyLibraryIsFine() {
        val old = OldLibrary.parse("{}")
        assertTrue(old.liked.isEmpty() && old.playlists.isEmpty() && old.plays.isEmpty() && old.searches.isEmpty())
    }
}
