package app.natki.mobile.core.offline

import app.natki.mobile.core.LyricLineUi
import app.natki.mobile.core.LyricWordUi

/**
 * Lyrics as one text column: a line each, its time in ms, a tab, then the words. Where the source timed them, the time is
 * followed by `|` its end and `|` every word as start-end-from-to. Lines kept before that have the time alone.
 * The first line is the version, and after a space the stamp of the sources they were chosen from if that wasn't all of them.
 * `v2` had words that are one cut into pieces, Des pa cito, so those are asked for once more.
 */
object OfflineLyricsText {
    private const val WITH_WORDS = "v3"

    fun knowsWords(body: String): Boolean = body.substringBefore('\n').substringBefore(' ') == WITH_WORDS

    fun sourcesStamp(body: String): String = if (knowsWords(body)) body.substringBefore('\n').substringAfter(' ', "") else ""

    fun write(lines: List<LyricLineUi>, sourcesStamp: String = ""): String =
        (listOf("$WITH_WORDS $sourcesStamp".trim()) + lines.map { "${times(it)}\t${it.text.replace('\n', ' ')}" }).joinToString("\n")

    private fun times(line: LyricLineUi): String {
        if (line.endMs == null && line.words.isEmpty()) return "${line.timeMs}"
        return "${line.timeMs}|${line.endMs ?: ""}|${line.words.joinToString(",") { "${it.startMs}-${it.endMs}-${it.from}-${it.to}" }}"
    }

    fun read(body: String): List<LyricLineUi> = body.split('\n').mapNotNull { row ->
        val times = row.substringBefore('\t').split('|')
        val timeMs = times[0].toLongOrNull() ?: return@mapNotNull null
        val text = row.substringAfter('\t', "")
        LyricLineUi(timeMs, text, words(times.getOrNull(2).orEmpty(), text.length), times.getOrNull(1)?.toLongOrNull())
    }

    private fun words(kept: String, length: Int): List<LyricWordUi> = kept.split(',').mapNotNull { word ->
        val parts = word.split('-').mapNotNull { it.toLongOrNull() }
        if (parts.size != 4 || parts[2] >= parts[3] || parts[3] > length) return@mapNotNull null
        LyricWordUi(parts[0], parts[1], parts[2].toInt(), parts[3].toInt())
    }
}
