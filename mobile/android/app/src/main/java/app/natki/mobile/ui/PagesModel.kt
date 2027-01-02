package app.natki.mobile.ui

import app.natki.mobile.core.ArtistDetail
import app.natki.mobile.core.CollectionDetail
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.Mix
import app.natki.mobile.core.Mood
import app.natki.mobile.core.NatkiCoreClient
import app.natki.mobile.core.SongCredits
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.core.WholeShelf
import app.natki.mobile.core.phone.PhoneGroup
import app.natki.mobile.core.phone.PhoneLibrary
import app.natki.mobile.i18n.NatkiStrings
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** A page over a tab. The [key] belongs to this one opening of it, the same artist can lie in the pile twice. */
sealed interface OpenPage {
    val key: Long
}

data class OpenCollection(
    override val key: Long,
    val detail: CollectionDetail,
    val isLoading: Boolean = false,
    val isLoadingMore: Boolean = false,
    val error: String? = null,
    /** The song whose album this is, as long as nothing else is known of it. */
    val of: Track? = null,
) : OpenPage

data class OpenArtist(
    override val key: Long,
    val name: String,
    val photo: String = "",
    /** Null while only [of], a song of theirs, is known. */
    val id: String? = null,
    val of: Track? = null,
    val detail: ArtistDetail? = null,
    val error: String? = null,
    /** Their shuffle or radio is being put together. */
    val isStarting: Boolean = false,
) : OpenPage

/** Everything on a shelf that only showed its beginning. */
data class OpenShelf(
    override val key: Long,
    val title: String,
    val whole: WholeShelf,
    val items: List<HomeItem>? = null,
    val error: String? = null,
) : OpenPage

/** Far beyond any real playlist, so an answer that keeps pointing at itself can't load forever. */
private const val MAX_COLLECTION_PAGES = 100

private const val MAX_CREDITS = 64

/**
 * The pages opened from each other, the last one on top. Each loads on its own and stops when it is closed. [saved] finds
 * an album or a playlist of someone else in the library, and [savedChanged] says that what is kept of one has changed.
 */
