package app.natki.mobile.core.db

import android.content.ContentValues
import android.database.sqlite.SQLiteDatabase
import app.natki.mobile.core.Track
import app.natki.mobile.core.link.Deed
import app.natki.mobile.core.link.Done
import app.natki.mobile.core.link.LibraryChanges
import app.natki.mobile.core.link.LibrarySnapshot
import app.natki.mobile.core.link.SharedLibrary
import app.natki.mobile.core.link.SharedLike
import app.natki.mobile.core.link.SharedLyrics
import app.natki.mobile.core.link.SharedPlaylist
import app.natki.mobile.core.offline.PlayRecord
import app.natki.mobile.core.phone.PHONE_ID
import app.natki.mobile.core.phone.isOnPhone
import app.natki.mobile.core.phone.keepPhoneSongs

// Everything that writes here belongs in a transaction: a memory is only true together with the library it was made from

/** Row of [sync_state] that says whose memory it is, the memory itself is cut up from 0 on. */
private const val PARTNER = -1

/** A row has to fit into the 2 MB a cursor can carry, and a letter can take three bytes of it. */
private const val PART_LETTERS = 400_000

private const val HOUR_MS = 3_600_000L
private const val YEAR_MS = 365L * 24 * HOUR_MS

/** For a WHERE. Files on the phone are nothing to anyone but the phone. */
internal fun notOnPhone(column: String = "song_id") = "$column NOT LIKE '$PHONE_ID%'"

/** Writes down what was done, as long as there is a computer that will ask. */
internal fun SQLiteDatabase.noteDone(deed: Deed, listId: String = "", songId: String = "") {
    if (isOnPhone(songId)) return
    execSQL(
        "INSERT INTO library_changes (deed, list_id, song_id, at) SELECT ?, ?, ?, ? WHERE EXISTS (SELECT 1 FROM sync_state)",
        arrayOf<Any>(deed.name, listId, songId, System.currentTimeMillis()),
    )
}

internal fun SQLiteDatabase.syncMemory(partnerId: String): String? {
    var partner: String? = null
    val memory = StringBuilder()
    each("SELECT part, body FROM sync_state ORDER BY part") { if (it.getInt(0) == PARTNER) partner = it.getString(1) else memory.append(it.getString(1)) }
    return memory.toString().takeIf { it.isNotEmpty() && partner == partnerId }
}

internal fun SQLiteDatabase.forgetSync() {
    delete("sync_state", null, null)
    delete("library_changes", null, null)
    execSQL("UPDATE play_events SET synced = 0 WHERE synced = 1")
    // The pictures stay, another computer just doesn't know them
    execSQL("UPDATE playlists SET cover_tag = ''")
}

private fun SQLiteDatabase.remember(partnerId: String, memory: String) {
    delete("sync_state", null, null)
    (listOf(PARTNER to partnerId) + memory.chunked(PART_LETTERS).mapIndexed { part, body -> part to body }).forEach { (part, body) ->
        insertOrThrow("sync_state", null, ContentValues().apply {
            put("part", part)
            put("body", body)
        })
    }
}

internal fun SQLiteDatabase.readForSync(partnerId: String): LibrarySnapshot {
    val memory = syncMemory(partnerId)
    if (memory == null) {
        forgetSync()
        remember(partnerId, "")
    }
    val now = System.currentTimeMillis()
    val likes = buildList { each("SELECT id, $SONG_COLUMNS, liked_at FROM liked_songs WHERE ${notOnPhone("id")} ORDER BY liked_at") { add(SharedLike(it.readSong(), it.getLong(7))) } }
    val songs = HashMap<String, MutableList<Track>>()
    each("SELECT song_id, $SONG_COLUMNS, playlist_id FROM playlist_songs WHERE ${notOnPhone()} ORDER BY playlist_id, position") { songs.getOrPut(it.getString(7)) { mutableListOf() }.add(it.readSong()) }
    val lists = buildList {
        // Albums and playlists kept from YouTube are the same there without a sync
        each("SELECT id, name, created_at FROM playlists WHERE saved_kind IS NULL AND deleted_at = 0 ORDER BY created_at") {
            add(SharedPlaylist(it.getString(0), it.getString(1), it.getLong(2), songs[it.getString(0)].orEmpty()))
        }
    }
    val offsets = HashMap<String, Long>()
    val lyrics = mutableListOf<SharedLyrics>()
    each("SELECT song_id, raw_text, offset_ms, updated_at FROM custom_lyrics WHERE ${notOnPhone()}") {
        if (it.getLong(2) != 0L) offsets[it.getString(0)] = it.getLong(2)
        if (it.getString(1).isNotBlank()) lyrics += SharedLyrics(it.getString(0), it.getString(1), it.getLong(3))
    }
    val playIds = mutableListOf<Long>()
    val plays = buildList {
        // The one that is on has no time yet
        each(
            "SELECT song_id, $SONG_COLUMNS, played_at, listened_ms, id FROM play_events WHERE ${notOnPhone()} AND synced = 0 AND played_at > ? AND (listened_ms > 0 OR played_at < ?) ORDER BY played_at",
            (now - YEAR_MS).toString(), (now - HOUR_MS).toString(),
        ) {
            add(PlayRecord(it.readSong(), it.getLong(7), it.getLong(8)))
            playIds += it.getLong(9)
        }
    }
    var lastDone = 0L
    val done = buildList {
        each("SELECT id, deed, list_id, song_id, at FROM library_changes ORDER BY id") {
            lastDone = it.getLong(0)
            add(Done(Deed.valueOf(it.getString(1)), it.getString(2), it.getString(3), it.getLong(4)))
        }
    }
    return LibrarySnapshot(partnerId, SharedLibrary(likes, lists, offsets, lyrics, plays, done), memory, lastDone, playIds)
}

