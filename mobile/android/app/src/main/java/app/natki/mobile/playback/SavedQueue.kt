package app.natki.mobile.playback

import app.natki.mobile.core.Track

/** What is needed to go on listening after the system closed the app. */
data class SavedQueue(
    val queue: List<Track>,
    /** The order before shuffling, empty when shuffle is off. */
    val unshuffled: List<Track>,
    val currentIndex: Int,
    val positionMs: Long,
    val shuffle: Boolean,
    val repeatMode: RepeatUiMode,
) {
    /** A song that was all but over starts again instead of ending at once. */
    fun startMs(): Long {
        val lengthMs = (queue.getOrNull(currentIndex)?.durationSecs ?: 0L) * 1000L
        return if (positionMs < 0L || (lengthMs > 0L && positionMs > lengthMs - NEARLY_OVER_MS)) 0L else positionMs
    }

    private companion object {
        const val NEARLY_OVER_MS = 5_000L
    }
}
