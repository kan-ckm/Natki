package app.natki.mobile.core.link

import app.natki.mobile.core.MusicService
import app.natki.mobile.core.Track
import app.natki.mobile.core.offline.PlayRecord

data class SharedLike(val track: Track, val atMs: Long?)

data class SharedPlaylist(val id: String, val name: String, val createdAtMs: Long, val songs: List<Track>)

/** Without a [text] the song goes back to having none of its own. */
data class SharedLyrics(val songId: String, val text: String?, val atMs: Long)

/** The [picture] a playlist has on the computer, empty when it goes by its songs. The [tag] tells it from the one before. */
class SharedCover(val listId: String, val tag: String, val picture: ByteArray)

/** The ones that changed, and whether there are [more] to ask for. */
class CoverNews(val covers: List<SharedCover> = emptyList(), val more: Boolean = false)

/** What can be done to the library between two syncs. A playlist's edit is one of them too, and the two that only [LIKED] or [LYRICS] can be seen in the library itself. */
enum class Deed { LIKED, UNLIKED, PUT_IN, TAKEN_OUT, LIST_CHANGED, LIST_GONE_HERE, LIST_GONE_EVERYWHERE, OFFSET_CHANGED, LYRICS }

data class Done(val deed: Deed, val listId: String, val songId: String, val atMs: Long)

/** Everything the computer may have to know. */
class SharedLibrary(
    val likes: List<SharedLike>,
    val lists: List<SharedPlaylist>,
    val offsets: Map<String, Long>,
    val lyrics: List<SharedLyrics>,
    val plays: List<PlayRecord>,
    val done: List<Done>,
)

/** What the listener says to a sync that would take much away. */
enum class Removals { ASK, APPLY, KEEP }

/** So much would go, [onComputer] or here. Nothing was changed yet. */
data class Hold(val onComputer: Boolean, val likes: Int, val playlists: Int, val songs: Int)

/** A sync that waits for an answer, see [Hold]. */
class HeldBack(val hold: Hold) : Exception()

/** The library at one moment, and what it was told to remember by the sync before. */
class LibrarySnapshot(
    val partnerId: String,
    val library: SharedLibrary,
    val memory: String?,
    /** The last thing that was done, so that [SyncStore.apply] can tell when there is more. */
    val lastDone: Long,
    val playIds: List<Long>,
)

/** What a sync changes here. */
class LibraryChanges(
    val renamed: Map<String, String> = emptyMap(),
    val likes: List<SharedLike> = emptyList(),
    val lists: List<SharedPlaylist> = emptyList(),
    val goneLists: List<String> = emptyList(),
    val offsets: Map<String, Long> = emptyMap(),
    val lyrics: List<SharedLyrics> = emptyList(),
    val plays: List<PlayRecord> = emptyList(),
    val gonePlays: List<PlayRecord> = emptyList(),
    /** What the computer knows of a listener who has no name or photo here. The photo is in base64. */
    val name: String = "",
    val photo: String = "",
    /** Where this phone is signed in now because the computer is. */
    val signedIn: List<MusicService> = emptyList(),
    /** The computer started over and needs another round. */
    val again: Boolean = false,
    /** Null when the two are strangers from now on. */
    val memory: String? = null,
)

/** The phone's library as a sync sees it. Everything here reads or writes a database. */
interface SyncStore {
    /** From here on every change is written down. Only what was heard with another computer is forgotten for [partnerId]. */
    fun snapshot(partnerId: String): LibrarySnapshot

    /** All of it or nothing. False when something was done here since [seen], and nothing was changed then. */
    fun apply(seen: LibrarySnapshot, changes: LibraryChanges): Boolean

    /** The tag of the picture each playlist has, empty without one. */
    fun coverTags(): Map<String, String>

    fun putCovers(covers: List<SharedCover>)

    /** Null before the first sync. */
    fun memory(partnerId: String): String?

    /** The library stays as it is. */
    fun forget()
}
