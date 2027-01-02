package app.natki.mobile.core

import android.content.Context
import android.graphics.Bitmap
import android.util.Base64
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.ui.graphics.drawscope.scale
import androidx.core.graphics.drawable.toBitmap
import coil.imageLoader
import coil.request.CachePolicy
import coil.request.ImageRequest
import coil.size.Precision
import coil.size.Scale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File

/** Who is listening. It stays on this phone, like the profile card on the desktop. */
data class Profile(
    val name: String = "",
    /** A file of the app's own, empty without a photo. */
    val photo: String = "",
    val cardNumber: String = "",
    val joinedAtMs: Long = 0L,
)

interface AvatarStore {
    /** Keeps a square copy of the picture at this address, so the photo stays when the original is deleted. Null when it can't be read. */
    suspend fun keep(photo: String): String?
    suspend fun forget(path: String)

    /** The same for a picture that came from the computer. */
    suspend fun keepPacked(photo: String): String?
}

/** Pictures someone chose, each kind in a [place] of its own. */
class FileAvatarStore(private val context: Context, private val place: String = "profile", private val side: Int = 512) : AvatarStore {
    private val folder get() = File(context.filesDir, place)

    override suspend fun keep(photo: String): String? = withContext(Dispatchers.IO) {
        val request = ImageRequest.Builder(context)
            .data(photo)
            .size(side)
            .scale(Scale.FILL)
            .precision(Precision.INEXACT)
            .allowHardware(false)
            .diskCachePolicy(CachePolicy.DISABLED)
            .memoryCachePolicy(CachePolicy.DISABLED)
            .build()
        val read = context.imageLoader.execute(request).drawable?.toBitmap() ?: return@withContext null
        val edge = minOf(read.width, read.height)
        val square = Bitmap.createBitmap(read, (read.width - edge) / 2, (read.height - edge) / 2, edge, edge)
        val small = if (edge > side) Bitmap.createScaledBitmap(square, side, side, true) else square
        attempt {
            folder.mkdirs()
            // A new name each time, or the picture before would still come out of the cache
            val file = File(folder, "avatar-${System.currentTimeMillis()}.jpg")
            val half = File(folder, "avatar.part")
            half.outputStream().use { check(small.compress(Bitmap.CompressFormat.JPEG, 90, it)) }
            check(half.renameTo(file))
            file.path
        }.getOrNull()
    }

    /** As it is sent to the computer, empty when there is none. */
    fun packed(path: String): String =
        if (path.isEmpty()) "" else attempt { Base64.encodeToString(File(path).readBytes(), Base64.NO_WRAP) }.getOrDefault("")

    override suspend fun keepPacked(photo: String): String? = withContext(Dispatchers.IO) {
        val sent = File(context.cacheDir, "computer-avatar")
        attempt { sent.writeBytes(Base64.decode(photo, Base64.DEFAULT)) }.getOrNull() ?: return@withContext null
        keep(sent.path).also { sent.delete() }
    }

    override suspend fun forget(path: String) {
        withContext(Dispatchers.IO) { File(path).takeIf { it.parentFile == folder }?.delete() }
    }
}
