package app.natki.mobile.core.lyrics

import app.natki.mobile.core.LyricSources
import app.natki.mobile.core.LyricsData
import app.natki.mobile.core.SharedCore
import app.natki.mobile.core.Track
import app.natki.mobile.core.attempt
import app.natki.mobile.core.db.LibraryStore
import app.natki.mobile.core.net.NatkiHttp
import java.io.ByteArrayOutputStream
import java.io.InputStream
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.Request

/** Lyrics stored with downloaded songs; songs that aren't downloaded have none and keep none. */
interface KeptLyrics {
    suspend fun lyricsFor(songId: String): LyricsData?
    suspend fun keepLyrics(songId: String, lyrics: LyricsData)
}

/** The user's own lyrics first, then the ones kept with a download, then whatever the shared core finds. */
class LyricsLoader(
    private val store: LibraryStore,
    private val core: SharedCore,
    private val kept: KeptLyrics,
) {
    @Volatile var sources: LyricSources = LyricSources()

    suspend fun load(track: Track, source: String?): LyricsData? {
        val custom = store.getCustomLyrics(track.id)
        val offsetMs = custom?.offsetMs ?: 0L
        if (source == null || source == SOURCE_CUSTOM) {
            custom?.rawText?.takeIf { it.isNotBlank() }?.let(core::parseLyrics)?.let {
                return it.copy(providerName = SOURCE_CUSTOM, isCustom = true, offsetMs = offsetMs)
            }
            if (source == SOURCE_CUSTOM) return null
        }
        val found = if (source == null) automatic(track) else core.lyrics(track, source)
        return found?.copy(offsetMs = offsetMs)
    }

    private suspend fun automatic(track: Track): LyricsData? {
        val choice = sources
        val saved = kept.lyricsFor(track.id) ?: return core.lyrics(track, null)?.also { keep(track, it, choice) }
        val isUnwanted = saved.providerName in choice.off
        val isOtherChoice = saved.sourcesStamp != choice.stamp
        if (saved.isSynced && !isUnwanted && !isOtherChoice && !saved.lacksWordTimes) return saved
        val online = if (saved.isSynced && !isUnwanted) {
            // Good enough to sing along to, so a slow network doesn't get to hold them back
            withTimeoutOrNull(if (isOtherChoice) OTHER_CHOICE_WAIT_MS else WORD_TIMES_WAIT_MS) { attempt { core.lyrics(track, null) } }
        } else {
            // Untimed ones are worth another look every time, a source may have timed them since
            attempt { core.lyrics(track, null) }
        }
        if (online == null || online.isFailure) return saved
        val better = online.getOrNull()?.takeIf { it.isSynced || (isUnwanted && !saved.isSynced) }
        // Nothing better is an answer too, asking again next time would only bring the same
        if (better != null || !isUnwanted) keep(track, better ?: saved, choice)
        return better ?: saved
    }

    private suspend fun keep(track: Track, lyrics: LyricsData, choice: LyricSources) = kept.keepLyrics(track.id, lyrics.copy(sourcesStamp = choice.stamp))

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
        private const val WORD_TIMES_WAIT_MS = 4_000L
        private const val OTHER_CHOICE_WAIT_MS = 10_000L
    }
}
