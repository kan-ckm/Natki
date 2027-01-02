package app.natki.mobile.playback

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.graphics.Bitmap
import android.graphics.drawable.BitmapDrawable
import android.net.Uri
import android.os.ParcelFileDescriptor
import app.natki.mobile.core.phone.textHash
import coil.imageLoader
import coil.request.ImageRequest
import java.io.File
import java.io.FileNotFoundException
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.runBlocking

/** Covers for the car's screen, which only shows what an app hands it. Nobody gets another picture than the ones that were [offered][offer]. */
class CoverProvider : ContentProvider() {
    override fun onCreate(): Boolean = true

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        val context = context ?: throw FileNotFoundException()
        val name = uri.lastPathSegment?.takeIf { mode == "r" && NAME.matches(it) } ?: throw FileNotFoundException(uri.toString())
        val kept = File(context.cacheDir.resolve(FOLDER).apply { mkdirs() }, name)
        if (!kept.exists()) draw(context, offered[name] ?: throw FileNotFoundException(uri.toString()), kept)
        return ParcelFileDescriptor.open(kept, ParcelFileDescriptor.MODE_READ_ONLY)
    }

    private fun draw(context: Context, url: String, to: File) {
        val request = ImageRequest.Builder(context).data(url).size(PIXELS).allowHardware(false).build()
        val picture = (runBlocking { context.imageLoader.execute(request) }.drawable as? BitmapDrawable)?.bitmap ?: throw FileNotFoundException(url)
        val all = to.parentFile?.listFiles().orEmpty()
        if (all.size > MOST) all.sortedBy { it.lastModified() }.take(MOST / 2).forEach { it.delete() }
        // Two may ask for the same one at once
        val part = File.createTempFile("cover", null, to.parentFile)
        part.outputStream().use { picture.compress(Bitmap.CompressFormat.JPEG, 88, it) }
        part.renameTo(to)
    }

    override fun getType(uri: Uri): String = "image/jpeg"

    override fun query(uri: Uri, projection: Array<String>?, selection: String?, args: Array<String>?, order: String?): Cursor? = null

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, selection: String?, args: Array<String>?): Int = 0

    override fun update(uri: Uri, values: ContentValues?, selection: String?, args: Array<String>?): Int = 0

    companion object {
        private const val FOLDER = "car-covers"
        private const val PIXELS = 400
        private const val MOST = 300
        private val NAME = Regex("[0-9a-f]{16}")
        private val offered = ConcurrentHashMap<String, String>()

        fun offer(context: Context, url: String): Uri? {
            if (url.isBlank()) return null
            val name = textHash(url)
            offered[name] = url
            return Uri.Builder().scheme("content").authority("${context.packageName}.covers").appendPath(name).build()
        }
    }
}
