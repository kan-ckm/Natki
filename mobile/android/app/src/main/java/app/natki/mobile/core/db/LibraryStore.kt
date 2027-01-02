package app.natki.mobile.core.db

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import app.natki.mobile.core.CollectionDetail
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.LinkedTrack
import app.natki.mobile.core.SavedCollection
import app.natki.mobile.core.SongToCheck
import app.natki.mobile.core.TextFold
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.core.link.Deed
import app.natki.mobile.core.link.LibraryChanges
import app.natki.mobile.core.link.LibrarySnapshot
import app.natki.mobile.core.link.SharedCover
import app.natki.mobile.core.link.SyncStore
import app.natki.mobile.core.offline.ListeningSnapshot
import app.natki.mobile.core.offline.PlayRecord
import app.natki.mobile.playback.isSkip
import app.natki.mobile.core.phone.isOnPhone
import java.io.File
import java.util.UUID
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

data class CustomLyricsRecord(
    val songId: String,
    val rawText: String,
    val offsetMs: Long,
)

interface LibraryStore {
    /** Counts up with everything that is written to the library, by the listener or by a sync. */
    val edits: StateFlow<Int>
    fun toggleLike(track: Track): Boolean
    /** See [app.natki.mobile.core.NatkiCoreClient.likeSongs]. */
    fun likeSongs(tracks: List<Track>, newestAtMs: Long): List<String>
    fun unlikeSongs(ids: List<String>)
    fun isLiked(songId: String): Boolean
    fun likedSongs(): List<Track>
    /** Returns the start time that identifies this play in [recordListen]. */
    fun recordPlay(track: Track): Long
    fun recordListen(track: Track, startedAtMs: Long, listenedMs: Long, reachedEnd: Boolean)
    fun listeningSnapshot(): ListeningSnapshot
    /** Every play that lasted, newest first. */
    fun listens(): List<PlayRecord>
    fun history(limit: Int): List<PlayRecord>
    fun recentSongs(limit: Int = 30): List<Track>
    fun playlists(): List<UserPlaylist>
    fun createPlaylist(name: String): UserPlaylist
    fun songsToCheck(): List<SongToCheck>
    fun noteUnsure(listId: String, asked: List<LinkedTrack>, unsure: List<SongToCheck>)
    fun chooseMatch(check: SongToCheck, song: Track)
    fun forgetSongsToCheck()
    /** The playlist this link was imported into before, or a new one. */
    fun importedPlaylist(key: String, name: String, alike: String? = null): UserPlaylist
    /** Whether a playlist that an import made has another picture than [url], and not one from the computer. */
    fun wantsCover(playlistId: String, url: String): Boolean
    fun keepCover(playlistId: String, url: String, picture: ByteArray)
    fun renamePlaylist(playlistId: String, newName: String)
    fun togglePinPlaylist(playlistId: String): Boolean
    fun playlistPlayed(playlistId: String)
    /** [everywhere] the computer's goes too with the next sync, otherwise only this one. */
    fun deletePlaylist(playlistId: String, everywhere: Boolean = false)
    /** Those that can still be had back, the last one that went first. */
    fun deletedPlaylists(): List<UserPlaylist>
    fun restorePlaylist(playlistId: String)
    fun saveCollection(detail: CollectionDetail)
    fun arrangePlaylists(ids: List<String>)
    fun addSongToPlaylist(playlistId: String, track: Track): Boolean
    fun addSongsToPlaylist(playlistId: String, tracks: List<Track>): Int
    fun removeSongFromPlaylist(playlistId: String, songId: String)
    fun moveSongInPlaylist(playlistId: String, fromIndex: Int, toIndex: Int)
    fun recentSearches(limit: Int = 12): List<String>
    fun recordSearch(query: String)
    fun removeSearch(query: String)
    fun clearSearches()
    fun getCustomLyrics(songId: String): CustomLyricsRecord?
    fun saveCustomLyrics(songId: String, rawText: String)
    fun updateLyricsOffset(songId: String, offsetMs: Long)
    fun deleteCustomLyrics(songId: String)
}

