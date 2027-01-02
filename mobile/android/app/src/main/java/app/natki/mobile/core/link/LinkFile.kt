package app.natki.mobile.core.link

import android.content.Context
import android.os.Build
import android.provider.Settings
import app.natki.mobile.core.SealedBox
import app.natki.mobile.core.attempt
import app.natki.mobile.core.replaceWith
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import java.io.File
import java.util.UUID
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject

/** The name its owner gave this phone, as far as Android tells. */
fun phoneName(context: Context): String =
    Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)?.takeIf { it.isNotBlank() } ?: Build.MODEL

/**
 * The paired computer, sealed with a key only this phone's hardware knows. It is kept out of backups together with the phone's
 * id: restored on another phone, two would call themselves the same.
 */
class LinkFile(context: Context) : LinkStore {
    private val folder = File(context.noBackupFilesDir, "link")
    private val sealed = File(folder, "computer")
    private val box = SealedBox("natki-link")

    /** Made once. Reads a file, so not from the main thread. */
    val phoneId: String by lazy {
        val file = File(folder, "phone")
        attempt { file.readText() }.getOrNull()?.takeIf { it.isNotBlank() } ?: UUID.randomUUID().toString().also { file.replaceWith(it.toByteArray()) }
    }

    override suspend fun load(): Computer? = withContext(Dispatchers.IO) {
        if (!sealed.exists()) return@withContext null
        attempt { unseal(sealed.readBytes()) }
            .onFailure { NatkiLog.warn(LogCategory.APP, "The paired computer can't be read, it has to be paired again", it.javaClass.simpleName) }
            .getOrNull()
    }

    override suspend fun save(computer: Computer?): Boolean = withContext(Dispatchers.IO) {
        if (computer == null) return@withContext sealed.delete() || !sealed.exists()
        attempt { sealed.replaceWith(seal(computer)) }
            .onFailure { NatkiLog.warn(LogCategory.APP, "The paired computer can't be kept", it.javaClass.simpleName) }
            .isSuccess
    }

    private fun seal(computer: Computer): ByteArray {
        val text = JSONObject()
            .put("id", computer.id).put("name", computer.name).put("kind", computer.kind)
            .put("host", computer.host).put("port", computer.port).put("key", computer.key)
            .toString()
        return box.seal(text.toByteArray())
    }

    private fun unseal(bytes: ByteArray): Computer {
        val saved = JSONObject(String(box.open(bytes)))
        return Computer(
            id = saved.getString("id"),
            name = saved.getString("name"),
            kind = saved.getString("kind"),
            host = saved.getString("host"),
            port = saved.getInt("port"),
            key = saved.getString("key"),
        )
    }
}
