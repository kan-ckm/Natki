package app.natki.mobile.core

import app.natki.mobile.core.offline.PlayRecord
import app.natki.mobile.core.phone.PhoneLibrary
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.StateFlow

enum class IpFamilyMode {
    AUTO,
    V4,
    V6,
}

enum class SearchScope {
    SONGS,
    PLAYLISTS,
    ALBUMS,
    ARTISTS,
}

enum class CollectionKind {
    USER_PLAYLIST,
    LIKED_SONGS,
    YT_PLAYLIST,
    YT_ALBUM,
    /** An album, an artist or a folder of the files on the phone. */
    PHONE,
}

enum class StreamErrorKindUi {
    BOT_CHECK,
    RATE_LIMITED,
    AUTH_EXPIRED,
    PREMIUM_OR_AGE_RESTRICTED,
    GEO_OR_UNAVAILABLE,
    CDN_FORBIDDEN,
    NETWORK,
    FILE_GONE,
    FILE_LOCKED,
    OTHER,
}

data class StreamErrorInfo(
    val kind: StreamErrorKindUi,
    val message: String,
    val cooldownSecs: Long? = null,
    val bothIpBlocked: Boolean = false,
)

data class CoverPalette(
    val accentRgb: Int,
    val accentInkRgb: Int,
    val surfaceTintRgb: Int,
    val luminance: Float,
)

data class Track(
    val id: String,
    val title: String,
    val artist: String,
    val album: String = "",
    val durationSecs: Long? = null,
    val thumbnail: String = "",
    val explicit: Boolean = false,
)

sealed class HomeItem {
    abstract val key: String
    abstract val picture: String

    data class Song(val track: Track) : HomeItem() {
        override val key: String get() = "song-${track.id}"
        override val picture: String get() = track.thumbnail
    }

    data class Collection(
        val id: String,
        val title: String,
        val subtitle: String,
        val thumbnail: String,
        val kind: CollectionKind,
    ) : HomeItem() {
        override val key: String get() = "col-${kind.name}-$id"
        override val picture: String get() = thumbnail
    }

    data class Artist(val id: String, val name: String, val detail: String, val photo: String) : HomeItem() {
        override val key: String get() = "artist-$id"
        override val picture: String get() = photo
    }
}

/** Why a shelf is on Home, for the ones grown from what someone plays. */
enum class ShelfReason { BECAUSE_YOU_LIKE, MORE_LIKE, YOUR_GENRE, NEW_GENRE, NEW_FROM_ARTISTS }

data class HomeSection(
    val id: String,
    /** With a [reason] only the song, the artist or the genre it is about. */
    val title: String,
    val items: List<HomeItem>,
    val reason: ShelfReason? = null,
)

/** Home as it was the last time. [yoursAgeMs] is null when there are no shelves of one's own yet. */
data class KeptHome(val yours: List<HomeSection> = emptyList(), val yoursAgeMs: Long? = null, val youtube: List<HomeSection> = emptyList())

/** Some of what was found; [more] asks for what comes after it. */
data class FoundItems(val items: List<HomeItem>, val more: String? = null)

/** What YouTube offers while someone is still typing. */
data class SearchHints(val queries: List<String>, val items: List<HomeItem>)

/** A mood or a genre. [color] is its own one from YouTube. */
data class Mood(val title: String, val color: Int?, val browseId: String, val params: String?)

data class MoodGroup(val title: String, val moods: List<Mood>)

data class CollectionDetail(
    val id: String,
    val title: String,
    val subtitle: String,
    val thumbnail: String,
    val kind: CollectionKind,
    val songs: List<Track>,
    val isPinned: Boolean = false,
    /** The picture given to a playlist of one's own, empty when it goes by its songs. */
    val cover: String = "",
    /** Asks for the songs after these; null once every song is here. */
    val more: String? = null,
    /** Who made an album. */
    val artists: List<Credit> = emptyList(),
)

data class MoreSongs(val songs: List<Track>, val more: String?)

/** A song as another service describes it, before it is found on YouTube. */
data class LinkedTrack(
    val id: String,
    val title: String,
    val artist: String,
    val album: String = "",
    val durationMs: Long = 0L,
    val isrc: String? = null,
)

/** A song that an import found no sure match for, and what it took in its place. */
data class SongToCheck(
    val wanted: LinkedTrack,
    /** Null when nothing was found. */
    val found: Track? = null,
    /** The playlist it was for, empty for the liked songs. */
    val listId: String = "",
) {
    val key: String get() = "$listId/${wanted.id}"
}

data class LinkedList(
    /** The same for every spelling of one link, so importing it again fills the same playlist. */
    val key: String,
    val title: String,
    val tracks: List<LinkedTrack>,
    val oneSong: Boolean = false,
    val cutShort: Boolean = false,
)

