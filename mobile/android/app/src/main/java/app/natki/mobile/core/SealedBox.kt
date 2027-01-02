package app.natki.mobile.core

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Seals things with a key only this phone's hardware knows. */
class SealedBox(private val alias: String) {
    fun seal(bytes: ByteArray): ByteArray {
        val cipher = Cipher.getInstance(CIPHER).apply { init(Cipher.ENCRYPT_MODE, hardwareKey()) }
        return cipher.iv + cipher.doFinal(bytes)
    }

    fun open(bytes: ByteArray): ByteArray {
        val cipher = Cipher.getInstance(CIPHER).apply { init(Cipher.DECRYPT_MODE, hardwareKey(), GCMParameterSpec(TAG_BITS, bytes, 0, IV_BYTES)) }
        return cipher.doFinal(bytes, IV_BYTES, bytes.size - IV_BYTES)
    }

    private fun hardwareKey(): SecretKey {
        val keys = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (keys.getKey(alias, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE).apply { init(spec) }.generateKey()
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val CIPHER = "AES/GCM/NoPadding"
        const val IV_BYTES = 12
        const val TAG_BITS = 128
    }
}

/** All of it or none: half a file is never left behind under the name. */
internal fun File.replaceWith(bytes: ByteArray) {
    parentFile?.mkdirs()
    val half = File(parentFile, "$name.part")
    half.writeBytes(bytes)
    check(half.renameTo(this)) { "can't replace $name" }
}

private const val KEY_BYTES = 32

/**
 * The key the shared core seals sign-ins with, itself sealed in [file]. Empty when the phone won't say right now: another key
 * in its place would lock the sign-ins away for good.
 */
internal fun accountKey(file: File): ByteArray = attempt {
    val box = SealedBox("natki-accounts")
    val known = try {
        if (file.exists()) box.open(file.readBytes()).takeIf { it.size == KEY_BYTES } else null
    } catch (e: AEADBadTagException) {
        // The phone has forgotten its part of it, and nothing brings that back
        NatkiLog.warn(LogCategory.APP, "The accounts have to be signed in to again", e.javaClass.simpleName)
        null
    }
    known ?: ByteArray(KEY_BYTES).also {
        SecureRandom().nextBytes(it)
        file.replaceWith(box.seal(it))
    }
}.onFailure { NatkiLog.warn(LogCategory.APP, "Sign-ins can't be sealed on this phone", it.javaClass.simpleName) }.getOrDefault(ByteArray(0))
