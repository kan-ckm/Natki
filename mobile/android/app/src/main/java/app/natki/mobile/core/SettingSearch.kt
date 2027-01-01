package app.natki.mobile.core

/** [page] is where the setting called [title] is. [words] are searched too but not shown, such as its English name. */
data class SettingEntry<P>(val page: P, val title: String, val words: String = "")

/** Typed without accents it is found too, those that begin with it come first. */
class SettingSearch<P>(entries: List<SettingEntry<P>>) {
    private val entries = entries.map { TextFold.normalizeVi("${it.title} ${it.words}") to it }

    fun find(query: String): List<SettingEntry<P>> {
        val whole = TextFold.normalizeVi(query)
        val words = whole.split(' ').filter { it.isNotEmpty() }
        if (words.isEmpty()) return emptyList()
        return entries.filter { (text, _) -> words.all { it in text } }.sortedBy { (text, _) -> !text.startsWith(whole) }.map { it.second }
    }
}
