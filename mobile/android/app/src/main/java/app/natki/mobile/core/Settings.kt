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

data class LyricsPrefs(val size: LyricSize = LyricSize.MEDIUM, val softLines: Boolean = true)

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