class PagesModel(
    private val core: NatkiCoreClient,
    private val work: CoroutineScope,
    private val strings: () -> NatkiStrings,
    private val saved: (id: String) -> UserPlaylist?,
    private val savedChanged: () -> Unit,
) {
    private val _state = MutableStateFlow<List<OpenPage>>(emptyList())
    val state: StateFlow<List<OpenPage>> = _state.asStateFlow()

    private val jobs = HashMap<Long, Job>()
    private val credits = HashMap<String, SongCredits>()
    private var lastKey = 0L

    val collection: OpenCollection? get() = _state.value.lastOrNull() as? OpenCollection

    private fun open(page: OpenPage) {
        _state.update { it + page }
        retry(page)
    }

    private inline fun <reified P : OpenPage> change(key: Long, crossinline to: (P) -> P) =
        _state.update { pages -> pages.map { if (it.key == key && it is P) to(it) else it } }

    private inline fun <reified P : OpenPage> page(key: Long): P? = _state.value.firstOrNull { it.key == key } as? P

    fun close() {
        val top = _state.value.lastOrNull() ?: return
        jobs.remove(top.key)?.cancel()
        _state.update { it - top }
    }

    fun closeAll() {
        jobs.values.forEach { it.cancel() }
        jobs.clear()
        _state.value = emptyList()
    }

    /** Loads a page, for the first time or after it failed. */
    fun retry(page: OpenPage) {
        jobs.remove(page.key)?.cancel()
        jobs[page.key] = work.launch {
            when (page) {
                is OpenCollection -> if (page.detail.kind != CollectionKind.USER_PLAYLIST && page.detail.kind != CollectionKind.PHONE) loadCollection(page)
                is OpenArtist -> loadArtist(page)
                is OpenShelf -> loadShelf(page)
            }
        }
    }

    // ---- albums and playlists

    fun openCollection(id: String, kind: CollectionKind, title: String = "", cover: String = "") {
        if (collection?.detail?.id == id) return
        val kept = saved(id)
        val name = title.ifBlank { if (kind == CollectionKind.LIKED_SONGS) strings().filterLiked else "" }
        open(OpenCollection(++lastKey, CollectionDetail(id, name, kept?.saved?.artist.orEmpty(), cover, kind, kept?.songs.orEmpty()), isLoading = kept == null))
    }

    fun openLiked() = openCollection("liked", CollectionKind.LIKED_SONGS)

    fun openPlaylist(playlist: UserPlaylist) {
        playlist.saved?.let { return openCollection(playlist.id, it.kind, playlist.name, it.cover) }
        if (collection?.detail?.id == playlist.id) return
        open(OpenCollection(++lastKey, playlist.toDetail()))
    }

    /** The album a song is on, which is only looked up now. */
    fun openAlbumOf(track: Track) {
        val detail = CollectionDetail("", track.album, track.artist, track.thumbnail, CollectionKind.YT_ALBUM, emptyList())
        open(OpenCollection(++lastKey, detail, isLoading = true, of = track))
    }

    private suspend fun loadCollection(page: OpenCollection) {
        val (key, seed) = page
        val kept = saved(seed.id)
        change<OpenCollection>(key) { it.copy(isLoading = kept == null, error = null) }
        val credits = page.of?.let { creditsOf(it) }
        val id = if (page.of == null) seed.id else credits?.album?.id
        if (id == null) {
            val error = if (credits == null) strings().collectionLoadError else strings().people.noAlbum
            return change<OpenCollection>(key) { it.copy(isLoading = false, error = error) }
        }
        core.fetchCollection(id, seed.kind)
            .onSuccess { found ->
                val detail = if (seed.kind == CollectionKind.LIKED_SONGS) found.copy(title = strings().filterLiked) else found
                change<OpenCollection>(key) { it.copy(detail = detail, isLoading = false) }
                loadRest(key)
                bringUpToDate(key)
            }
            .onFailure {
                // Saved songs are still there without a network
                if (kept == null) change<OpenCollection>(key) { it.copy(isLoading = false, error = strings().collectionLoadError) }
            }
    }

    /** A saved playlist of someone else goes on changing, what is kept of it follows whenever it is opened. */
    private suspend fun bringUpToDate(key: Long) {
        val now = page<OpenCollection>(key)?.detail?.takeIf { it.more == null && it.songs.isNotEmpty() } ?: return
        val kept = saved(now.id) ?: return
        if (now.songs.distinctBy { it.id } == kept.songs && now.title == kept.name) return
        core.saveCollection(now)
        savedChanged()
    }

    /** YouTube hands out a long playlist a hundred songs at a time; the first ones show while the rest arrive. */
    private suspend fun loadRest(key: Long) {
        repeat(MAX_COLLECTION_PAGES) {
            val now = page<OpenCollection>(key)?.detail?.takeIf { it.more != null } ?: return
            change<OpenCollection>(key) { it.copy(isLoadingMore = true) }
            val longer = further(now)
            change<OpenCollection>(key) { open ->
                if (longer == null) open.copy(isLoadingMore = false) else open.copy(isLoadingMore = longer.more != null, detail = open.detail.copy(songs = longer.songs, more = longer.more))
            }
            if (longer == null) return
        }
        change<OpenCollection>(key) { it.copy(isLoadingMore = false) }
    }

    /** With the songs that come after the ones it has, null when they didn't arrive. */
    private suspend fun further(detail: CollectionDetail): CollectionDetail? {
        val next = core.moreSongs(detail.more ?: return null).getOrNull() ?: return null
        // YouTube's second page can start over from the first song
        val have = detail.songs.mapTo(HashSet()) { it.id }
        return detail.copy(songs = detail.songs + next.songs.filter { have.add(it.id) }, more = next.more)
    }

    /** What an album or a playlist holds without opening it: what is kept of it, or its first songs. Null when nothing came. */
    suspend fun peek(card: HomeItem.Collection): CollectionDetail? {
        saved(card.id)?.let { kept -> return CollectionDetail(card.id, kept.name, kept.saved?.artist.orEmpty(), card.thumbnail, card.kind, kept.songs) }
        val found = core.fetchCollection(card.id, card.kind).getOrNull() ?: return null
        return found.copy(title = found.title.ifBlank { card.title }, thumbnail = found.thumbnail.ifBlank { card.thumbnail })
    }

    /** Goes on with every song of [detail], or with as many as arrived. */
    fun withAll(detail: CollectionDetail, then: (CollectionDetail) -> Unit) {
        work.launch {
            var whole = detail
            var pages = 0
            while (whole.more != null && pages++ < MAX_COLLECTION_PAGES) whole = further(whole) ?: break
            then(whole)
        }
    }

    suspend fun artist(id: String): ArtistDetail? = core.artist(id).getOrNull()

    fun retryRest() {
        val open = collection ?: return
        if (open.isLoadingMore) return
        jobs.remove(open.key)?.cancel()
        jobs[open.key] = work.launch { loadRest(open.key) }
    }

    /** One's own playlists and the liked songs follow every change, and a deleted playlist has no page any more. */
    fun libraryChanged(liked: List<Track>, playlists: List<UserPlaylist>) = _state.update { pages ->
        pages.mapNotNull { page ->
            when ((page as? OpenCollection)?.detail?.kind) {
                CollectionKind.LIKED_SONGS -> page.copy(detail = page.detail.copy(title = strings().filterLiked, songs = liked))
                CollectionKind.USER_PLAYLIST -> playlists.firstOrNull { it.id == page.detail.id }?.let { page.copy(detail = it.toDetail()) }
                else -> page
            }
        }
    }

    /** What is open of the phone's files follows them too. */
    fun phoneChanged(phone: PhoneLibrary) = _state.update { pages ->
        pages.map { page ->
            if (page !is OpenCollection || page.detail.kind != CollectionKind.PHONE || !phone.isRead) return@map page
            val now = phone.collection(page.detail.id)
            page.copy(detail = if (now.songs.isEmpty()) page.detail.copy(songs = emptyList()) else now.copy(title = page.detail.title))
        }
    }

    fun openPhone(group: PhoneGroup, title: String = group.name) =
        open(OpenCollection(++lastKey, CollectionDetail(group.id, title, group.detail.takeIf { group.isAlbum }.orEmpty(), group.cover, CollectionKind.PHONE, group.songs.map { it.track })))

    fun renamed(ids: Map<String, String>) = _state.update { pages ->
        pages.map { page -> if (page is OpenCollection) ids[page.detail.id]?.let { page.copy(detail = page.detail.copy(id = it)) } ?: page else page }
    }

    // ---- artists

    fun openArtist(id: String, name: String, photo: String = "") {
        if ((_state.value.lastOrNull() as? OpenArtist)?.id == id) return
        open(OpenArtist(++lastKey, name, photo, id))
    }

    /** Whoever made [track], or the one of them called [name]. Their page is only looked up now. */
    fun openArtistOf(track: Track, name: String = track.artist.substringBefore(", ")) {
        open(OpenArtist(++lastKey, name, of = track))
    }

    suspend fun creditsOf(track: Track): SongCredits? =
        credits[track.id] ?: core.songCredits(track.id).getOrNull()?.also {
            if (credits.size >= MAX_CREDITS) credits.clear()
            credits[track.id] = it
        }

    private suspend fun loadArtist(page: OpenArtist) {
        change<OpenArtist>(page.key) { it.copy(error = null) }
        val id = page.id ?: page.of?.let { song ->
            val artists = creditsOf(song)?.artists.orEmpty().filter { it.id != null }
            (artists.firstOrNull { it.name.equals(page.name, ignoreCase = true) } ?: artists.firstOrNull())?.id
        }
        val detail = id?.let { core.artist(it).getOrNull() }
        change<OpenArtist>(page.key) { it.copy(id = id, detail = detail, name = detail?.name ?: it.name, error = strings().people.noArtist.takeIf { detail == null }) }
    }

    /** What an artist's shuffle and radio buttons play is put together by YouTube, which takes a moment. */
    fun startMix(artist: OpenArtist, mix: Mix, play: (List<Track>) -> Unit, failed: () -> Unit) {
        change<OpenArtist>(artist.key) { it.copy(isStarting = true) }
        work.launch {
            val songs = core.mix(mix).getOrDefault(emptyList())
            change<OpenArtist>(artist.key) { it.copy(isStarting = false) }
            if (songs.isEmpty()) failed() else play(songs)
        }
    }

    // ---- the rest of a shelf

    fun openShelf(title: String, whole: WholeShelf, cover: String = "") {
        if (whole.isPlaylist) openCollection(whole.id.removePrefix("VL"), CollectionKind.YT_PLAYLIST, title, cover) else open(OpenShelf(++lastKey, title, whole))
    }

    private suspend fun loadShelf(page: OpenShelf) {
        change<OpenShelf>(page.key) { it.copy(error = null) }
        val items = core.moodItems(Mood(page.title, null, page.whole.id, page.whole.params)).getOrNull()
        change<OpenShelf>(page.key) { it.copy(items = items, error = strings().collectionLoadError.takeIf { items == null }) }
    }
}
