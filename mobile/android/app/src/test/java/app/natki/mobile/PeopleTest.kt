package app.natki.mobile.ui

import app.natki.mobile.core.CollectionDetail
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.Track
import app.natki.mobile.core.portrait
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PeopleTest {
    @Test
    fun aDateSaysAsMuchAsTheSourceKnew() {
        assertEquals("2019", releaseDate("2019", Locale.ENGLISH))
        assertEquals("Nov 2020", releaseDate("2020-11", Locale.ENGLISH))
        assertEquals("Mar 17, 2014", releaseDate("2014-03-17", Locale.ENGLISH))
        assertNull(releaseDate("soon", Locale.ENGLISH))
    }

    @Test
    fun picturesAreAskedForInTheSizeTheyAreShown() {
        assertEquals("https://a/b=w160-h160-p-l90-rj", portrait("https://a/b=w2880-h1200-p-l90-rj", 160))
        assertEquals("https://a/b.jpg", portrait("https://a/b.jpg", 160))
    }

    @Test
    fun sharedLinksOpenOnYouTubeMusic() {
        assertEquals("Rain \u00b7 Mai\nhttps://music.youtube.com/watch?v=abc", ShareLinks.of(Track("abc", "Rain", "Mai")))
        fun detail(id: String, kind: CollectionKind) = CollectionDetail(id, "Rain", "", "", kind, emptyList())
        assertEquals("Rain\nhttps://music.youtube.com/browse/MP1", ShareLinks.of(detail("MP1", CollectionKind.YT_ALBUM)))
        assertEquals("Rain\nhttps://music.youtube.com/playlist?list=PL1", ShareLinks.of(detail("PL1", CollectionKind.YT_PLAYLIST)))
    }
}
