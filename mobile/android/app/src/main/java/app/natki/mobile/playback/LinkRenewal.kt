package app.natki.mobile.playback

/** Lets a song that lost its link get a new one by itself, but not over and over when that doesn't help. */
class LinkRenewal(private val elapsedMs: () -> Long) {
    private var trackId: String? = null
    private var renewedAt = 0L

    fun allow(trackId: String): Boolean {
        val now = elapsedMs()
        if (trackId == this.trackId && now - renewedAt < MIN_GAP_MS) return false
        this.trackId = trackId
        renewedAt = now
        return true
    }

    private companion object {
        const val MIN_GAP_MS = 60_000L
    }
}
