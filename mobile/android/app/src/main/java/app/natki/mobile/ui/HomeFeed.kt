package app.natki.mobile.ui

import app.natki.mobile.core.HomeSection
import app.natki.mobile.core.KeptHome
import app.natki.mobile.core.NatkiCoreClient

/** After this long what someone plays may have moved on. Growing the shelves again costs some thirty questions to YouTube. */
private const val YOURS_LAST_MS = 6L * 60 * 60 * 1000

/** The shelves of Home: first those grown from what is played here, then YouTube's own, which are the same for everyone. */
class HomeFeed(private val core: NatkiCoreClient) {
    private var kept = KeptHome()

    val sections: List<HomeSection> get() = kept.yours + kept.youtube

    /** Brings back Home as it was, so there is something to see at once and without a connection. */
    suspend fun open() {
        kept = core.keptHome()
    }

    val isYoursDue: Boolean get() = (kept.yoursAgeMs ?: Long.MAX_VALUE) >= YOURS_LAST_MS

    suspend fun loadYoutube(): Result<Unit> = core.homeFeed().map { found -> if (found.isNotEmpty()) kept = kept.copy(youtube = found) }

    /** Without an answer, or for someone who hasn't played anything yet, it stays as it was. */
    suspend fun loadYours() {
        val found = core.homeForYou().getOrNull().orEmpty()
        if (found.isNotEmpty()) kept = kept.copy(yours = found, yoursAgeMs = 0L)
    }
}
