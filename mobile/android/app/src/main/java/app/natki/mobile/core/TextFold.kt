package app.natki.mobile.core

import java.text.Normalizer
import java.util.Locale

/** Folds case and Vietnamese marks so titles can be compared, filtered and sorted by what people type. */
object TextFold {
    private val combiningMarksRegex = Regex("\\p{InCombiningDiacriticalMarks}+")

    fun normalizeVi(text: String): String {
        val lower = text.lowercase(Locale.ROOT)
            .replace('đ', 'd')
            .replace('ð', 'd')
        val decomposed = Normalizer.normalize(lower, Normalizer.Form.NFD)
        return combiningMarksRegex.replace(decomposed, "").trim()
    }
}
