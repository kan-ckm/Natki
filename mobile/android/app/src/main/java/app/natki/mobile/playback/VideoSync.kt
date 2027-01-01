package app.natki.mobile.playback

import kotlin.math.abs

/** What a silent video has to do to stay beside its song. */
sealed interface VideoMove {
    data class Play(val speed: Float) : VideoMove
    data class Jump(val toMs: Long) : VideoMove
    /** It can't keep up, as over a slow connection. */
    data object GiveUp : VideoMove
}

/** The song always leads. A little off is made up for by playing faster or slower, which nobody sees, more by jumping. */
class VideoSync(private val now: () -> Long) {
    private var songMs = 0L
    private var askedAt: Long? = null
    private var jumpedAt: Long? = null
    private var late = 0

    fun next(song: Long, video: Long): VideoMove {
        val at = now()
        val wasSought = askedAt?.let { abs(song - songMs - (at - it)) > SOUGHT_MS } ?: false
        songMs = song
        askedAt = at
        if (wasSought) {
            late = 0
            jumpedAt = null
        }
        val behind = song - video
        if (abs(behind) <= JUMP_MS) return VideoMove.Play(if (abs(behind) < CLOSE_MS) 1f else 1f + (behind / 2_000f).coerceIn(-0.25f, 0.25f))
        // The one before may still be loading
        jumpedAt?.let { if (at - it < REST_MS) return VideoMove.Play(1f) }
        if (!wasSought && ++late > MOST_LATE) return VideoMove.GiveUp
        jumpedAt = at
        return VideoMove.Jump(song + LEAD_MS)
    }

    companion object {
        /** About how long a jump takes until the picture moves again. */
        const val LEAD_MS = 400L
        private const val CLOSE_MS = 40L
        private const val JUMP_MS = 1_200L
        private const val SOUGHT_MS = 700L
        private const val REST_MS = 4_000L
        private const val MOST_LATE = 4
    }
}