class NatkiDatabaseHelper private constructor(private val context: Context) : SQLiteOpenHelper(context, DB_NAME, null, DB_VERSION) {
    override fun onCreate(db: SQLiteDatabase) {
        db.execSQL(
            """
            CREATE TABLE liked_songs (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                album TEXT NOT NULL DEFAULT '',
                duration_secs INTEGER,
                thumbnail TEXT NOT NULL DEFAULT '',
                explicit INTEGER NOT NULL DEFAULT 0,
                liked_at INTEGER NOT NULL
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE playlists (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                pinned INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE playlist_songs (
                playlist_id TEXT NOT NULL,
                position INTEGER NOT NULL,
                song_id TEXT NOT NULL,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                album TEXT NOT NULL DEFAULT '',
                duration_secs INTEGER,
                thumbnail TEXT NOT NULL DEFAULT '',
                explicit INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (playlist_id, song_id)
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE play_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                song_id TEXT NOT NULL,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                album TEXT NOT NULL DEFAULT '',
                duration_secs INTEGER,
                thumbnail TEXT NOT NULL DEFAULT '',
                explicit INTEGER NOT NULL DEFAULT 0,
                played_at INTEGER NOT NULL
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE recent_searches (
                query TEXT PRIMARY KEY,
                searched_at INTEGER NOT NULL
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE custom_lyrics (
                song_id TEXT PRIMARY KEY,
                raw_text TEXT NOT NULL DEFAULT '',
                offset_ms INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL
            )
            """.trimIndent(),
        )
        upgradeToV2(db)
        importOldLibrary(context, db)
        upgradeToV4(db)
        upgradeToV5(db)
        upgradeToV6(db)
        upgradeToV7(db)
        upgradeToV8(db)
        upgradeToV9(db)
        upgradeToV10(db)
        upgradeToV11(db)
        createPersonalTables(db)
        addSongSounds(db)
        createSongsToCheck(db)
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {
        if (oldVersion < 2) upgradeToV2(db)
        if (oldVersion < 3) importOldLibrary(context, db)
        if (oldVersion < 4) upgradeToV4(db)
        if (oldVersion < 5) upgradeToV5(db)
        if (oldVersion < 6) upgradeToV6(db)
        if (oldVersion < 7) upgradeToV7(db)
        if (oldVersion < 8) upgradeToV8(db)
        if (oldVersion < 9) upgradeToV9(db)
        if (oldVersion < 10) upgradeToV10(db)
        if (oldVersion < 11) upgradeToV11(db)
        if (oldVersion < 12) createPersonalTables(db)
        if (oldVersion < 14) addSongSounds(db)
        if (oldVersion < 15) createSongsToCheck(db)
    }

    /** beta-0.9: real listening time, skips, and the offline index. */
    private fun upgradeToV2(db: SQLiteDatabase) {
        db.execSQL("ALTER TABLE play_events ADD COLUMN listened_ms INTEGER NOT NULL DEFAULT 0")
        db.execSQL("CREATE INDEX idx_play_events_played_at ON play_events (played_at)")
        db.execSQL(
            """
            CREATE TABLE skips (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                song_id TEXT NOT NULL,
                skipped_at INTEGER NOT NULL
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE offline_songs (
                song_id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                album TEXT NOT NULL DEFAULT '',
                duration_secs INTEGER,
                thumbnail TEXT NOT NULL DEFAULT '',
                explicit INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL,
                origin TEXT NOT NULL,
                added_at INTEGER NOT NULL,
                downloaded_at INTEGER NOT NULL DEFAULT 0,
                last_played_at INTEGER NOT NULL DEFAULT 0,
                bytes INTEGER NOT NULL DEFAULT 0,
                uri TEXT NOT NULL DEFAULT '',
                is_hls INTEGER NOT NULL DEFAULT 0,
                format_label TEXT NOT NULL DEFAULT '',
                cache_keys TEXT NOT NULL DEFAULT ''
            )
            """.trimIndent(),
        )
    }

    /** The queue that comes back after the system closes the app, and lyrics kept with downloaded songs. */
    private fun upgradeToV4(db: SQLiteDatabase) {
        db.execSQL(
            """
            CREATE TABLE queue_songs (
                -- 0 the queue as it plays, 1 the order it had before shuffling
                original INTEGER NOT NULL,
                position INTEGER NOT NULL,
                song_id TEXT NOT NULL,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                album TEXT NOT NULL DEFAULT '',
                duration_secs INTEGER,
                thumbnail TEXT NOT NULL DEFAULT '',
                explicit INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (original, position)
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE queue_state (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                current_index INTEGER NOT NULL,
                position_ms INTEGER NOT NULL,
                shuffle INTEGER NOT NULL,
                repeat_mode TEXT NOT NULL
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE offline_lyrics (
                song_id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                is_synced INTEGER NOT NULL,
                body TEXT NOT NULL
            )
            """.trimIndent(),
        )
    }

    /** Which link a playlist came from, so importing it again adds to it. */
    private fun upgradeToV5(db: SQLiteDatabase) {
        db.execSQL("ALTER TABLE playlists ADD COLUMN import_key TEXT")
    }

    /** When a playlist was last played, for the order that starts with those. */
    private fun upgradeToV6(db: SQLiteDatabase) {
        db.execSQL("ALTER TABLE playlists ADD COLUMN played_at INTEGER NOT NULL DEFAULT 0")
    }

    /** Saved albums and playlists live among one's own, so pinning, sorting and downloading work the same; and the order made by hand. */
    private fun upgradeToV7(db: SQLiteDatabase) {
        db.execSQL("ALTER TABLE playlists ADD COLUMN saved_kind TEXT")
        db.execSQL("ALTER TABLE playlists ADD COLUMN saved_artist TEXT NOT NULL DEFAULT ''")
        db.execSQL("ALTER TABLE playlists ADD COLUMN saved_cover TEXT NOT NULL DEFAULT ''")
        db.execSQL("ALTER TABLE playlists ADD COLUMN position INTEGER NOT NULL DEFAULT -1")
    }

    /** Downloaded songs are evened out like the others, also without a connection. */
    private fun upgradeToV8(db: SQLiteDatabase) {
        db.execSQL("ALTER TABLE offline_songs ADD COLUMN loudness_db REAL")
    }

    /** One library with a computer: what the last sync left to remember, and what was done here since. Without a computer both stay empty. */
    private fun upgradeToV9(db: SQLiteDatabase) {
        db.execSQL("CREATE TABLE sync_state (part INTEGER PRIMARY KEY, body TEXT NOT NULL)")
        db.execSQL(
            """
            CREATE TABLE library_changes (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                deed TEXT NOT NULL,
                list_id TEXT NOT NULL,
                song_id TEXT NOT NULL,
                at INTEGER NOT NULL
            )
            """.trimIndent(),
        )
        db.execSQL("ALTER TABLE play_events ADD COLUMN synced INTEGER NOT NULL DEFAULT 0")
    }

    /** The picture a playlist was given on the computer, and which one it is there. */
    private fun upgradeToV10(db: SQLiteDatabase) {
        db.execSQL("ALTER TABLE playlists ADD COLUMN cover TEXT NOT NULL DEFAULT ''")
        db.execSQL("ALTER TABLE playlists ADD COLUMN cover_tag TEXT NOT NULL DEFAULT ''")
    }

    /** When a playlist was deleted: it stays a while in case someone wants it back. 0 for all the others. */
    private fun upgradeToV11(db: SQLiteDatabase) {
        db.execSQL("ALTER TABLE playlists ADD COLUMN deleted_at INTEGER NOT NULL DEFAULT 0")
    }

    companion object {
        private const val DB_NAME = "natki_mobile.db"
        private const val DB_VERSION = 15

        @Volatile
        private var instance: NatkiDatabaseHelper? = null

        /** One helper per process: a second connection would hit "database is locked" during downloads. */
        fun get(context: Context): NatkiDatabaseHelper = instance ?: synchronized(this) {
            instance ?: NatkiDatabaseHelper(context.applicationContext).also { instance = it }
        }
    }
}

/** [onDone] hears of everything the computer may have to know of, not of what a sync wrote here. */
class SqliteLibraryStore(context: Context, private val onDone: () -> Unit = {}) : LibraryStore, SyncStore {
    private val helper = NatkiDatabaseHelper.get(context)
    private val covers = PlaylistCovers(helper, File(context.filesDir, "playlist-covers"))
    private val _edits = MutableStateFlow(0)
    override val edits = _edits.asStateFlow()

