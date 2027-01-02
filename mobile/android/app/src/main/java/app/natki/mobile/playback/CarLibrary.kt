package app.natki.mobile.playback

import androidx.annotation.OptIn
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.MediaSession.ControllerInfo
import app.natki.mobile.NatkiApplication
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.LibrarySearch
import app.natki.mobile.core.SearchScope
import app.natki.mobile.core.Track
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.core.phone.PHONE_ALL
import app.natki.mobile.i18n.NatkiStrings
import app.natki.mobile.i18n.stringsFor

/** The library as a car shows it: a few places, what is in them, and what someone asks for by voice. */
@OptIn(UnstableApi::class)
class CarLibrary(private val app: NatkiApplication) {
    private val core get() = app.core
    private val words: NatkiStrings get() = stringsFor(app.prefsStore.load().language)

    val root: MediaItem = MediaItem.Builder().setMediaId(ROOT).setMediaMetadata(MediaMetadata.Builder().setIsBrowsable(true).setIsPlayable(false).build()).build()

    /** Null for a place there isn't. */
    suspend fun children(id: String): List<MediaItem>? = when (id) {
        ROOT -> words.run {
            // A car shows four of them at most
            listOf(
                place(RECENT, filterHistory, MediaMetadata.MEDIA_TYPE_FOLDER_MIXED),
                place(LIKED, filterLiked, MediaMetadata.MEDIA_TYPE_PLAYLIST),
                place(PLAYLISTS, filterPlaylists, MediaMetadata.MEDIA_TYPE_FOLDER_PLAYLISTS),
                place(DOWNLOADS, downloads.tab, MediaMetadata.MEDIA_TYPE_PLAYLIST),
            )
        }
        PLAYLISTS -> buildList {
            app.phoneMusic.lookIfNew()
            val files = app.phoneMusic.library.value.newest
            if (files.isNotEmpty()) add(place(PHONE_ALL, words.phone.title, MediaMetadata.MEDIA_TYPE_PLAYLIST, words.songsCount(files.size), files.first().track.thumbnail))
            core.playlists().forEach { add(place(LIST + it.id, it.name, MediaMetadata.MEDIA_TYPE_PLAYLIST, words.songsCount(it.songCount), it.songs.firstOrNull()?.thumbnail.orEmpty())) }
        }
        else -> songsOf(id)?.take(MOST)?.map { song(id, it) }
    }

    suspend fun item(id: String): MediaItem? {
        val (place, songId) = split(id) ?: return if (id == ROOT) root else (children(ROOT).orEmpty() + children(PLAYLISTS).orEmpty()).firstOrNull { it.mediaId == id }
        return songsOf(place)?.firstOrNull { it.id == songId }?.let { song(place, it) }
    }

    suspend fun find(query: String): List<MediaItem> = search(query).map { song(SEARCH + query, it) }

    /** Starts what was touched and what comes after it, or what was asked for. False when there is nothing like it. */
    suspend fun play(item: MediaItem, playback: PlaybackController): Boolean {
        val asked = item.requestMetadata.searchQuery
        val (place, songId) = if (asked != null) (SEARCH + asked) to null else split(item.mediaId) ?: (item.mediaId to null)
        // "Play some music"
        if (place == SEARCH) return playback.resume()
        val songs = songsOf(place)?.takeIf { it.isNotEmpty() } ?: return false
        playback.playFromQueue(songs, songs.indexOfFirst { it.id == songId }.coerceAtLeast(0), source = place.removePrefix(LIST))
        return true
    }

    private suspend fun songsOf(place: String): List<Track>? = when {
        place == RECENT -> core.recentSongs(RECENTLY)
        place == LIKED -> core.likedSongs()
        place == DOWNLOADS -> {
            app.offline.awaitLoaded()
            app.offline.songs.value.filter { it.status == OfflineStatus.READY }.map { it.track }
        }
        place == PHONE_ALL -> {
            app.phoneMusic.lookIfNew()
            app.phoneMusic.library.value.newest.map { it.track }
        }
        place.startsWith(LIST) -> core.playlists().firstOrNull { it.id == place.removePrefix(LIST) }?.songs
        place.startsWith(SEARCH) -> search(place.removePrefix(SEARCH))
        else -> null
    }

    /** From YouTube, and from what is here when there is no connection. */
    private suspend fun search(query: String): List<Track> {
        val online = core.search(query, SearchScope.SONGS).getOrNull()?.items.orEmpty().filterIsInstance<HomeItem.Song>().map { it.track }
        return online.ifEmpty { LibrarySearch(core.playlists(), core.likedSongs() + app.phoneMusic.library.value.songs.map { it.track }).find(query).songs }
    }

    private suspend fun song(place: String, given: Track): MediaItem {
        val track = app.personal.now().shown(given)
        val about = MediaMetadata.Builder()
            .setTitle(track.title)
            .setArtist(track.artist)
            .setSubtitle(track.artist)
            .setArtworkUri(CoverProvider.offer(app, track.thumbnail))
            .setIsBrowsable(false)
            .setIsPlayable(true)
            .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
        return MediaItem.Builder().setMediaId("$place$SONG${track.id}").setMediaMetadata(about.build()).build()
    }

    private fun place(id: String, name: String, type: Int, detail: String? = null, cover: String = ""): MediaItem {
        val about = MediaMetadata.Builder().setTitle(name).setDisplayTitle(name).setSubtitle(detail).setArtworkUri(CoverProvider.offer(app, cover)).setIsBrowsable(true).setIsPlayable(false).setMediaType(type)
        return MediaItem.Builder().setMediaId(id).setMediaMetadata(about.build()).build()
    }

    private fun split(id: String): Pair<String, String>? = if (SONG in id) id.substringBeforeLast(SONG) to id.substringAfterLast(SONG) else null

    companion object {
        private const val ROOT = "natki"
        private const val RECENT = "recent"
        private const val LIKED = "liked"
        private const val PLAYLISTS = "playlists"
        private const val DOWNLOADS = "downloads"
        private const val LIST = "list:"
        private const val SEARCH = "search:"
        private const val SONG = "|song|"
        private const val RECENTLY = 50
        private const val MOST = 500

        /** What changes while someone looks at it. */
        val changing = listOf(RECENT, LIKED, PLAYLISTS, DOWNLOADS)

        private val CARS = setOf("com.google.android.projection.gearhead", "com.google.android.googlequicksearchbox", "com.google.android.carassistant", "com.android.bluetooth", "com.google.android.bluetooth")

        /** Any app may ask for the session, but what someone listens to is only for the car, the assistant and the system. */
        fun isFor(controller: ControllerInfo, app: NatkiApplication): Boolean =
            controller.packageName == app.packageName || controller.packageName in CARS || controller.isTrusted
    }
}
