package app.natki.mobile.core.db

import android.content.ContentValues
import app.natki.mobile.core.link.SharedCover
import java.io.File
import java.util.UUID

private const val FROM_SERVICE = "service:"

/** The pictures playlists were given on the computer or at the service they came from, as files the library points to. */
internal class PlaylistCovers(private val helper: NatkiDatabaseHelper, private val folder: File) {
    /** Which picture of the computer each playlist of one's own has. One whose file is gone has none, so it is sent again. */
    fun tags(): Map<String, String> = buildMap {
        helper.readableDatabase.each("SELECT id, cover, cover_tag FROM playlists WHERE saved_kind IS NULL AND deleted_at = 0") {
            put(it.getString(0), if (File(it.getString(1)).isFile && !it.getString(2).startsWith(FROM_SERVICE)) it.getString(2) else "")
        }
    }

    fun put(covers: List<SharedCover>) {
        folder.mkdirs()
        helper.writableDatabase.transaction { db ->
            covers.forEach { cover ->
                val row = ContentValues().apply {
                    put("cover", write(cover.picture))
                    put("cover_tag", cover.tag)
                }
                db.update("playlists", row, "id = ? AND saved_kind IS NULL", arrayOf(cover.listId))
            }
        }
        // Only once the library points to the new ones
        sweep()
    }

    fun isWanted(playlistId: String, url: String): Boolean {
        var isWanted = false
        helper.readableDatabase.each("SELECT cover, cover_tag FROM playlists WHERE id = ? AND import_key IS NOT NULL AND saved_kind IS NULL AND deleted_at = 0", playlistId) {
            val (file, tag) = it.getString(0) to it.getString(1)
            isWanted = !File(file).isFile || (tag.startsWith(FROM_SERVICE) && tag != FROM_SERVICE + url)
        }
        return isWanted
    }

    fun keep(playlistId: String, url: String, picture: ByteArray) = put(listOf(SharedCover(playlistId, FROM_SERVICE + url, picture)))

    private fun write(picture: ByteArray): String {
        if (picture.isEmpty()) return ""
        // A new name each time, or the picture before would still come out of the cache
        return File(folder, "${UUID.randomUUID()}.jpg").apply { writeBytes(picture) }.path
    }

    private fun sweep() {
        val used = HashSet<String>()
        helper.readableDatabase.each("SELECT cover FROM playlists WHERE cover != ''") { used += it.getString(0) }
        folder.listFiles()?.forEach { if (it.path !in used) it.delete() }
    }
}
