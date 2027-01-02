package app.natki.mobile.core.db

import android.content.ContentValues
import android.database.Cursor
import android.database.SQLException
import android.database.sqlite.SQLiteDatabase
import app.natki.mobile.core.Track

/** The columns every table that keeps songs shares, in the order [readSong] expects after the id. */
internal const val SONG_COLUMNS = "title, artist, album, duration_secs, thumbnail, explicit"

internal fun ContentValues.putSong(track: Track, idColumn: String = "song_id") {
    put(idColumn, track.id)
    put("title", track.title)
    put("artist", track.artist)
    put("album", track.album)
    put("duration_secs", track.durationSecs)
    put("thumbnail", track.thumbnail)
    put("explicit", if (track.explicit) 1 else 0)
}

internal fun Cursor.readSong(startCol: Int = 0): Track = Track(
    id = getString(startCol),
    title = getString(startCol + 1),
    artist = getString(startCol + 2),
    album = getString(startCol + 3),
    durationSecs = if (isNull(startCol + 4)) null else getLong(startCol + 4),
    thumbnail = getString(startCol + 5),
    explicit = getInt(startCol + 6) != 0,
)

internal inline fun SQLiteDatabase.transaction(block: (SQLiteDatabase) -> Unit) {
    beginTransaction()
    var failure: Throwable? = null
    try {
        block(this)
        setTransactionSuccessful()
    } catch (e: Throwable) {
        failure = e
        throw e
    } finally {
        try {
            endTransaction()
        } catch (e: SQLException) {
            // Without any room left SQLite has rolled back by itself, and that there is nothing to end would hide why
            failure?.addSuppressed(e) ?: throw e
        }
    }
}

internal inline fun SQLiteDatabase.each(query: String, vararg args: String, row: (Cursor) -> Unit) =
    rawQuery(query, args).use { while (it.moveToNext()) row(it) }
