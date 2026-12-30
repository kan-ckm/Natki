package app.natki.mobile.core.db

import android.content.ContentValues
import android.database.sqlite.SQLiteDatabase
import app.natki.mobile.core.Track
import app.natki.mobile.playback.RepeatUiMode
import app.natki.mobile.playback.SavedQueue

/** Where listening stopped, so it can go on after the system closes the app. */
interface QueueStore {
    fun load(): SavedQueue?
    fun save(saved: SavedQueue)
    /** Everything but the songs, which are the slow part and rarely change. */
    fun savePlace(saved: SavedQueue)
}

class SqliteQueueStore(private val helper: NatkiDatabaseHelper) : QueueStore {
    override fun load(): SavedQueue? {
        val db = helper.readableDatabase
        val queue = songs(db, original = false)
        if (queue.isEmpty()) return null
        db.rawQuery("SELECT current_index, position_ms, shuffle, repeat_mode FROM queue_state", null).use { c ->
            if (!c.moveToFirst()) return null
            return SavedQueue(
                queue = queue,
                unshuffled = songs(db, original = true),
                currentIndex = c.getInt(0).coerceIn(queue.indices),
                positionMs = c.getLong(1),
                shuffle = c.getInt(2) != 0,
                repeatMode = RepeatUiMode.entries.firstOrNull { it.name == c.getString(3) } ?: RepeatUiMode.OFF,
            )
        }
    }

    private fun songs(db: SQLiteDatabase, original: Boolean): List<Track> {
        val out = mutableListOf<Track>()
        db.rawQuery(
            "SELECT song_id, $SONG_COLUMNS FROM queue_songs WHERE original = ? ORDER BY position",
            arrayOf(if (original) "1" else "0"),
        ).use { c -> while (c.moveToNext()) out += c.readSong() }
        return out
    }

    override fun save(saved: SavedQueue) {
        helper.writableDatabase.transaction { db ->
            db.delete("queue_songs", null, null)
            insert(db, saved.queue, original = false)
            insert(db, saved.unshuffled, original = true)
            writePlace(db, saved)
        }
    }

    private fun insert(db: SQLiteDatabase, songs: List<Track>, original: Boolean) {
        songs.forEachIndexed { index, track ->
            db.insertOrThrow(
                "queue_songs",
                null,
                ContentValues().apply {
                    put("original", if (original) 1 else 0)
                    put("position", index)
                    putSong(track)
                },
            )
        }
    }

    override fun savePlace(saved: SavedQueue) = writePlace(helper.writableDatabase, saved)

    private fun writePlace(db: SQLiteDatabase, saved: SavedQueue) {
        db.insertWithOnConflict(
            "queue_state",
            null,
            ContentValues().apply {
                put("id", 1)
                put("current_index", saved.currentIndex)
                put("position_ms", saved.positionMs)
                put("shuffle", if (saved.shuffle) 1 else 0)
                put("repeat_mode", saved.repeatMode.name)
            },
            SQLiteDatabase.CONFLICT_REPLACE,
        )
    }
}
