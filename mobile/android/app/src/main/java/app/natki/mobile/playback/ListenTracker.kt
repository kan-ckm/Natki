package app.natki.mobile.playback

import app.natki.mobile.core.Track

/** Measures how long a song was really heard, so stats can tell a listen from a skip. */
class ListenTracker(private val elapsedMs: () -> Long) {
    data class Listen(val track: Track, val startedAtMs: Long, val listenedMs: Long)

    private var track: Track? = null
    private var startedAtMs = 0L
    private var heardMs = 0L
    private var playingSince: Long? = null

    fun start(track: Track, startedAtMs: Long, isPlaying: Boolean) {
        this.track = track
        this.startedAtMs = startedAtMs
        heardMs = 0L
        playingSince = if (isPlaying) elapsedMs() else null
    }

    fun setPlaying(isPlaying: Boolean) {
        val since = playingSince
        if (isPlaying) {
            if (since == null) playingSince = elapsedMs()
        } else if (since != null) {
            heardMs += elapsedMs() - since
            playingSince = null
        }
    }

    fun finish(): Listen? {
        val current = track ?: return null
        setPlaying(false)
        track = null
        return Listen(current, startedAtMs, heardMs)
    }
}

/** Same rule as natki-pc: left within 30 s and before halfway, ignoring unheard songs and short intros. */
fun isSkip(durationSecs: Long?, listenedMs: Long, reachedEnd: Boolean = false): Boolean {
    // Seeking ahead leaves little listening time, yet the song was not abandoned
    if (reachedEnd) return false
    val durationMs = (durationSecs ?: 0L) * 1000L
    if (listenedMs < 300L || durationMs in 1L until 40_000L) return false
    return listenedMs < 30_000L && (durationMs <= 0L || listenedMs < durationMs / 2)
}
