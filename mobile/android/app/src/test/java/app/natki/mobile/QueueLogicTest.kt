package app.natki.mobile

import app.natki.mobile.core.Track
import app.natki.mobile.playback.QueueLogic
import app.natki.mobile.playback.RepeatUiMode
import app.natki.mobile.playback.SavedQueue
import kotlin.random.Random
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class QueueLogicTest {
    private val a = Track(id = "a", title = "A", artist = "Artist")
    private val b = Track(id = "b", title = "B", artist = "Artist")
    private val c = Track(id = "c", title = "C", artist = "Artist")
    private val d = Track(id = "d", title = "D", artist = "Artist")
    private val e = Track(id = "e", title = "E", artist = "Artist")

    @Test
    fun enableAndDisableShuffleRestoresOriginalOrder() {
        val original = listOf(a, b, c, d)
        val shuffled = QueueLogic.enableShuffle(original, currentIndex = 2, random = Random(42))

        assertEquals("c", shuffled.queue.first().id)
        assertEquals(0, shuffled.currentIndex)
        assertEquals(original.size, shuffled.queue.size)
        assertEquals(original.map { it.id }.toSet(), shuffled.queue.map { it.id }.toSet())

        val restored = QueueLogic.disableShuffle(
            unshuffled = shuffled.unshuffled,
            currentTrackId = "c",
            fallbackQueue = shuffled.queue,
            fallbackIndex = shuffled.currentIndex,
        )
        assertEquals(original, restored.queue)
        assertEquals(2, restored.currentIndex)
    }

    @Test
    fun insertPlayNextAndAppendWork() {
        val nextRes = QueueLogic.insertPlayNext(listOf(a, b, c), currentIndex = 0, track = d)
        assertEquals(listOf("a", "d", "b", "c"), nextRes.queue.map { it.id })
        assertEquals(0, nextRes.currentIndex)

        val appendRes = QueueLogic.appendToQueue(nextRes.queue, nextRes.currentIndex, e)
        assertEquals(listOf("a", "d", "b", "c", "e"), appendRes.queue.map { it.id })
        assertEquals(0, appendRes.currentIndex)
    }

    @Test
    fun removeAndMoveAdjustCurrentIndex() {
        val removedBefore = QueueLogic.removeAt(listOf(a, b, c), currentIndex = 2, removeIndex = 0)
        assertEquals(listOf("b", "c"), removedBefore.queue.map { it.id })
        assertEquals(1, removedBefore.currentIndex)

        val moved = QueueLogic.moveItem(listOf(a, b, c, d), currentIndex = 1, fromIndex = 3, toIndex = 0)
        assertEquals(listOf("d", "a", "b", "c"), moved.queue.map { it.id })
        assertEquals(2, moved.currentIndex)
    }

    @Test
    fun clearUpcomingKeepsOnlyCurrentTrack() {
        val cleared = QueueLogic.clearUpcoming(listOf(a, b, c), currentIndex = 1)
        assertEquals(listOf("b"), cleared.queue.map { it.id })
        assertEquals(0, cleared.currentIndex)

        val empty = QueueLogic.clearUpcoming(emptyList(), currentIndex = -1)
        assertTrue(empty.queue.isEmpty())
    }

    @Test
    fun lateSongsJoinOnlyAQueueThatWasLeftAlone() {
        assertEquals(listOf(c, d), QueueLogic.lateSongs(listOf(a, b), listOf(a, b, c, d)))
        assertEquals(null, QueueLogic.lateSongs(listOf(b, a), listOf(a, b, c, d)))
        assertEquals(null, QueueLogic.lateSongs(listOf(a, b), listOf(a, b)))
        assertEquals(null, QueueLogic.lateSongs(emptyList(), listOf(a, b)))
    }

    @Test
    fun aRestoredSongGoesOnWhereItStoppedUnlessItWasNearlyOver() {
        val song = a.copy(durationSecs = 200)
        fun saved(positionMs: Long, track: Track = song) =
            SavedQueue(listOf(track), emptyList(), 0, positionMs, shuffle = false, repeatMode = RepeatUiMode.OFF)
        assertEquals(90_000L, saved(90_000L).startMs())
        assertEquals(0L, saved(198_000L).startMs())
        assertEquals(0L, saved(-1L).startMs())
        assertEquals(90_000L, saved(90_000L, a.copy(durationSecs = null)).startMs())
    }
}
