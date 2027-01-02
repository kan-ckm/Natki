package app.natki.mobile.core

import kotlinx.coroutines.flow.StateFlow

data class FollowedArtist(val id: String, val name: String, val photo: String = "", val followedAtMs: Long = 0L)

/** What someone would rather call a song or hear in its place. Null is as YouTube has it. */
data class SongEdit(
    val title: String? = null,
    val artist: String? = null,
    val cover: String? = null,
    /** The video that plays instead, when the song's own is the wrong one or gone. */
    val playId: String? = null,
) {
    val isEmpty get() = title == null && artist == null && cover == null && playId == null
}

/** How one song is played, whatever the others are. The same limits as SongTuning in core/src/library. */
data class SongTuning(val speed: Float = 1f, val semitones: Float = 0f, /** In place of what the Audio Lab does to all the others. */ val sound: SoundPrefs? = null) {
    val isUsualTempo get() = kotlin.math.abs(speed - 1f) < 0.001f && kotlin.math.abs(semitones) < 0.01f
    val isPlain get() = isUsualTempo && sound == null

    fun clamped() = copy(speed = speed.coerceIn(0.5f, 2f), semitones = semitones.coerceIn(-12f, 12f))
}

/** Songs and artists that are not to be suggested any more. What someone plays on their own plays as ever. */
data class Unwanted(
    /** Newest first. */
    val songs: List<Track> = emptyList(),
    val artists: List<String> = emptyList(),
) {
    private val songIds = songs.mapTo(HashSet()) { it.id }
    private val names = artists.mapTo(HashSet(), ::artistKey)

    val isEmpty get() = songs.isEmpty() && artists.isEmpty()

    fun hasSong(id: String) = id in songIds

    fun hasArtist(name: String) = artistKey(name) in names

    fun has(track: Track): Boolean = hasSong(track.id) || (names.isNotEmpty() && track.artistNames().any(::hasArtist))
}

/** Everything about music that is this listener's own opinion. */
data class Personal(
    val followed: List<FollowedArtist> = emptyList(),
    val edits: Map<String, SongEdit> = emptyMap(),
    val tunings: Map<String, SongTuning> = emptyMap(),
    val unwanted: Unwanted = Unwanted(),
) {
    /** As the listener wants to see it. What is kept and sent anywhere stays as YouTube has it. */
    fun shown(track: Track): Track {
        val edit = edits[track.id] ?: return track
        return track.copy(title = edit.title ?: track.title, artist = edit.artist ?: track.artist, thumbnail = edit.cover ?: track.thumbnail)
    }

    fun playId(songId: String): String = edits[songId]?.playId ?: songId

    fun tuning(songId: String): SongTuning = tunings[songId] ?: SongTuning()

    fun isFollowing(artistId: String?) = artistId != null && followed.any { it.id == artistId }
}

/** Songs carry their artists' names in one line. */
fun Track.artistNames(): List<String> = artist.split(", ").map { it.trim() }.filter { it.isNotEmpty() }

/** What of [songs] the artist called [name] is on, each song once. */
fun songsBy(name: String, songs: List<Track>): List<Track> {
    val key = artistKey(name)
    return songs.filter { song -> song.artistNames().any { artistKey(it) == key } }.distinctBy { it.id }
}

internal fun artistKey(name: String) = name.trim().lowercase()

interface PersonalStore {
    val state: StateFlow<Personal>

    /** What is there once everything has been read. */
    suspend fun now(): Personal
    suspend fun follow(artist: FollowedArtist)
    suspend fun unfollow(artistId: String)

    /** An empty edit takes back what was changed. */
    suspend fun edit(songId: String, edit: SongEdit)
    suspend fun tune(songId: String, tuning: SongTuning)
    suspend fun setUnwanted(track: Track, isUnwanted: Boolean)
    suspend fun setBlocked(artist: String, isBlocked: Boolean)
}