    override fun coverTags(): Map<String, String> = covers.tags()

    override fun putCovers(covers: List<SharedCover>) = this.covers.put(covers)

    override fun snapshot(partnerId: String): LibrarySnapshot {
        lateinit var seen: LibrarySnapshot
        helper.writableDatabase.transaction { seen = it.readForSync(partnerId) }
        return seen
    }

    override fun apply(seen: LibrarySnapshot, changes: LibraryChanges): Boolean {
        var isDone = false
        helper.writableDatabase.transaction { isDone = it.applySync(seen, changes) }
        _edits.update { it + 1 }
        return isDone
    }

    override fun memory(partnerId: String): String? = helper.readableDatabase.syncMemory(partnerId)

    override fun forget() = helper.writableDatabase.transaction { it.forgetSync() }

    /** Something the listener does to the library, which [noteDone] writes down for the next sync. */
    private inline fun does(block: (SQLiteDatabase) -> Unit) {
        helper.writableDatabase.transaction(block)
        _edits.update { it + 1 }
        onDone()
    }

    override fun toggleLike(track: Track): Boolean {
        var isLiked = false
        does { db ->
            isLiked = db.delete("liked_songs", "id = ?", arrayOf(track.id)) == 0
            if (isLiked) db.putLike(track, System.currentTimeMillis())
            db.noteDone(if (isLiked) Deed.LIKED else Deed.UNLIKED, songId = track.id)
        }
        return isLiked
    }

