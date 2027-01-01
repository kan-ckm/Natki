package app.natki.mobile.core.db

import android.content.ContentValues
import app.natki.mobile.core.link.SharedCover
import java.io.File
import java.util.UUID

/** The pictures playlists were given on the computer, as files the library points to. */
internal class PlaylistCovers(private val helper: NatkiDatabaseHelper, private val folder: File) {
    /** Which picture each playlist of one's own has. One whose file is gone has none, so it is sent again. */
    fun tags(): Map<String, String> = buildMap {
        helper.readableDatabase.each("SELECT id, cover, cover_tag FROM playlists WHERE saved_kind IS NULL AND deleted_at = 0") {
            put(it.getString(0), if (File(it.getString(1)).isFile) it.getString(2) else "")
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
