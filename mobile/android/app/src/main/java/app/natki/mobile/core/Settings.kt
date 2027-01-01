package app.natki.mobile.core

/** How one song follows the other and how loud they are. Starts out as the desktop does. */
data class PlaybackPrefs(
    val autoplay: Boolean = true,
    val evenVolume: Boolean = true,
    val skipSilence: Boolean = false,
    val skipFailed: Boolean = true,
)

enum class LyricSize(val sp: Int) {
    SMALL(20),
    MEDIUM(24),
    LARGE(28),
    HUGE(33),
}

data class LyricsPrefs(
    val size: LyricSize = LyricSize.MEDIUM,
    val softLines: Boolean = true,
    val sources: LyricSources = LyricSources(),
)

/** Where lyrics are looked for. Only what was changed is kept, so a source that is new in the core joins in by itself. */
data class LyricSources(val order: List<String> = emptyList(), val off: Set<String> = emptySet(), val inOrder: Boolean = false) {
    fun arranged(all: List<String>): List<String> = order.filter { it in all } + all.filter { it !in order }

    fun on(all: List<String>): List<String> = arranged(all).filter { it !in off }

    /** The same for every choice that finds the same lyrics, empty for the one nobody changed. */
    val stamp: String
        get() {
            val asked = off.sorted().map { "-$it" } + if (inOrder) order.filter { it !in off } + "!" else emptyList()
            return if (asked.isEmpty()) "" else Integer.toHexString(asked.joinToString("\n").hashCode())
        }
}

/** What YouTube suggests that someone would rather not see. */
data class SuggestionFilter(val hideExplicit: Boolean = false, val hideAi: Boolean = true) {
    fun apply(sections: List<HomeSection>, looksAiMade: (String, String) -> Boolean): List<HomeSection> {
        if (!hideExplicit && !hideAi) return sections
        return sections
            .map { section ->
                section.copy(
                    items = section.items.filterNot { item ->
                        when (item) {
                            is HomeItem.Song -> (hideExplicit && item.track.explicit) || (hideAi && looksAiMade(item.track.title, item.track.artist))
                            is HomeItem.Collection -> hideAi && looksAiMade(item.title, item.subtitle)
                        }
                    },
                )
            }
            .filter { it.items.isNotEmpty() }
    }
}