    override fun likeSongs(tracks: List<Track>, newestAtMs: Long): List<String> {
        val known = likedSongs().mapTo(HashSet()) { it.id }
        val fresh = tracks.withIndex().filter { known.add(it.value.id) }
        if (fresh.isEmpty()) return emptyList()
        does { db ->
            fresh.forEach { (at, track) ->
                db.putLike(track, newestAtMs - at)
                db.noteDone(Deed.LIKED, songId = track.id)
            }
        }
        return fresh.map { it.value.id }
    }

    override fun unlikeSongs(ids: List<String>) {
        if (ids.isEmpty()) return
        does { db ->
            ids.forEach { id -> if (db.delete("liked_songs", "id = ?", arrayOf(id)) > 0) db.noteDone(Deed.UNLIKED, songId = id) }
        }
    }

    override fun isLiked(songId: String): Boolean {
        helper.readableDatabase.rawQuery(
            "SELECT 1 FROM liked_songs WHERE id = ? LIMIT 1",
            arrayOf(songId),
        ).use { c -> return c.moveToFirst() }
    }

    override fun likedSongs(): List<Track> {
        val out = mutableListOf<Track>()
        helper.readableDatabase.rawQuery(
            "SELECT id, $SONG_COLUMNS FROM liked_songs ORDER BY liked_at DESC",
            null,
        ).use { c ->
            while (c.moveToNext()) out.add(c.readSong())
        }
        return out
    }

    override fun recordPlay(track: Track): Long {
        val startedAt = System.currentTimeMillis()
        helper.writableDatabase.insert(
            "play_events",
            null,
            ContentValues().apply {
                putSong(track)
                put("played_at", startedAt)
            },
        )
        helper.writableDatabase.dropOldPlays()
        return startedAt
    }

    override fun recordListen(track: Track, startedAtMs: Long, listenedMs: Long, reachedEnd: Boolean) {
        val db = helper.writableDatabase
        if (isSkip(track.durationSecs, listenedMs, reachedEnd)) {
            db.insert(
                "skips",
                null,
                ContentValues().apply {
                    put("song_id", track.id)
                    put("skipped_at", System.currentTimeMillis())
                },
            )
            db.execSQL("DELETE FROM skips WHERE id NOT IN (SELECT id FROM skips ORDER BY id DESC LIMIT $MAX_SKIPS)")
        }
        if (listenedMs >= MIN_LISTEN_MS) {
            db.update(
                "play_events",
                ContentValues().apply { put("listened_ms", listenedMs) },
                "song_id = ? AND played_at = ?",
                arrayOf(track.id, startedAtMs.toString()),
            )
        }
    }

    override fun listeningSnapshot(): ListeningSnapshot {
        val db = helper.readableDatabase
        val plays = mutableListOf<PlayRecord>()
        db.rawQuery(
            "SELECT song_id, $SONG_COLUMNS, played_at " +
                "FROM play_events WHERE ${notOnPhone()} ORDER BY played_at DESC LIMIT $MAX_SNAPSHOT_PLAYS",
            null,
        ).use { c ->
            while (c.moveToNext()) plays += PlayRecord(c.readSong(), c.getLong(7))
        }
        val skips = HashMap<String, Long>()
        db.rawQuery("SELECT song_id, MAX(skipped_at) FROM skips GROUP BY song_id", null).use { c ->
            while (c.moveToNext()) skips[c.getString(0)] = c.getLong(1)
        }
        return ListeningSnapshot(plays = plays, liked = likedSongs().filterNot { isOnPhone(it.id) }, latestSkips = skips)
    }