sealed interface MatchStep {
    data class Found(val song: Track, val sure: Boolean) : MatchStep
    data class Missing(val track: LinkedTrack) : MatchStep
    data class Waiting(val secs: Long) : MatchStep
    /** Always last; not [complete] when YouTube kept refusing and the rest was left. */
    data class Finished(val complete: Boolean) : MatchStep
}

data class ResolvedStream(
    val url: String,
    val codec: String,
    val formatLabel: String,
    val isHls: Boolean,
    val approxDurationSecs: Double?,
    val headers: Map<String, String>,
    /** How much louder than the rest the song is, when YouTube says so. */
    val loudnessDb: Double? = null,
    /** Set for downloaded progressive songs, whose signed URL differs from the key they are stored under. */
    val cacheKey: String? = null,
    /** The song's own video is gone and this is another upload of it, found just now. */
    val isStandIn: Boolean = false,
)

/** What moves in the cover's place: a song's music video without its sound, or with [loops] a short clip that only belongs to its cover. */
data class SongVideo(
    val id: String,
    val url: String,
    val isHls: Boolean,
    val width: Int,
    val height: Int,
    val headers: Map<String, String>,
    val loops: Boolean = false,
)

/** When the letters [from] until [to] of a line are sung. */
data class LyricWordUi(val startMs: Long, val endMs: Long, val from: Int, val to: Int)

data class LyricLineUi(
    val timeMs: Long,
    val text: String,
    /** Empty unless the source timed every word. */
    val words: List<LyricWordUi> = emptyList(),
    val endMs: Long? = null,
    /** The voices behind this line, sung over it or right after. */
    val backing: LyricLineUi? = null,
    /** The line in Latin letters, when it is written in others. */
    val reading: String? = null,
)

data class LyricsData(
    val providerName: String,
    val isSynced: Boolean,
    val lines: List<LyricLineUi>,
    val isCustom: Boolean = false,
    val offsetMs: Long = 0L,
    /** Kept by a version that stored less of them, so the source may have more. */
    val isOutdated: Boolean = false,
    /** [LyricSources.stamp] of the choice they were found with, for the ones kept with a download. */
    val sourcesStamp: String = "",
)

/** An album or a playlist of someone else, kept in the library with the songs it had when it was last open. */
data class SavedCollection(val kind: CollectionKind, val artist: String, val cover: String)

data class UserPlaylist(
    val id: String,
    val name: String,
    val songCount: Int,
    val songs: List<Track>,
    val isPinned: Boolean = false,
    val createdAtMs: Long = 0L,
    val playedAtMs: Long = 0L,
    /** Null for a playlist of one's own. */
    val saved: SavedCollection? = null,
    /** Its place in the order made by hand, below zero until it was given one. */
    val position: Int = -1,
    /** The picture it was given on the computer, a file on this phone. Empty when it goes by its songs. */
    val cover: String = "",
) {
    val isAlbum get() = saved?.kind == CollectionKind.YT_ALBUM

    /** One picture that stands for it, where there is only room for one. */
    val thumbnail get() = cover.ifEmpty { songs.firstOrNull()?.thumbnail.orEmpty() }

    /** The page of a playlist of one's own. */
    fun toDetail() = CollectionDetail(id, name, "", thumbnail, CollectionKind.USER_PLAYLIST, songs, isPinned, cover)
}

