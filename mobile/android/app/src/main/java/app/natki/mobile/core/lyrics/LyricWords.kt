package app.natki.mobile.core.lyrics

import app.natki.mobile.core.LyricWordUi
import uniffi.natki_ffi.LyricsWord

/** Finds the timed words in the line they belong to. One that isn't in it is left out, its letters go with their neighbours. */
fun placeWords(text: String, words: List<LyricsWord>): List<LyricWordUi> {
    var at = 0
    return words.mapNotNull { word ->
        val letters = word.text.trim()
        val from = if (letters.isEmpty()) -1 else text.indexOf(letters, at)
        if (from < 0) return@mapNotNull null
        at = from + letters.length
        LyricWordUi(word.startMs, word.endMs, from, at)
    }
}