    override fun listens(): List<PlayRecord> = buildList {
        helper.readableDatabase.rawQuery(
            "SELECT song_id, $SONG_COLUMNS, played_at, listened_ms FROM play_events WHERE listened_ms > 0 ORDER BY played_at DESC",
            null,
        ).use { c ->
            while (c.moveToNext()) add(PlayRecord(c.readSong(), c.getLong(7), c.getLong(8)))
        }
    }

    override fun history(limit: Int): List<PlayRecord> = buildList {
        helper.readableDatabase.rawQuery(
            "SELECT song_id, $SONG_COLUMNS, played_at, listened_ms FROM play_events ORDER BY played_at DESC LIMIT ?",
            arrayOf(limit.toString()),
        ).use { c ->
            while (c.moveToNext()) add(PlayRecord(c.readSong(), c.getLong(7), c.getLong(8)))
        }
    }

    override fun recentSongs(limit: Int): List<Track> {
        val seen = linkedSetOf<String>()
        val out = mutableListOf<Track>()
        helper.readableDatabase.rawQuery(
            "SELECT song_id, $SONG_COLUMNS FROM play_events ORDER BY played_at DESC LIMIT ?",
            arrayOf((limit * 4).coerceAtLeast(30).toString()),
        ).use { c ->
            while (c.moveToNext()) {
                val track = c.readSong()
                if (seen.add(track.id)) {
                    out.add(track)
                    if (out.size >= limit) break
                }
            }
        }
        return out
    }

    override fun playlists(): List<UserPlaylist> = readPlaylists("deleted_at = 0", "pinned DESC, created_at DESC")

    override fun deletedPlaylists(): List<UserPlaylist> = readPlaylists("deleted_at > ${deletedTooLongAgo()}", "deleted_at DESC")

    private fun readPlaylists(where: String, order: String): List<UserPlaylist> {
        val out = mutableListOf<UserPlaylist>()
        val db = helper.readableDatabase
        db.rawQuery(
            "SELECT id, name, pinned, created_at, played_at, saved_kind, saved_artist, saved_cover, position, cover FROM playlists WHERE $where ORDER BY $order",
            null,
        ).use { c ->
            while (c.moveToNext()) {
                val id = c.getString(0)
                val name = c.getString(1)
                val pinned = c.getInt(2) != 0
                val songs = loadPlaylistSongs(db, id)
                val kind = c.getString(5)?.let { saved -> CollectionKind.entries.firstOrNull { it.name == saved } }
                out.add(
                    UserPlaylist(
                        id, name, songs.size, songs, pinned,
                        createdAtMs = c.getLong(3),
                        playedAtMs = c.getLong(4),
                        saved = kind?.let { SavedCollection(it, c.getString(6), c.getString(7)) },
                        position = c.getInt(8),
                        cover = c.getString(9),
                    ),
                )
            }
        }
        return out
    }

    private fun loadPlaylistSongs(db: SQLiteDatabase, playlistId: String): List<Track> {
        val songs = mutableListOf<Track>()
        db.rawQuery(
            "SELECT song_id, $SONG_COLUMNS FROM playlist_songs WHERE playlist_id = ? ORDER BY position ASC",
            arrayOf(playlistId),
        ).use { c ->
            while (c.moveToNext()) songs.add(c.readSong())
        }
        return songs
    }

    override fun wantsCover(playlistId: String, url: String): Boolean = covers.isWanted(playlistId, url)

    override fun keepCover(playlistId: String, url: String, picture: ByteArray) = covers.keep(playlistId, url, picture)

    override fun importedPlaylist(key: String, name: String, alike: String?): UserPlaylist {
        helper.readableDatabase.rawQuery("SELECT id FROM playlists WHERE import_key = ? AND deleted_at = 0", arrayOf(key)).use { c ->
            if (c.moveToFirst()) {
                val id = c.getString(0)
                playlists().firstOrNull { it.id == id }?.let { return it }
            }
        }
        alike?.let { id -> playlists().firstOrNull { it.id == id } }?.let { return it }
        return newPlaylist(name, key)
    }

    override fun songsToCheck(): List<SongToCheck> = helper.readableDatabase.songsToCheck()

    override fun noteUnsure(listId: String, asked: List<LinkedTrack>, unsure: List<SongToCheck>) = helper.writableDatabase.transaction { it.noteUnsure(listId, asked, unsure) }