interface NatkiCoreClient {
    suspend fun appVersion(): String
    suspend fun coreVersion(): String
    suspend fun setIpFamily(mode: IpFamilyMode): Result<Unit>
    suspend fun currentIpFamily(): String
    suspend fun resetYouTubeSession()
    suspend fun classifyStreamError(rawError: String): StreamErrorInfo
    suspend fun extractCoverPalette(url: String): CoverPalette?
    suspend fun homeFeed(): Result<List<HomeSection>>
    suspend fun keptHome(): KeptHome
    /** Shelves grown from what is played here. It takes some thirty questions to YouTube. */
    suspend fun homeForYou(): Result<List<HomeSection>>
    suspend fun search(query: String, scope: SearchScope): Result<FoundItems>
    suspend fun searchMore(token: String): Result<FoundItems>
    suspend fun searchHints(typed: String): Result<SearchHints>
    suspend fun moods(): Result<List<MoodGroup>>
    suspend fun moodItems(mood: Mood): Result<List<HomeItem>>
    suspend fun savedMoodCover(mood: Mood): String?
    suspend fun saveMoodCover(mood: Mood, url: String)
    suspend fun fetchCollection(id: String, kind: CollectionKind): Result<CollectionDetail>
    suspend fun moreSongs(token: String): Result<MoreSongs>
    /** A Spotify or Apple Music link; YouTube's own are answered by [search]. */
    fun isOtherServiceLink(text: String): Boolean
    suspend fun openLink(url: String): Result<LinkedList>
    /** One [MatchStep.Found] or [MatchStep.Missing] per track, in order. */
    fun findLinkedSongs(tracks: List<LinkedTrack>): Flow<MatchStep>
    /** The music files on this phone. */
    val onPhone: StateFlow<PhoneLibrary>
    suspend fun lookOnPhone()
    /** What [track] may be on YouTube, the likeliest first. */
    suspend fun candidates(track: LinkedTrack): Result<List<Track>>
    suspend fun songsToCheck(): List<SongToCheck>
    /** What came out of looking for [asked] in an import: [unsure] are left for someone to decide, about the others nothing is open any more. */
    suspend fun noteUnsure(listId: String, asked: List<LinkedTrack>, unsure: List<SongToCheck>)
    /** [song] takes the place of what was found, and is what the next import takes too. */
    suspend fun chooseMatch(check: SongToCheck, song: Track)
    suspend fun forgetSongsToCheck()
    /** The one this [key] was imported to before, or else [alike], or a new one. */
    suspend fun importedPlaylist(key: String, name: String, alike: String? = null): UserPlaylist
    /** From the phone when it is there. A song that YouTube has taken down is looked for under another id, which is kept for the next time. */
    suspend fun resolveStream(track: Track, highQuality: Boolean): Result<ResolvedStream>
    /** Everything that could be this song, for someone to choose from. */
    suspend fun versions(track: Track): Result<List<Track>>
    /** After a link stopped working, so [resolveStream] finds a new one. */
    suspend fun forgetStream(videoId: String)
    /** Null when the song has no video of its own. [sharp] takes about twice the data. */
    suspend fun songVideo(track: Track, sharp: Boolean): Result<SongVideo?>
    suspend fun movingCover(track: Track, sharp: Boolean): Result<SongVideo?>
    suspend fun forgetVideo(videoId: String)
    /** Songs that go on from this one. */
    suspend fun radio(videoId: String): Result<List<Track>>
    suspend fun artist(id: String): Result<ArtistDetail>
    suspend fun mix(mix: Mix): Result<List<Track>>
    suspend fun songCredits(songId: String): Result<SongCredits>
    /** Says more with every source that answers, and ends once all of them have. */
    fun songInfo(track: Track): Flow<SongInfo>
    fun looksAiMade(title: String, by: String): Boolean
    suspend fun getLyrics(track: Track, preferredProvider: String? = null): Result<LyricsData?>
    /** Names the user can pick a source by, the user's own lyrics last. */
    fun lyricsSources(): List<String>
    /** Where lyrics are looked for from now on. */
    suspend fun setLyricsSources(sources: LyricSources)
    suspend fun importLyricsFromUrl(songId: String, url: String): Result<Unit>
    suspend fun saveCustomLyrics(songId: String, rawText: String)
    suspend fun updateLyricsOffset(songId: String, offsetMs: Long)
    suspend fun clearCustomLyrics(songId: String)
    suspend fun toggleLike(track: Track): Boolean
    /** Those that weren't liked yet, the first one on top, as if it was liked at [newestAtMs]. Returns their ids. */
    suspend fun likeSongs(tracks: List<Track>, newestAtMs: Long): List<String>
    suspend fun unlikeSongs(ids: List<String>)
    suspend fun isLiked(songId: String): Boolean
    /** Follows the heart of one song, wherever it is pressed. */
    fun likes(songId: String): Flow<Boolean>
    suspend fun likedSongs(): List<Track>
    suspend fun recordPlay(track: Track): Long
    suspend fun recordListen(track: Track, startedAtMs: Long, listenedMs: Long, reachedEnd: Boolean)
    /** Every play that lasted, newest first. */
    suspend fun listens(): List<PlayRecord>
    /** The latest plays with their time, newest first. */
    suspend fun history(limit: Int): List<PlayRecord>
    suspend fun recentSongs(limit: Int = 30): List<Track>
    suspend fun playlists(): List<UserPlaylist>
    suspend fun createPlaylist(name: String): UserPlaylist
    suspend fun renamePlaylist(playlistId: String, newName: String)
    suspend fun togglePinPlaylist(playlistId: String): Boolean
    suspend fun playlistPlayed(playlistId: String)
    suspend fun addSongToPlaylist(playlistId: String, track: Track): Boolean
    suspend fun addSongsToPlaylist(playlistId: String, tracks: List<Track>): Int
    suspend fun removeSongFromPlaylist(playlistId: String, songId: String)
    suspend fun moveSongInPlaylist(playlistId: String, fromIndex: Int, toIndex: Int)
    /** [everywhere] the one on the computer goes too. */
    suspend fun deletePlaylist(playlistId: String, everywhere: Boolean = false)
    /** Those that can still be had back, the last one that went first. */
    suspend fun deletedPlaylists(): List<UserPlaylist>
    suspend fun restorePlaylist(playlistId: String)
    /** Saves it, or brings what was saved up to date. */
    suspend fun saveCollection(detail: CollectionDetail)
    suspend fun arrangePlaylists(ids: List<String>)
    suspend fun recentSearches(limit: Int = 12): List<String>
    suspend fun recordSearch(query: String)
    suspend fun removeSearch(query: String)
    suspend fun clearSearches()
}
