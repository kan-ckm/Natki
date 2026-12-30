package app.natki.mobile.core.offline

import app.natki.mobile.core.LyricLineUi

/** Lyrics as one text column: a line each, its time in ms, a tab, then the words. */
object OfflineLyricsText {
    fun write(lines: List<LyricLineUi>): String =
        lines.joinToString("\n") { "${it.timeMs}\t${it.text.replace('\n', ' ')}" }

    fun read(body: String): List<LyricLineUi> = body.split('\n').mapNotNull { row ->
        val timeMs = row.substringBefore('\t').toLongOrNull() ?: return@mapNotNull null
        LyricLineUi(timeMs, row.substringAfter('\t', ""))
    }
}