    override fun chooseMatch(check: SongToCheck, song: Track) = does { it.chooseMatch(check, song) }

    override fun forgetSongsToCheck() {
        helper.writableDatabase.delete("songs_to_check", null, null)
    }

    override fun createPlaylist(name: String): UserPlaylist = newPlaylist(name, importKey = null)

    private fun newPlaylist(name: String, importKey: String?): UserPlaylist {
        val safeName = name.trim().ifBlank { "New playlist" }
        val id = UUID.randomUUID().toString()
        does { db ->
            db.insert(
                "playlists",
                null,
                ContentValues().apply {
                    put("id", id)
                    put("name", safeName)
                    put("import_key", importKey)
                    put("pinned", 0)
                    put("created_at", System.currentTimeMillis())
                },
            )
            db.noteDone(Deed.LIST_CHANGED, id)
        }
        return UserPlaylist(id = id, name = safeName, songCount = 0, songs = emptyList(), isPinned = false)
    }

    override fun renamePlaylist(playlistId: String, newName: String) {
        val safeName = newName.trim()
        if (safeName.isEmpty()) return
        does { db ->
            db.update("playlists", ContentValues().apply { put("name", safeName) }, "id = ?", arrayOf(playlistId))
            db.noteDone(Deed.LIST_CHANGED, playlistId)
        }
    }

    override fun togglePinPlaylist(playlistId: String): Boolean {
        val db = helper.writableDatabase
        var pinned = false
        db.rawQuery("SELECT pinned FROM playlists WHERE id = ?", arrayOf(playlistId)).use { c ->
            if (c.moveToFirst()) pinned = c.getInt(0) != 0
        }
        val next = !pinned
        db.update(
            "playlists",
            ContentValues().apply { put("pinned", if (next) 1 else 0) },
            "id = ?",
            arrayOf(playlistId),
        )
        return next
    }

    override fun playlistPlayed(playlistId: String) {
        helper.writableDatabase.update(
            "playlists",
            ContentValues().apply { put("played_at", System.currentTimeMillis()) },
            "id = ?",
            arrayOf(playlistId),
        )
    }

    override fun deletePlaylist(playlistId: String, everywhere: Boolean) = does { db ->
        db.putAway(playlistId)
        db.noteDone(if (everywhere) Deed.LIST_GONE_EVERYWHERE else Deed.LIST_GONE_HERE, playlistId)
    }

    override fun restorePlaylist(playlistId: String) = does { db ->
        db.bringBack(playlistId)
        db.noteDone(Deed.LIST_CHANGED, playlistId)
    }

    override fun saveCollection(detail: CollectionDetail) = helper.writableDatabase.transaction { db ->
        val row = ContentValues().apply {
            put("name", detail.title)
            put("saved_kind", detail.kind.name)
            put("saved_artist", detail.subtitle)
            put("saved_cover", detail.thumbnail)
        }
        // One that is there already keeps its pin and its place
        if (db.update("playlists", row, "id = ?", arrayOf(detail.id)) == 0) {
            row.put("id", detail.id)
            row.put("created_at", System.currentTimeMillis())
            db.insertOrThrow("playlists", null, row)
        }
        db.fillPlaylist(detail.id, detail.songs)
    }

    override fun arrangePlaylists(ids: List<String>) = helper.writableDatabase.transaction { db ->
        ids.forEachIndexed { at, id -> db.update("playlists", ContentValues().apply { put("position", at) }, "id = ?", arrayOf(id)) }
    }

    override fun addSongToPlaylist(playlistId: String, track: Track): Boolean =
        addSongsToPlaylist(playlistId, listOf(track)) > 0

    override fun addSongsToPlaylist(playlistId: String, tracks: List<Track>): Int {
        if (tracks.isEmpty()) return 0
        val db = helper.readableDatabase
        val existing = loadPlaylistSongs(db, playlistId)
        val seenIds = existing.map { it.id }.toMutableSet()
        val seenKeys = existing.map(::dedupeKey).toMutableSet()
        var nextPos = -1
        db.rawQuery(
            "SELECT MAX(position) FROM playlist_songs WHERE playlist_id = ?",
            arrayOf(playlistId),
        ).use { c ->
            if (c.moveToFirst() && !c.isNull(0)) nextPos = c.getInt(0)
        }

        var added = 0
        does { db ->
            for (track in tracks) {
                val key = dedupeKey(track)
                if (track.id in seenIds || key in seenKeys) continue
                nextPos += 1
                val rowId = db.insertWithOnConflict(
                    "playlist_songs",
                    null,
                    ContentValues().apply {
                        put("playlist_id", playlistId)
                        put("position", nextPos)
                        putSong(track)
                    },
                    SQLiteDatabase.CONFLICT_IGNORE,
                )
                if (rowId != -1L) {
                    seenIds.add(track.id)
                    seenKeys.add(key)
                    db.noteDone(Deed.PUT_IN, playlistId, track.id)
                    added += 1
                }
            }
        }
        return added
    }

