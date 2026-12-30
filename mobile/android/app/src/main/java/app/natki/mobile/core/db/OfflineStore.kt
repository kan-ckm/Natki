package app.natki.mobile.core.db

import android.content.ContentValues
import android.database.sqlite.SQLiteDatabase
import app.natki.mobile.core.Track
import app.natki.mobile.core.offline.DownloadOrigin
import app.natki.mobile.core.offline.OfflineSong
import app.natki.mobile.core.offline.OfflineStatus

interface OfflineStore {
    fun all(): List<OfflineSong>
    fun upsert(songs: List<OfflineSong>)
    fun delete(songIds: Collection<String>)
}

class SqliteOfflineStore(private val helper: NatkiDatabaseHelper) : OfflineStore {
    override fun all(): List<OfflineSong> {
        val out = mutableListOf<OfflineSong>()
        helper.readableDatabase.rawQuery(
            """
            SELECT song_id, title, artist, album, duration_secs, thumbnail, explicit, status, origin,
                   added_at, downloaded_at, last_played_at, bytes, uri, is_hls, format_label, cache_keys
            FROM offline_songs ORDER BY added_at DESC
            """.trimIndent(),
            null,
        ).use { c ->
            while (c.moveToNext()) {
                out += OfflineSong(
                    track = Track(
                        id = c.getString(0),
                        title = c.getString(1),
                        artist = c.getString(2),
                        album = c.getString(3),
                        durationSecs = if (c.isNull(4)) null else c.getLong(4),
                        thumbnail = c.getString(5),
                        explicit = c.getInt(6) != 0,
                    ),
                    status = OfflineStatus.entries.firstOrNull { it.name == c.getString(7) } ?: OfflineStatus.FAILED,
                    origin = DownloadOrigin.entries.firstOrNull { it.name == c.getString(8) } ?: DownloadOrigin.MANUAL,
                    addedAtMs = c.getLong(9),
                    downloadedAtMs = c.getLong(10),
                    lastPlayedAtMs = c.getLong(11),
                    bytes = c.getLong(12),
                    uri = c.getString(13),
                    isHls = c.getInt(14) != 0,
                    formatLabel = c.getString(15),
                    cacheKeys = c.getString(16).split('\n').filter { it.isNotEmpty() },
                )
            }
        }
        return out
    }

    override fun upsert(songs: List<OfflineSong>) = inTransaction { db ->
        for (song in songs) {
            db.insertWithOnConflict(
                "offline_songs",
                null,
                ContentValues().apply {
                    put("song_id", song.track.id)
                    put("title", song.track.title)
                    put("artist", song.track.artist)
                    put("album", song.track.album)
                    put("duration_secs", song.track.durationSecs)
                    put("thumbnail", song.track.thumbnail)
                    put("explicit", if (song.track.explicit) 1 else 0)
                    put("status", song.status.name)
                    put("origin", song.origin.name)
                    put("added_at", song.addedAtMs)
                    put("downloaded_at", song.downloadedAtMs)
                    put("last_played_at", song.lastPlayedAtMs)
                    put("bytes", song.bytes)
                    put("uri", song.uri)
                    put("is_hls", if (song.isHls) 1 else 0)
                    put("format_label", song.formatLabel)
                    put("cache_keys", song.cacheKeys.joinToString("\n"))
                },
                SQLiteDatabase.CONFLICT_REPLACE,
            )
        }
    }

    override fun delete(songIds: Collection<String>) = inTransaction { db ->
        songIds.forEach { db.delete("offline_songs", "song_id = ?", arrayOf(it)) }
    }

    private inline fun inTransaction(block: (SQLiteDatabase) -> Unit) {
        val db = helper.writableDatabase
        db.beginTransaction()
        try {
            block(db)
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }
}
