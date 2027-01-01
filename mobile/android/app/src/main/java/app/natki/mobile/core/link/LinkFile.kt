package app.natki.mobile.core.link

import android.content.Context
import android.os.Build
import android.provider.Settings
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import app.natki.mobile.core.attempt
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import java.io.File
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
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

    /** Made once. Reads a file, so not from the main thread. */
    val phoneId: String by lazy {
        val file = File(folder, "phone")
        attempt { file.readText() }.getOrNull()?.takeIf { it.isNotBlank() } ?: UUID.randomUUID().toString().also { put(file, it.toByteArray()) }
    }

    override suspend fun load(): Computer? = withContext(Dispatchers.IO) {
        if (!sealed.exists()) return@withContext null
        attempt { unseal(sealed.readBytes()) }
            .onFailure { NatkiLog.warn(LogCategory.APP, "The paired computer can't be read, it has to be paired again", it.javaClass.simpleName) }
            .getOrNull()
    }

    override suspend fun save(computer: Computer?): Boolean = withContext(Dispatchers.IO) {
        if (computer == null) return@withContext sealed.delete() || !sealed.exists()
        attempt { put(sealed, seal(computer)) }
            .onFailure { NatkiLog.warn(LogCategory.APP, "The paired computer can't be kept", it.javaClass.simpleName) }
            .isSuccess
    }

    private fun seal(computer: Computer): ByteArray {
        val text = JSONObject()
            .put("id", computer.id).put("name", computer.name).put("kind", computer.kind)
            .put("host", computer.host).put("port", computer.port).put("key", computer.key)
            .toString()
        val cipher = Cipher.getInstance(CIPHER).apply { init(Cipher.ENCRYPT_MODE, hardwareKey()) }
        return cipher.iv + cipher.doFinal(text.toByteArray())
    }

    private fun unseal(bytes: ByteArray): Computer {
        val cipher = Cipher.getInstance(CIPHER).apply { init(Cipher.DECRYPT_MODE, hardwareKey(), GCMParameterSpec(TAG_BITS, bytes, 0, IV_BYTES)) }
        val saved = JSONObject(String(cipher.doFinal(bytes, IV_BYTES, bytes.size - IV_BYTES)))
        return Computer(
            id = saved.getString("id"),
            name = saved.getString("name"),
            kind = saved.getString("kind"),
            host = saved.getString("host"),
            port = saved.getInt("port"),
            key = saved.getString("key"),
        )
    }

    private fun hardwareKey(): SecretKey {
        val keys = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (keys.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE).apply { init(spec) }.generateKey()
    }

    private fun put(file: File, bytes: ByteArray) {
        folder.mkdirs()
        val half = File(folder, "${file.name}.part")
        half.writeBytes(bytes)
        check(half.renameTo(file)) { "can't replace ${file.name}" }
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val ALIAS = "natki-link"
        const val CIPHER = "AES/GCM/NoPadding"
        const val IV_BYTES = 12
        const val TAG_BITS = 128
    }
}
