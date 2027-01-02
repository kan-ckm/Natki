package app.natki.mobile.core

/** When a moving picture may take the cover's place: the song's music video, or a short clip made for its cover. Both cost data and battery. */
enum class VideoUse { OFF, WIFI, ALWAYS }

/** The player's picture: a card, or up to the edges of the screen and melting into it. The desktop has the same two. */
enum class PlayerLook { SQUARE, EDGE }

/** How one song follows the other, how loud they are and what is seen with them. Starts out as the desktop does, but for the video. */
data class PlaybackPrefs(
    val autoplay: Boolean = true,
    val evenVolume: Boolean = true,
    val skipSilence: Boolean = false,
    val skipFailed: Boolean = true,
    val beat: Boolean = true,
    val movingCover: VideoUse = VideoUse.WIFI,
    val video: VideoUse = VideoUse.OFF,
    val look: PlayerLook = PlayerLook.SQUARE,
    val sound: SoundPrefs = SoundPrefs(),
    /** Sounds kept under a name. */
    val mixes: List<SoundMix> = emptyList(),
    /** How long a song runs into the next one, zero for not at all. */
    val crossfadeSecs: Int = 0,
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
    /** How lines in other letters are read, under them. */
    val readings: Boolean = true,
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
    fun apply(sections: List<HomeSection>, looksAiMade: (String, String) -> Boolean, unwanted: Unwanted = Unwanted()): List<HomeSection> {
        if (!hideExplicit && !hideAi && unwanted.isEmpty) return sections
        return sections
            .map { section ->
                section.copy(
                    items = section.items.filterNot { item ->
                        when (item) {
                            is HomeItem.Song -> unwanted.has(item.track) || (hideExplicit && item.track.explicit) || (hideAi && looksAiMade(item.track.title, item.track.artist))
                            is HomeItem.Collection -> hideAi && looksAiMade(item.title, item.subtitle)
                            is HomeItem.Artist -> unwanted.hasArtist(item.name) || (hideAi && looksAiMade(item.name, ""))
                        }
                    },
                )
            }
            .filter { it.items.isNotEmpty() }
    }
}
