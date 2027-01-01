package app.natki.mobile.core

import java.io.File

private const val KEEP_MS = 7L * 24 * 60 * 60 * 1000

/** The cover on each mood's tile. Finding one means loading what the mood opens, so they are kept for a week. */
class MoodCovers(private val file: File, private val now: () -> Long = System::currentTimeMillis) {
    private class Kept(val at: Long, val url: String)

    private val covers by lazy {
        val lines = runCatching { file.readLines() }.getOrDefault(emptyList())
        lines.mapNotNull { line ->
            val parts = line.split('\t')
            val at = parts.getOrNull(1)?.toLongOrNull()
            if (parts.size == 3 && at != null) parts[0] to Kept(at, parts[2]) else null
        }.toMap(HashMap())
    }

    @Synchronized
    fun get(mood: Mood): String? = covers[key(mood)]?.takeIf { now() - it.at in 0 until KEEP_MS }?.url

    @Synchronized
    fun put(mood: Mood, url: String) {
        covers[key(mood)] = Kept(now(), url)
        // Without room for it they are only looked up again
        runCatching {
            val fresh = File(file.path + ".new")
            fresh.writeText(covers.entries.joinToString("\n") { (key, kept) -> "$key\t${kept.at}\t${kept.url}" })
            fresh.renameTo(file)
        }
    }

    private fun key(mood: Mood) = "${mood.browseId} ${mood.params.orEmpty()}"
}
