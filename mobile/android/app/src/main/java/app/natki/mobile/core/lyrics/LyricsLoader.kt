package app.natki.mobile.core.lyrics

import app.natki.mobile.core.LyricsData
import app.natki.mobile.core.SharedCore
import app.natki.mobile.core.Track
import app.natki.mobile.core.db.LibraryStore
import app.natki.mobile.core.net.NatkiHttp
import java.io.ByteArrayOutputStream
import java.io.InputStream
import okhttp3.Request

/** The user's own lyrics first, then whatever the shared core finds. */
class LyricsLoader(
    private val store: LibraryStore,
    private val core: SharedCore,
) {
    suspend fun load(track: Track, source: String?): LyricsData? {
        val custom = store.getCustomLyrics(track.id)
        val offsetMs = custom?.offsetMs ?: 0L
        if (source == null || source == SOURCE_CUSTOM) {
            custom?.rawText?.takeIf { it.isNotBlank() }?.let(core::parseLyrics)?.let {
                return it.copy(providerName = SOURCE_CUSTOM, isCustom = true, offsetMs = offsetMs)
            }
            if (source == SOURCE_CUSTOM) return null
        }
        return core.lyrics(track, source)?.copy(offsetMs = offsetMs)
    }

    fun download(url: String): String {
        val trimmed = url.trim()
        require(trimmed.startsWith("http://") || trimmed.startsWith("https://")) { "Invalid lyrics URL" }
        val request = Request.Builder().url(trimmed).header("User-Agent", "Natki").get().build()
        return NatkiHttp.client.newCall(request).execute().use { response ->
            if (!response.isSuccessful) error("HTTP ${response.code}")
            val body = response.body ?: error("Empty response")
            val text = readUtf8Capped(body.byteStream(), MAX_IMPORT_BYTES)
            requireNotNull(core.parseLyrics(text)) { "Unsupported lyrics format" }
            text
        }
    }

    private fun readUtf8Capped(input: InputStream, maxBytes: Int): String {
        val out = ByteArrayOutputStream()
        val buf = ByteArray(8192)
        while (true) {
            val read = input.read(buf)
            if (read <= 0) break
            out.write(buf, 0, read)
            if (out.size() > maxBytes) error("Lyrics file exceeds ${maxBytes / 1024} KB limit")
        }
        return out.toString(Charsets.UTF_8.name())
    }

    companion object {
        const val SOURCE_CUSTOM = "Custom"
        const val MAX_IMPORT_BYTES = 512 * 1024
    }
}
