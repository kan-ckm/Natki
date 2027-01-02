package app.natki.mobile.ui

import app.natki.mobile.core.LyricLineUi
import app.natki.mobile.core.LyricWordUi
import app.natki.mobile.core.LyricsData
import kotlin.math.abs
import kotlin.math.min

// How sung words move, after native/src/shell/lyrics_anim.rs

/** One row of the lyrics: a line to sing, or the dots that count down a long stretch without any. */
sealed interface LyricRow {
    val fromMs: Long

    data class Line(val line: LyricLineUi) : LyricRow {
        override val fromMs get() = line.timeMs
    }

    data class Pause(override val fromMs: Long, val toMs: Long) : LyricRow
}

private const val LONG_PAUSE_MS = 4_000L

fun lyricRows(lyrics: LyricsData): List<LyricRow> {
    val lines = lyrics.lines
    if (!lyrics.isSynced) return lines.map { LyricRow.Line(it) }
    return buildList {
        // Where the singing stopped, once that is known: the source says so, or leaves an empty line there
        var silentFrom: Long? = 0L
        lines.forEach { line ->
            if (line.text.isBlank()) {
                if (silentFrom == null) silentFrom = line.timeMs
                return@forEach
            }
            silentFrom?.let { if (line.timeMs - it >= LONG_PAUSE_MS) add(LyricRow.Pause(it, line.timeMs)) }
            add(LyricRow.Line(line))
            silentFrom = listOfNotNull(line, line.backing).mapNotNull { it.endMs ?: it.words.lastOrNull()?.endMs }.maxOrNull()
        }
    }
}

/** The row the song is at, the first one before it gets there. */
fun rowAt(rows: List<LyricRow>, placeMs: Long): Int = rows.indexOfLast { it.fromMs <= placeMs }.coerceAtLeast(0)

fun smoothstep(t: Float): Float = t.coerceIn(0f, 1f).let { it * it * (3f - 2f * it) }

/** From 0 to 1 while a word is sung. */
fun sungShare(word: LyricWordUi, placeMs: Long): Float =
    if (placeMs >= word.endMs) 1f else ((placeMs - word.startMs).toFloat() / (word.endMs - word.startMs).coerceAtLeast(1L)).coerceIn(0f, 1f)

private const val QUICKEST_RISE_MS = 260f

/** How far a word has come up to its place. A short one takes its time even so, or it would jump. */
fun risen(word: LyricWordUi, placeMs: Long): Float =
    smoothstep((placeMs - word.startMs) / ((word.endMs - word.startMs) * 0.85f).coerceAtLeast(QUICKEST_RISE_MS))

/** How much a word grows while its note is held. Words sung at the usual pace don't. */
fun heldSwell(word: LyricWordUi, letters: String, placeMs: Long): Float {
    if (placeMs <= word.startMs || placeMs >= word.endMs) return 0f
    // A Chinese, Japanese or Korean sign is a whole syllable
    val weight = letters.sumOf { (if (it in '\u3040'..'\u30FF' || it in '\u3400'..'\u9FFF' || it in '\uAC00'..'\uD7AF') 3 else 1).toInt() }
    val secsPerLetter = (word.endMs - word.startMs) / 1000f / weight.coerceAtLeast(1)
    val at = sungShare(word, placeMs)
    return smoothstep((secsPerLetter - 0.10f) / 0.24f) * smoothstep(min(at / 0.20f, (1f - at) / 0.12f))
}

/** How lit each dot of a pause is, one after the other. */
fun dotFill(dot: Int, share: Float): Float = smoothstep((share - dot / 3f) / (0.55f / 3f))

/**
 * The song's place for every frame. The player only tells it a few times a second, and words lit by that would stutter.
 * It runs on by itself in between and leans towards what the player says, so small errors never show.
 */
class SmoothPlace(private var shown: Double) {
    private var told = shown
    private var sinceTold = 0.0

    fun step(toldMs: Long, frameMs: Double): Long {
        if (toldMs.toDouble() != told) {
            told = toldMs.toDouble()
            sinceTold = 0.0
        } else {
            sinceTold += frameMs
        }
        // A song that has to load again stands still, and so do its words
        val expected = told + min(sinceTold, STANDS_STILL_AFTER_MS)
        shown += frameMs
        val off = expected - shown
        shown += if (abs(off) > JUMP_MS) off else off * min(1.0, frameMs / LEAN_MS)
        return shown.toLong()
    }

    private companion object {
        const val STANDS_STILL_AFTER_MS = 600.0
        const val JUMP_MS = 400.0
        const val LEAN_MS = 200.0
    }
}
