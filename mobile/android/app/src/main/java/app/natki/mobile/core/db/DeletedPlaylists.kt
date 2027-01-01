package app.natki.mobile.core.db

import android.content.ContentValues
import android.database.sqlite.SQLiteDatabase

// A deleted playlist stays where it is, songs and cover and all, with the time it went in deleted_at

private const val KEPT_MS = 30L * 24 * 3_600_000L

/** Whatever was deleted before this is gone for good. */
internal fun deletedTooLongAgo(): Long = System.currentTimeMillis() - KEPT_MS

/** Albums and playlists kept from YouTube can be found there again, so they just go. */
internal fun SQLiteDatabase.putAway(id: String) {
    dropDeleted("deleted_at < ?", deletedTooLongAgo().toString())
    val row = ContentValues().apply {
        put("deleted_at", System.currentTimeMillis())
        put("pinned", 0)
        put("position", -1)
    }
    if (update("playlists", row, "id = ? AND saved_kind IS NULL", arrayOf(id)) == 0) dropPlaylist(id)
}

/** For good, those among the deleted ones that [which] is true for. */
internal fun SQLiteDatabase.dropDeleted(which: String, value: String) {
    val ids = buildList { each("SELECT id FROM playlists WHERE deleted_at > 0 AND $which", value) { add(it.getString(0)) } }
    ids.forEach(::dropPlaylist)
}

internal fun SQLiteDatabase.bringBack(id: String) {
    update("playlists", ContentValues().apply { put("deleted_at", 0) }, "id = ?", arrayOf(id))
}
