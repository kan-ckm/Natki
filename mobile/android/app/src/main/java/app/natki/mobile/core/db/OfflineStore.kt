package app.natki.mobile.core.db

import android.content.ContentValues
import android.database.sqlite.SQLiteDatabase
import app.natki.mobile.core.LyricsData
import app.natki.mobile.core.offline.DownloadOrigin
import app.natki.mobile.core.offline.OfflineLyricsText
import app.natki.mobile.core.offline.OfflineSong
import app.natki.mobile.core.offline.OfflineStatus

interface OfflineStore {
    fun all(): List<OfflineSong>
    fun upsert(songs: List<OfflineSong>)
    fun delete(songIds: Collection<String>)
    fun lyrics(songId: String): LyricsData?
    fun saveLyrics(songId: String, lyrics: LyricsData)
}

class SqliteOfflineStore(private val helper: NatkiDatabaseHelper) : OfflineStore {
    override fun all(): List<OfflineSong> {
        val out = mutableListOf<OfflineSong>()
        helper.readableDatabase.rawQuery(
            """
            SELECT song_id, $SONG_COLUMNS, status, origin,
                   added_at, downloaded_at, last_played_at, bytes, uri, is_hls, format_label, cache_keys, loudness_db
            FROM offline_songs ORDER BY added_at DESC
            """.trimIndent(),
            null,
        ).use { c ->
            while (c.moveToNext()) {
                out += OfflineSong(
                    track = c.readSong(),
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
                    loudnessDb = if (c.isNull(17)) null else c.getDouble(17),
                )
            }
        }
        return out
    }

    override fun upsert(songs: List<OfflineSong>) = helper.writableDatabase.transaction { db ->
        for (song in songs) {
            db.insertWithOnConflict(
                "offline_songs",
                null,
                ContentValues().apply {
                    putSong(song.track)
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
                    put("loudness_db", song.loudnessDb)
                },
                SQLiteDatabase.CONFLICT_REPLACE,
            )
        }
    }

    override fun delete(songIds: Collection<String>) = helper.writableDatabase.transaction { db ->
        songIds.forEach {
            db.delete("offline_songs", "song_id = ?", arrayOf(it))
            db.delete("offline_lyrics", "song_id = ?", arrayOf(it))
        }
    }

    override fun lyrics(songId: String): LyricsData? {
        helper.readableDatabase.rawQuery(
            "SELECT source, is_synced, body FROM offline_lyrics WHERE song_id = ?",
            arrayOf(songId),
        ).use { c ->
            if (!c.moveToFirst()) return null
            val body = c.getString(2)
            return LyricsData(
                providerName = c.getString(0),
                isSynced = c.getInt(1) != 0,
                lines = OfflineLyricsText.read(body),
                lacksWordTimes = !OfflineLyricsText.knowsWords(body),
                sourcesStamp = OfflineLyricsText.sourcesStamp(body),
            )
        }
    }

    override fun saveLyrics(songId: String, lyrics: LyricsData) {
        helper.writableDatabase.insertWithOnConflict(
            "offline_lyrics",
            null,
            ContentValues().apply {
                put("song_id", songId)
                put("source", lyrics.providerName)
                put("is_synced", if (lyrics.isSynced) 1 else 0)
                put("body", OfflineLyricsText.write(lyrics.lines, lyrics.sourcesStamp))
            },
            SQLiteDatabase.CONFLICT_REPLACE,
        )
    }
}
