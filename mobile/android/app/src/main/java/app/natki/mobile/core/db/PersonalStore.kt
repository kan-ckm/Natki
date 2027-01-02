package app.natki.mobile.core.db

import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.sqlite.SQLiteDatabase
import app.natki.mobile.core.FollowedArtist
import app.natki.mobile.core.Personal
import app.natki.mobile.core.PersonalStore
import app.natki.mobile.core.SongEdit
import app.natki.mobile.core.SongTuning
import app.natki.mobile.core.Track
import app.natki.mobile.core.Unwanted
import app.natki.mobile.core.artistKey
import app.natki.mobile.core.soundOfText
import app.natki.mobile.core.toText
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.withContext

/** DB version 12. All four are small, so they are held whole and every screen follows the one [state]. */
internal fun createPersonalTables(db: SQLiteDatabase) {
    db.execSQL("CREATE TABLE followed_artists (id TEXT PRIMARY KEY, name TEXT NOT NULL, photo TEXT NOT NULL DEFAULT '', followed_at INTEGER NOT NULL)")
    db.execSQL("CREATE TABLE song_edits (song_id TEXT PRIMARY KEY, title TEXT, artist TEXT, cover TEXT, play_id TEXT)")
    db.execSQL("CREATE TABLE song_tunings (song_id TEXT PRIMARY KEY, speed REAL NOT NULL, semitones REAL NOT NULL)")
    db.execSQL(
        """
        CREATE TABLE unwanted_songs (
            song_id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            artist TEXT NOT NULL,
            album TEXT NOT NULL DEFAULT '',
            duration_secs INTEGER,
            thumbnail TEXT NOT NULL DEFAULT '',
            explicit INTEGER NOT NULL DEFAULT 0,
            at INTEGER NOT NULL
        )
        """.trimIndent(),
    )
    db.execSQL("CREATE TABLE blocked_artists (name_key TEXT PRIMARY KEY, name TEXT NOT NULL, at INTEGER NOT NULL)")
}

/** DB version 14, the Audio Lab for one song. 13 never left the workshop. */
internal fun addSongSounds(db: SQLiteDatabase) = db.execSQL("ALTER TABLE song_tunings ADD COLUMN sound TEXT")

class SqlitePersonalStore(context: Context, scope: CoroutineScope) : PersonalStore {
    private val helper = NatkiDatabaseHelper.get(context)
    private val _state = MutableStateFlow(Personal())
    override val state = _state.asStateFlow()
    /** Already heard, not written yet. */
    private val tuned = ConcurrentHashMap<String, SongTuning>()
    private val loaded = scope.async(Dispatchers.IO) { _state.value = read(helper.readableDatabase) }

    override suspend fun now(): Personal {
        loaded.await()
        return _state.value
    }

    private suspend fun write(block: (SQLiteDatabase) -> Unit) = withContext(Dispatchers.IO) {
        loaded.await()
        synchronized(helper) {
            helper.writableDatabase.transaction(block)
            val fresh = read(helper.readableDatabase)
            _state.value = fresh.copy(tunings = fresh.tunings + tuned)
        }
    }

    override suspend fun follow(artist: FollowedArtist) = write { db ->
        val row = ContentValues().apply {
            put("name", artist.name)
            put("photo", artist.photo)
        }
        // Someone followed already keeps their place, only the name and the photo may be newer
        if (db.update("followed_artists", row, "id = ?", arrayOf(artist.id)) == 0) {
            row.put("id", artist.id)
            row.put("followed_at", System.currentTimeMillis())
            db.insertOrThrow("followed_artists", null, row)
        }
    }

    override suspend fun unfollow(artistId: String) = write { it.delete("followed_artists", "id = ?", arrayOf(artistId)) }

    override suspend fun edit(songId: String, edit: SongEdit) = write { db ->
        if (edit.isEmpty) {
            db.delete("song_edits", "song_id = ?", arrayOf(songId))
        } else {
            db.replaceOrThrow(
                "song_edits",
                null,
                ContentValues().apply {
                    put("song_id", songId)
                    put("title", edit.title)
                    put("artist", edit.artist)
                    put("cover", edit.cover)
                    put("play_id", edit.playId)
                },
            )
        }
    }

    override suspend fun tune(songId: String, tuning: SongTuning) {
        loaded.await()
        // A finger on a slider gets here with every frame: it is heard at once, and only the last of those waiting is written
        tuned[songId] = tuning.clamped()
        _state.update { it.copy(tunings = it.tunings + (songId to tuning.clamped())) }
        withContext(Dispatchers.IO) { if (tuned.containsKey(songId)) write { db -> tuned.remove(songId)?.let { writeTuning(db, songId, it) } } }
    }

    private fun writeTuning(db: SQLiteDatabase, songId: String, kept: SongTuning) {
        if (kept.isPlain) {
            db.delete("song_tunings", "song_id = ?", arrayOf(songId))
        } else {
            db.replaceOrThrow(
                "song_tunings",
                null,
                ContentValues().apply {
                    put("song_id", songId)
                    put("speed", kept.speed)
                    put("semitones", kept.semitones)
                    put("sound", kept.sound?.toText())
                },
            )
        }
    }

    override suspend fun setUnwanted(track: Track, isUnwanted: Boolean) = write { db ->
        if (isUnwanted) {
            db.replaceOrThrow(
                "unwanted_songs",
                null,
                ContentValues().apply {
                    putSong(track)
                    put("at", System.currentTimeMillis())
                },
            )
        } else {
            db.delete("unwanted_songs", "song_id = ?", arrayOf(track.id))
        }
    }

    override suspend fun setBlocked(artist: String, isBlocked: Boolean) = write { db ->
        if (isBlocked) {
            db.replaceOrThrow(
                "blocked_artists",
                null,
                ContentValues().apply {
                    put("name_key", artistKey(artist))
                    put("name", artist.trim())
                    put("at", System.currentTimeMillis())
                },
            )
        } else {
            db.delete("blocked_artists", "name_key = ?", arrayOf(artistKey(artist)))
        }
    }

    private fun read(db: SQLiteDatabase): Personal {
        val followed = mutableListOf<FollowedArtist>()
        db.each("SELECT id, name, photo, followed_at FROM followed_artists ORDER BY followed_at DESC") {
            followed += FollowedArtist(it.getString(0), it.getString(1), it.getString(2), it.getLong(3))
        }
        val edits = HashMap<String, SongEdit>()
        db.each("SELECT song_id, title, artist, cover, play_id FROM song_edits") {
            edits[it.getString(0)] = SongEdit(it.textOrNull(1), it.textOrNull(2), it.textOrNull(3), it.textOrNull(4))
        }
        val tunings = HashMap<String, SongTuning>()
        db.each("SELECT song_id, speed, semitones, sound FROM song_tunings") { tunings[it.getString(0)] = SongTuning(it.getFloat(1), it.getFloat(2), soundOfText(it.textOrNull(3))) }
        val songs = mutableListOf<Track>()
        db.each("SELECT song_id, $SONG_COLUMNS FROM unwanted_songs ORDER BY at DESC") { songs += it.readSong() }
        val artists = mutableListOf<String>()
        db.each("SELECT name FROM blocked_artists ORDER BY at DESC") { artists += it.getString(0) }
        return Personal(followed, edits, tunings, Unwanted(songs, artists))
    }
}

private fun Cursor.textOrNull(at: Int): String? = if (isNull(at)) null else getString(at)
