package app.natki.mobile.core.db

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import app.natki.mobile.core.Track
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import org.json.JSONArray
import org.json.JSONObject

/** What betas up to 0.6 kept in Library.json, in the desktop app's format. Later ones use the database. */
internal class OldLibrary(
    val liked: List<Pair<Track, Long>>,
    val playlists: List<Playlist>,
    val plays: List<Play>,
    val searches: List<String>,
) {
    class Playlist(val id: String, val name: String, val pinned: Boolean, val createdAt: Long, val songs: List<Track>)
    class Play(val track: Track, val at: Long, val listenedMs: Long)

    companion object {
        fun parse(text: String): OldLibrary {
            val root = JSONObject(text)
            val songs = root.optJSONObject("songs") ?: JSONObject()
            val tracks = songs.keys().asSequence().mapNotNull { id -> songs.optJSONObject(id)?.toTrack(id) }.associateBy { it.id }
            return OldLibrary(
                liked = tracks.values.mapNotNull { track ->
                    val at = songs.getJSONObject(track.id).optLong("likedAt")
                    if (at > 0) track to at else null
                },
                playlists = root.objects("playlists").mapNotNull { p ->
                    val id = p.optString("id").ifEmpty { return@mapNotNull null }
                    val ids = p.optJSONArray("songIds") ?: JSONArray()
                    Playlist(
                        id = id,
                        name = p.optString("name").ifBlank { "Playlist" },
                        pinned = p.optBoolean("isPinned"),
                        createdAt = p.optLong("createdAt"),
                        songs = (0 until ids.length()).mapNotNull { tracks[ids.optString(it)] }.distinctBy { it.id },
                    )
                },
                plays = root.objects("events").mapNotNull { e ->
                    tracks[e.optString("songId")]?.let { Play(it, e.optLong("playedAt"), e.optLong("playTime")) }
                },
                searches = root.optJSONObject("settings")?.optJSONArray("recentSearches")
                    ?.let { list -> (0 until list.length()).map { list.optString(it) }.filter { it.isNotBlank() } }
                    .orEmpty(),
            )
        }

        private fun JSONObject.objects(name: String): List<JSONObject> =
            optJSONArray(name)?.let { list -> (0 until list.length()).mapNotNull { list.optJSONObject(it) } }.orEmpty()

        private fun JSONObject.toTrack(id: String): Track? {
            val item = optJSONObject("item") ?: return null
            return Track(
                id = id,
                title = item.optString("title").ifEmpty { return null },
                artist = item.objects("artists").joinToString(", ") { it.optString("name") },
                album = item.optJSONObject("album")?.optString("name").orEmpty(),
                durationSecs = item.optLong("duration").takeIf { it > 0 },
                thumbnail = if (item.isNull("thumbnail")) "" else item.optString("thumbnail"),
                explicit = item.optBoolean("explicit"),
            )
        }
    }
}

/** Runs once, while the database is created or upgraded. The old file stays where it is. */
internal fun importOldLibrary(context: Context, db: SQLiteDatabase) {
    val file = context.filesDir.resolve("Library.json")
    if (!file.exists()) return
    val old = runCatching { OldLibrary.parse(file.readText()) }.getOrElse {
        NatkiLog.error(LogCategory.APP, "The library of an earlier beta can't be read", it.toString())
        return
    }
    fun insert(table: String, values: ContentValues) {
        db.insertWithOnConflict(table, null, values, SQLiteDatabase.CONFLICT_IGNORE)
    }
    old.liked.forEach { (track, at) -> insert("liked_songs", track.toValues("id").apply { put("liked_at", at) }) }
    old.playlists.forEach { playlist ->
        insert(
            "playlists",
            ContentValues().apply {
                put("id", playlist.id)
                put("name", playlist.name)
                put("pinned", if (playlist.pinned) 1 else 0)
                put("created_at", playlist.createdAt)
            },
        )
        playlist.songs.forEachIndexed { position, track ->
            insert(
                "playlist_songs",
                track.toValues("song_id").apply {
                    put("playlist_id", playlist.id)
                    put("position", position)
                },
            )
        }
    }
    old.plays.forEach { play ->
        insert(
            "play_events",
            play.track.toValues("song_id").apply {
                put("played_at", play.at)
                put("listened_ms", play.listenedMs)
            },
        )
    }
    old.searches.forEachIndexed { age, query ->
        insert(
            "recent_searches",
            ContentValues().apply {
                put("query", query)
                put("searched_at", file.lastModified() - age)
            },
        )
    }
    NatkiLog.info(
        LogCategory.APP,
        "Took over an earlier beta's library",
        "${old.liked.size} liked, ${old.playlists.size} playlists, ${old.plays.size} plays",
    )
}

private fun Track.toValues(idColumn: String) = ContentValues().apply {
    put(idColumn, id)
    put("title", title)
    put("artist", artist)
    put("album", album)
    put("duration_secs", durationSecs)
    put("thumbnail", thumbnail)
    put("explicit", if (explicit) 1 else 0)
}