internal fun SQLiteDatabase.applySync(seen: LibrarySnapshot, changes: LibraryChanges): Boolean {
    var isNew = false
    each("SELECT COALESCE(MAX(id), 0) FROM library_changes") { isNew = it.getLong(0) > seen.lastDone }
    if (isNew) return false
    changes.renamed.forEach { (old, new) ->
        // One of that name may still be among the deleted ones
        dropDeleted("id = ?", new)
        update("playlists", ContentValues().apply { put("id", new) }, "id = ?", arrayOf(old))
        update("playlist_songs", ContentValues().apply { put("playlist_id", new) }, "playlist_id = ?", arrayOf(old))
    }
    changes.likes.forEach { like ->
        if (like.atMs == null) delete("liked_songs", "id = ?", arrayOf(like.track.id)) else putLike(like.track, like.atMs)
    }
    // Undone, the computer has them still
    changes.goneLists.forEach(if (changes.memory == null) ::dropPlaylist else ::putAway)
    changes.lists.forEach { list ->
        val row = ContentValues().apply {
            put("name", list.name)
            put("deleted_at", 0)
        }
        // One that is there already keeps its pin and its place
        if (update("playlists", row, "id = ?", arrayOf(list.id)) == 0) {
            row.put("id", list.id)
            row.put("created_at", list.createdAtMs)
            insertOrThrow("playlists", null, row)
        }
        val before = buildList { each("SELECT song_id, $SONG_COLUMNS FROM playlist_songs WHERE playlist_id = ? ORDER BY position", list.id) { add(it.readSong()) } }
        fillPlaylist(list.id, keepPhoneSongs(before, list.songs))
    }
    changes.lyrics.forEach { putLyrics(it.songId, it.text.orEmpty(), it.atMs) }
    changes.offsets.forEach { (songId, ms) -> putOffset(songId, ms) }
    delete("custom_lyrics", "raw_text = '' AND offset_ms = 0", null)
    changes.plays.forEach { putPlay(it) }
    if (changes.plays.isNotEmpty()) dropOldPlays()
    changes.gonePlays.forEach { delete("play_events", "song_id = ? AND played_at = ?", arrayOf(it.track.id, it.playedAtMs.toString())) }
    if (changes.memory == null) {
        // Undone: a playlist that was here before goes by its songs again
        execSQL("UPDATE playlists SET cover = ''")
        forgetSync()
        return true
    }
    remember(seen.partnerId, changes.memory)
    delete("library_changes", null, null)
    if (changes.again) {
        execSQL("UPDATE play_events SET synced = 0 WHERE synced = 1")
    } else {
        seen.playIds.chunked(500).forEach { execSQL("UPDATE play_events SET synced = 1 WHERE id IN (${it.joinToString(",")})") }
    }
    return true
}

internal fun SQLiteDatabase.putLike(track: Track, atMs: Long) {
    val row = ContentValues().apply {
        putSong(track, idColumn = "id")
        put("liked_at", atMs)
    }
    insertWithOnConflict("liked_songs", null, row, SQLiteDatabase.CONFLICT_REPLACE)
}

internal fun SQLiteDatabase.dropPlaylist(id: String) {
    delete("playlist_songs", "playlist_id = ?", arrayOf(id))
    delete("playlists", "id = ?", arrayOf(id))
    delete("songs_to_check", "list_id = ?", arrayOf(id))
}

internal fun SQLiteDatabase.fillPlaylist(id: String, songs: List<Track>) {
    delete("playlist_songs", "playlist_id = ?", arrayOf(id))
    songs.distinctBy { it.id }.forEachIndexed { at, track ->
        insertOrThrow("playlist_songs", null, ContentValues().apply {
            put("playlist_id", id)
            put("position", at)
            putSong(track)
        })
    }
}

/** The offset stays, it was set for the song. */
internal fun SQLiteDatabase.putLyrics(songId: String, text: String, atMs: Long) {
    val row = ContentValues().apply {
        put("raw_text", text)
        put("updated_at", atMs)
    }
    if (update("custom_lyrics", row, "song_id = ?", arrayOf(songId)) > 0) return
    row.put("song_id", songId)
    insertOrThrow("custom_lyrics", null, row)
}

/** The lyrics keep their time: a new offset doesn't make them newer than the computer's. */
internal fun SQLiteDatabase.putOffset(songId: String, ms: Long) {
    val row = ContentValues().apply { put("offset_ms", ms) }
    if (update("custom_lyrics", row, "song_id = ?", arrayOf(songId)) > 0) return
    row.put("song_id", songId)
    row.put("updated_at", 0)
    insertOrThrow("custom_lyrics", null, row)
}

/** As many as the computer keeps (MAX_EVENTS in core/src/library/mod.rs). The oldest go here only, a sync doesn't pass it on. */
private const val MOST_PLAYS = 50_000

/** The same number of lookups for every song, along the index on played_at. */
internal fun SQLiteDatabase.dropOldPlays() = execSQL(
    "DELETE FROM play_events WHERE played_at < (SELECT played_at FROM play_events ORDER BY played_at DESC LIMIT 1 OFFSET ${MOST_PLAYS - 1})",
)

private fun SQLiteDatabase.putPlay(play: PlayRecord) {
    val isHere = rawQuery("SELECT 1 FROM play_events WHERE played_at = ? AND song_id = ?", arrayOf(play.playedAtMs.toString(), play.track.id)).use { it.moveToFirst() }
    if (isHere) return
    insertOrThrow("play_events", null, ContentValues().apply {
        putSong(play.track)
        put("played_at", play.playedAtMs)
        put("listened_ms", play.listenedMs)
        put("synced", 1)
    })
}