    private fun dedupeKey(track: Track): String {
        val normTitle = TextFold.normalizeVi(track.title)
        val primaryArtist = track.artist.split(',', '&', '×', '・', ';').firstOrNull().orEmpty()
        val normArtist = TextFold.normalizeVi(primaryArtist)
        return "$normTitle|$normArtist"
    }

    override fun removeSongFromPlaylist(playlistId: String, songId: String) {
        does { db ->
            val gone = db.delete("playlist_songs", "playlist_id = ? AND song_id = ?", arrayOf(playlistId, songId))
            if (gone > 0) db.noteDone(Deed.TAKEN_OUT, playlistId, songId)
        }
    }

    override fun moveSongInPlaylist(playlistId: String, fromIndex: Int, toIndex: Int) {
        val songs = loadPlaylistSongs(helper.readableDatabase, playlistId).toMutableList()
        if (fromIndex !in songs.indices || toIndex !in songs.indices || fromIndex == toIndex) return
        val moved = songs.removeAt(fromIndex)
        songs.add(toIndex, moved)
        does { db ->
            songs.forEachIndexed { idx, track ->
                db.update(
                    "playlist_songs",
                    ContentValues().apply { put("position", idx) },
                    "playlist_id = ? AND song_id = ?",
                    arrayOf(playlistId, track.id),
                )
            }
            db.noteDone(Deed.LIST_CHANGED, playlistId)
        }
    }

    override fun recentSearches(limit: Int): List<String> {
        val out = mutableListOf<String>()
        helper.readableDatabase.rawQuery(
            "SELECT query FROM recent_searches ORDER BY searched_at DESC LIMIT ?",
            arrayOf(limit.toString()),
        ).use { c ->
            while (c.moveToNext()) out.add(c.getString(0))
        }
        return out
    }

    override fun recordSearch(query: String) {
        val trimmed = query.trim()
        if (trimmed.isEmpty()) return
        helper.writableDatabase.insertWithOnConflict(
            "recent_searches",
            null,
            ContentValues().apply {
                put("query", trimmed)
                put("searched_at", System.currentTimeMillis())
            },
            SQLiteDatabase.CONFLICT_REPLACE,
        )
    }

    override fun removeSearch(query: String) {
        helper.writableDatabase.delete("recent_searches", "query = ?", arrayOf(query))
    }

    override fun clearSearches() {
        helper.writableDatabase.delete("recent_searches", null, null)
    }

    override fun getCustomLyrics(songId: String): CustomLyricsRecord? {
        helper.readableDatabase.rawQuery(
            "SELECT song_id, raw_text, offset_ms FROM custom_lyrics WHERE song_id = ?",
            arrayOf(songId),
        ).use { c ->
            if (!c.moveToFirst()) return null
            return CustomLyricsRecord(c.getString(0), c.getString(1), c.getLong(2))
        }
    }

    override fun saveCustomLyrics(songId: String, rawText: String) = does { db ->
        db.putLyrics(songId, rawText.trim(), System.currentTimeMillis())
        db.noteDone(Deed.LYRICS, songId = songId)
    }

    override fun updateLyricsOffset(songId: String, offsetMs: Long) = does { db ->
        db.putOffset(songId, offsetMs)
        db.noteDone(Deed.OFFSET_CHANGED, songId = songId)
    }

    override fun deleteCustomLyrics(songId: String) = does { db ->
        db.delete("custom_lyrics", "song_id = ?", arrayOf(songId))
        db.noteDone(Deed.OFFSET_CHANGED, songId = songId)
    }

    private companion object {
        const val MAX_SKIPS = 200
        const val MIN_LISTEN_MS = 5_000L
        const val MAX_SNAPSHOT_PLAYS = 2_000
    }
}
