package app.natki.mobile.playback

import app.natki.mobile.core.Track
import kotlin.random.Random

enum class SleepTimerOption(val durationMs: Long?) {
    OFF(null),
    MIN_15(15L * 60L * 1000L),
    MIN_30(30L * 60L * 1000L),
    MIN_45(45L * 60L * 1000L),
    MIN_60(60L * 60L * 1000L),
    END_OF_TRACK(null),
}

data class QueueSnapshot(
    val queue: List<Track>,
    val currentIndex: Int,
)

data class ShuffleEnableResult(
    val queue: List<Track>,
    val currentIndex: Int,
    val unshuffled: List<Track>,
)

object QueueLogic {
    /** As many as the desktop keeps ready. */
    private const val KEEP_AHEAD = 3


    /**
     * Keeps the currently playing track at index 0 and shuffles the remaining tracks,
     * preserving the original queue so disabling shuffle restores order cleanly.
     */
    fun enableShuffle(
        queue: List<Track>,
        currentIndex: Int,
        random: Random = Random.Default,
    ): ShuffleEnableResult {
        if (queue.size <= 1) {
            return ShuffleEnableResult(queue, currentIndex.coerceIn(-1, queue.lastIndex), queue)
        }
        val safeIndex = currentIndex.coerceIn(queue.indices)
        val current = queue[safeIndex]
        val rest = queue.toMutableList().also { it.removeAt(safeIndex) }
        rest.shuffle(random)
        return ShuffleEnableResult(
            queue = listOf(current) + rest,
            currentIndex = 0,
            unshuffled = queue.toList(),
        )
    }

    fun disableShuffle(
        unshuffled: List<Track>,
        currentTrackId: String?,
        fallbackQueue: List<Track>,
        fallbackIndex: Int,
    ): QueueSnapshot {
        if (unshuffled.isEmpty()) {
            return QueueSnapshot(fallbackQueue, fallbackIndex)
        }
        val restoredIndex = if (currentTrackId != null) {
            unshuffled.indexOfFirst { it.id == currentTrackId }.takeIf { it >= 0 } ?: 0
        } else {
            -1
        }
        return QueueSnapshot(queue = unshuffled.toList(), currentIndex = restoredIndex)
    }

    fun insertPlayNext(
        queue: List<Track>,
        currentIndex: Int,
        track: Track,
    ): QueueSnapshot {
        if (queue.isEmpty() || currentIndex !in queue.indices) {
            return QueueSnapshot(queue = listOf(track), currentIndex = 0)
        }
        val mutable = queue.toMutableList()
        mutable.add(currentIndex + 1, track)
        return QueueSnapshot(queue = mutable, currentIndex = currentIndex)
    }

    fun appendToQueue(
        queue: List<Track>,
        currentIndex: Int,
        track: Track,
    ): QueueSnapshot {
        if (queue.isEmpty()) {
            return QueueSnapshot(queue = listOf(track), currentIndex = 0)
        }
        return QueueSnapshot(queue = queue + track, currentIndex = currentIndex.coerceIn(queue.indices))
    }

    /**
     * Adds what a long playlist loaded after it began playing. Null when [playing] is no longer the
     * start of [whole], because the user has changed the queue since and it is theirs now.
     */
    fun lateSongs(playing: List<Track>, whole: List<Track>): List<Track>? {
        if (playing.isEmpty() || whole.size <= playing.size) return null
        return whole.drop(playing.size).takeIf { whole.subList(0, playing.size) == playing }
    }

    /** Whether songs like these should join before the queue runs out. */
    fun runsLow(queueSize: Int, currentIndex: Int): Boolean = currentIndex >= 0 && queueSize <= currentIndex + KEEP_AHEAD

    /** What of [found] can join [queue], nothing twice. */
    fun newSongs(queue: List<Track>, found: List<Track>): List<Track> {
        val known = queue.mapTo(HashSet()) { it.id }
        return found.filter { known.add(it.id) }
    }

    fun removeAt(
        queue: List<Track>,
        currentIndex: Int,
        removeIndex: Int,
    ): QueueSnapshot {
        if (removeIndex !in queue.indices) {
            return QueueSnapshot(queue, currentIndex)
        }
        val mutable = queue.toMutableList().also { it.removeAt(removeIndex) }
        if (mutable.isEmpty()) {
            return QueueSnapshot(emptyList(), -1)
        }
        val nextIndex = when {
            removeIndex < currentIndex -> currentIndex - 1
            removeIndex == currentIndex -> currentIndex.coerceAtMost(mutable.lastIndex)
            else -> currentIndex
        }
        return QueueSnapshot(mutable, nextIndex)
    }

    fun moveItem(
        queue: List<Track>,
        currentIndex: Int,
        fromIndex: Int,
        toIndex: Int,
    ): QueueSnapshot {
        if (fromIndex !in queue.indices || toIndex !in queue.indices || fromIndex == toIndex) {
            return QueueSnapshot(queue, currentIndex)
        }
        val mutable = queue.toMutableList()
        val moved = mutable.removeAt(fromIndex)
        mutable.add(toIndex, moved)
        val nextCurrent = when {
            currentIndex == fromIndex -> toIndex
            fromIndex < currentIndex && toIndex >= currentIndex -> currentIndex - 1
            fromIndex > currentIndex && toIndex <= currentIndex -> currentIndex + 1
            else -> currentIndex
        }
        return QueueSnapshot(mutable, nextCurrent)
    }

    fun clearUpcoming(
        queue: List<Track>,
        currentIndex: Int,
    ): QueueSnapshot {
        if (queue.isEmpty() || currentIndex !in queue.indices) {
            return QueueSnapshot(emptyList(), -1)
        }
        return QueueSnapshot(queue = listOf(queue[currentIndex]), currentIndex = 0)
    }
}
