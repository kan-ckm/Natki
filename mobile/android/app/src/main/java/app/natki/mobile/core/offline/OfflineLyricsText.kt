package app.natki.mobile.core.offline

import app.natki.mobile.core.LyricLineUi
import app.natki.mobile.core.LyricWordUi

/**
 * Lyrics as one text column: a line each, its time in ms, a tab, then the words. Where the source timed them, the time is
 * followed by `|` its end and `|` every word as start-end-from-to. Lines kept before that have the time alone.
 * A row that begins with `b` is the voices behind the line above it, one with `r` is how that line is read.
 * The first line is the version, and after a space the stamp of the sources they were chosen from if that wasn't all of them.
 * `v2` had words that are one cut into pieces, Des pa cito, and `v3` no voices or readings, so those are asked for once more.
 */
object OfflineLyricsText {
    private const val NEWEST = "v4"
    private const val BACKING = 'b'
    private const val READING = 'r'

    fun isNewest(body: String): Boolean = body.substringBefore('\n').substringBefore(' ') == NEWEST

    fun sourcesStamp(body: String): String = if (body.startsWith('v')) body.substringBefore('\n').substringAfter(' ', "") else ""

    fun write(lines: List<LyricLineUi>, sourcesStamp: String = ""): String = buildList {
        add("$NEWEST $sourcesStamp".trim())
        lines.forEach { line ->
            add(row(line))
            line.backing?.let { add(BACKING + row(it)) }
            line.reading?.let { add("$READING\t${it.onOneRow()}") }
        }
    }.joinToString("\n")

    private fun row(line: LyricLineUi) = "${times(line)}\t${line.text.onOneRow()}"

    private fun String.onOneRow() = replace('\n', ' ')

    private fun times(line: LyricLineUi): String {
        if (line.endMs == null && line.words.isEmpty()) return "${line.timeMs}"
        return "${line.timeMs}|${line.endMs ?: ""}|${line.words.joinToString(",") { "${it.startMs}-${it.endMs}-${it.from}-${it.to}" }}"
    }

    fun read(body: String): List<LyricLineUi> {
        val lines = mutableListOf<LyricLineUi>()
        fun changeLast(to: (LyricLineUi) -> LyricLineUi) = lines.removeLastOrNull()?.let { lines += to(it) }
        body.split('\n').forEach { row ->
            when (row.firstOrNull()) {
                BACKING -> line(row.drop(1))?.let { backing -> changeLast { it.copy(backing = backing) } }
                READING -> changeLast { it.copy(reading = row.substringAfter('\t', "")) }
                else -> line(row)?.let { lines += it }
            }
        }
        return lines
    }

    private fun line(row: String): LyricLineUi? {
        val times = row.substringBefore('\t').split('|')
        val timeMs = times[0].toLongOrNull() ?: return null
        val text = row.substringAfter('\t', "")
        return LyricLineUi(timeMs, text, words(times.getOrNull(2).orEmpty(), text.length), times.getOrNull(1)?.toLongOrNull())
    }

    private fun words(kept: String, length: Int): List<LyricWordUi> = kept.split(',').mapNotNull { word ->
        val parts = word.split('-').mapNotNull { it.toLongOrNull() }
        if (parts.size != 4 || parts[2] >= parts[3] || parts[3] > length) return@mapNotNull null
        LyricWordUi(parts[0], parts[1], parts[2].toInt(), parts[3].toInt())
    }
}
