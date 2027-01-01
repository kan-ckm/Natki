package app.natki.mobile.core

/** Who made something, or where it belongs. Without an [id] YouTube has no page for it. */
data class Credit(val name: String, val id: String? = null)

/** The pages a song belongs to. The library doesn't keep them, they are asked for when someone goes there. */
data class SongCredits(val artists: List<Credit>, val album: Credit?)

/** A list YouTube puts together at the moment it is played. */
data class Mix(val playlistId: String?, val videoId: String?, val params: String?)

/** Opens the whole of a shelf that only shows its beginning. */
data class WholeShelf(val id: String, val params: String?) {
    val isPlaylist get() = id.startsWith("VL")
}

data class ArtistShelf(val title: String, val items: List<HomeItem>, val whole: WholeShelf? = null) {
    val songs: List<Track> get() = items.filterIsInstance<HomeItem.Song>().map { it.track }
}

data class ArtistDetail(
    val name: String,
    val photo: String,
    /** How many listen, in YouTube's own words. */
    val audience: String,
    val about: String,
    val shuffle: Mix?,
    val radio: Mix?,
    val shelves: List<ArtistShelf>,
)

data class CreditedArtist(val name: String, val id: String?, val photo: String)

data class AboutText(val text: String, val source: String, val url: String?)

/** What is known about a song so far; it grows while the sources answer one by one. */
data class SongInfo(
    val artists: List<CreditedArtist>,
    val album: Credit?,
    val genre: String?,
    /** 2014-03-17, 2020-11 or 2019. */
    val released: String?,
    val writtenBy: String?,
    val producedBy: String?,
    val label: String?,
    val lengthSecs: Long?,
    /** The same song as told by different sources, the best one first. */
    val about: List<AboutText>,
)

private val PICTURE_SIZE = Regex("=w\\d+-h\\d+")

/** YouTube cuts its pictures to the size a link asks for, and what it lists is either tiny or far too wide for a round one. */
fun portrait(url: String, pixels: Int): String = url.replace(PICTURE_SIZE, "=w$pixels-h$pixels")
