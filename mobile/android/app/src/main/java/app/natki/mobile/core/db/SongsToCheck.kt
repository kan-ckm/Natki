package app.natki.mobile.core.db

import android.content.ContentValues
import android.database.sqlite.SQLiteDatabase
import app.natki.mobile.core.LinkedTrack
import app.natki.mobile.core.SongToCheck
import app.natki.mobile.core.Track
import app.natki.mobile.core.link.Deed

/** DB version 15: what imports weren't sure of, until someone has decided. [SONG_COLUMNS] are of what was found, with an empty id for nothing. */
internal fun createSongsToCheck(db: SQLiteDatabase) = db.execSQL(
    """
    CREATE TABLE songs_to_check (
        list_id TEXT NOT NULL,
        wanted_id TEXT NOT NULL,
        wanted_title TEXT NOT NULL,
        wanted_artist TEXT NOT NULL,
        wanted_album TEXT NOT NULL,
        wanted_ms INTEGER NOT NULL,
        isrc TEXT,
        at INTEGER NOT NULL,
        song_id TEXT NOT NULL,
        title TEXT NOT NULL,
        artist TEXT NOT NULL,
        album TEXT NOT NULL,
        duration_secs INTEGER,
        thumbnail TEXT NOT NULL,
        explicit INTEGER NOT NULL,
        PRIMARY KEY (list_id, wanted_id)
    )
    """.trimIndent(),
)

/** Those whose playlist was deleted have nowhere to go, and are back with it. */
internal fun SQLiteDatabase.songsToCheck(): List<SongToCheck> = buildList {
    each(
        "SELECT song_id, $SONG_COLUMNS, list_id, wanted_id, wanted_title, wanted_artist, wanted_album, wanted_ms, isrc FROM songs_to_check " +
            "WHERE list_id = '' OR list_id IN (SELECT id FROM playlists WHERE deleted_at = 0) ORDER BY at DESC, rowid",
    ) {
        val wanted = LinkedTrack(it.getString(8), it.getString(9), it.getString(10), it.getString(11), it.getLong(12), it.getString(13))
        add(SongToCheck(wanted, it.readSong().takeIf { found -> found.id.isNotEmpty() }, it.getString(7)))
    }
}

internal fun SQLiteDatabase.noteUnsure(listId: String, asked: List<LinkedTrack>, unsure: List<SongToCheck>) {
    asked.forEach { delete("songs_to_check", "list_id = ? AND wanted_id = ?", arrayOf(listId, it.id)) }
    val now = System.currentTimeMillis()
    unsure.forEach { (wanted, found) ->
        insertWithOnConflict(
            "songs_to_check",
            null,
            ContentValues().apply {
                put("list_id", listId)
                put("wanted_id", wanted.id)
                put("wanted_title", wanted.title)
                put("wanted_artist", wanted.artist)
                put("wanted_album", wanted.album)
                put("wanted_ms", wanted.durationMs)
                put("isrc", wanted.isrc)
                put("at", now)
                putSong(found ?: Track("", "", ""))
            },
            SQLiteDatabase.CONFLICT_REPLACE,
        )
    }
}

/** [song] stands where the one that was found stood. */
internal fun SQLiteDatabase.chooseMatch(check: SongToCheck, song: Track) {
    delete("songs_to_check", "list_id = ? AND wanted_id = ?", arrayOf(check.listId, check.wanted.id))
    val old = check.found?.id
    if (old == song.id) return
    if (check.listId.isEmpty()) chooseLiked(old, song) else chooseInPlaylist(check.listId, old, song)
}

private fun SQLiteDatabase.chooseLiked(old: String?, song: Track) {
    val at = old?.let { id -> rawQuery("SELECT liked_at FROM liked_songs WHERE id = ?", arrayOf(id)).use { if (it.moveToFirst()) it.getLong(0) else null } }
    if (old != null && delete("liked_songs", "id = ?", arrayOf(old)) > 0) noteDone(Deed.UNLIKED, songId = old)
    if (has("liked_songs", "id = ?", song.id)) return
    putLike(song, at ?: System.currentTimeMillis())
    noteDone(Deed.LIKED, songId = song.id)
}

private fun SQLiteDatabase.chooseInPlaylist(listId: String, old: String?, song: Track) {
    val isIn = has("playlist_songs", "playlist_id = ? AND song_id = ?", listId, song.id)
    val before = old != null && has("playlist_songs", "playlist_id = ? AND song_id = ?", listId, old)
    val row = ContentValues().apply { putSong(song) }
    when {
        isIn -> if (before) delete("playlist_songs", "playlist_id = ? AND song_id = ?", arrayOf(listId, old))
        before -> update("playlist_songs", row, "playlist_id = ? AND song_id = ?", arrayOf(listId, old))
        else -> {
            row.put("playlist_id", listId)
            row.put("position", rawQuery("SELECT COALESCE(MAX(position), -1) + 1 FROM playlist_songs WHERE playlist_id = ?", arrayOf(listId)).use { it.moveToFirst(); it.getInt(0) })
            insertOrThrow("playlist_songs", null, row)
        }
    }
    if (before) noteDone(Deed.TAKEN_OUT, listId, old!!)
    if (!isIn) noteDone(Deed.PUT_IN, listId, song.id)
}

private fun SQLiteDatabase.has(table: String, where: String, vararg args: String): Boolean =
    rawQuery("SELECT 1 FROM $table WHERE $where LIMIT 1", args).use { it.moveToFirst() }
