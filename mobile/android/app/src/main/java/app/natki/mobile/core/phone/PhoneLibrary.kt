package app.natki.mobile.core.phone

import app.natki.mobile.core.CollectionDetail
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.TextFold
import app.natki.mobile.core.Track
import app.natki.mobile.core.artistKey
import app.natki.mobile.core.artistNames

/** In front of the id of everything that is a file on this phone: neither YouTube nor the computer knows it. */
const val PHONE_ID = "phone:"

private const val ALBUM = PHONE_ID + "album:"
private const val ARTIST = PHONE_ID + "artist:"
private const val FOLDER = PHONE_ID + "folder:"

/** All the songs on the phone as one collection. */
const val PHONE_ALL = PHONE_ID + "all"

fun isOnPhone(id: String): Boolean = id.startsWith(PHONE_ID)

/** A music file on the phone. */
data class PhoneSong(
    val track: Track,
    val uri: String,
    /** The folder it is in. */
    val folder: String,
    /** What kind of file it is, as in "FLAC". */
    val format: String,
    val kbps: Int = 0,
    val bytes: Long = 0,
    val addedAtSecs: Long = 0,
    val albumId: Long = 0,
    /** Its place on the album, over all the discs. */
    val place: Int = 0,
) {
    val sound: String get() = if (kbps > 0) "$format · $kbps kbps" else format
}

/** Songs that belong together: an album, an artist or a folder. */
data class PhoneGroup(val id: String, val name: String, val detail: String, val songs: List<PhoneSong>) {
    val isAlbum: Boolean get() = id.startsWith(ALBUM)
    val cover: String get() = songs.firstOrNull { it.track.thumbnail.isNotEmpty() }?.track?.thumbnail.orEmpty()
}

/** The music files on the phone. Nothing is known of them until someone lets Natki look. */
class PhoneLibrary(val songs: List<PhoneSong> = emptyList(), val isAllowed: Boolean = false, val isRead: Boolean = false) {
    private val byId by lazy { songs.associateBy { it.track.id } }

    /** By name, the way they stand on the page. */
    val byName: List<PhoneSong> by lazy { songs.sortedBy { TextFold.normalizeVi(it.track.title) } }
    val newest: List<PhoneSong> by lazy { songs.sortedByDescending { it.addedAtSecs } }

    val albums: List<PhoneGroup> by lazy {
        songs.filter { it.track.album.isNotBlank() }.groupBy { it.albumId }.map { (id, its) ->
            val artists = its.map { it.track.artist }.filter { it.isNotBlank() }.groupingBy { it }.eachCount()
            PhoneGroup(ALBUM + id, its.first().track.album, artists.maxByOrNull { it.value }?.key.orEmpty(), its.sortedWith(compareBy({ it.place }, { it.track.title })))
        }.sortedBy { TextFold.normalizeVi(it.name) }
    }

    val artists: List<PhoneGroup> by lazy {
        songs.flatMap { song -> song.track.artistNames().map { it to song } }.groupBy({ artistKey(it.first) }, { it })
            .map { (key, its) -> PhoneGroup(ARTIST + key, its.first().first, "", its.map { it.second }.sortedBy { TextFold.normalizeVi(it.track.title) }) }
            .sortedBy { TextFold.normalizeVi(it.name) }
    }

    val folders: List<PhoneGroup> by lazy {
        songs.groupBy { it.folder }.map { (path, its) ->
            PhoneGroup(FOLDER + path, path.substringAfterLast('/'), path.substringBeforeLast('/', ""), its.sortedBy { TextFold.normalizeVi(it.track.title) })
        }.sortedBy { TextFold.normalizeVi(it.name) }
    }

    fun find(id: String): PhoneSong? = byId[id]

    fun albumOf(id: String): PhoneGroup? = find(id)?.let { song -> albums.firstOrNull { it.id == ALBUM + song.albumId } }

    fun artistOf(id: String): PhoneGroup? = find(id)?.track?.artistNames()?.firstOrNull()?.let { name -> artists.firstOrNull { it.id == ARTIST + artistKey(name) } }

    /** Empty once the last of its files is gone. */
    fun collection(id: String): CollectionDetail {
        val group = when {
            id.startsWith(ALBUM) -> albums
            id.startsWith(ARTIST) -> artists
            else -> folders
        }.firstOrNull { it.id == id }
        val detail = if (id.startsWith(ALBUM)) group?.detail.orEmpty() else ""
        return CollectionDetail(id, group?.name.orEmpty(), detail, group?.cover.orEmpty(), CollectionKind.PHONE, group?.songs.orEmpty().map { it.track })
    }
}

/** The same file has the same id for as long as it stays where it is, also after Android has made its list of files anew. */
fun phoneSongId(path: String): String = PHONE_ID + textHash(path)

/** A short name for a long text, sixteen digits of FNV-1a. */
fun textHash(text: String): String {
    var hash = -0x340d631b7bdddcdbL
    text.toByteArray().forEach { hash = (hash xor (it.toLong() and 0xff)) * 0x100000001b3L }
    return "%016x".format(hash)
}

/** Files without tags are often called "Artist - Title". */
internal fun nameOf(title: String, artist: String): Pair<String, String> {
    val known = artist.takeIf { it.isNotBlank() && it != "<unknown>" }?.split(';')?.joinToString(", ") { it.trim() }
    if (known != null) return title to known
    val parts = title.split(" - ", limit = 2).map { it.trim() }
    return if (parts.size == 2 && parts.all { it.isNotEmpty() }) parts[1] to parts[0] else title to ""
}

/** [now] is what the computer says a playlist holds. It can't know the files on this phone, which stay behind the song they came after. */
internal fun keepPhoneSongs(before: List<Track>, now: List<Track>): List<Track> {
    if (before.none { isOnPhone(it.id) }) return now
    val kept = now.toMutableList()
    var after: String? = null
    before.forEach { track ->
        val at = kept.indexOfFirst { it.id == track.id }
        if (at < 0 && isOnPhone(track.id)) kept.add(kept.indexOfFirst { it.id == after } + 1, track)
        if (at >= 0 || isOnPhone(track.id)) after = track.id
    }
    return kept
}
