package app.natki.mobile

import app.natki.mobile.ui.guide.GuideProgress
import app.natki.mobile.ui.guide.GuideStep
import app.natki.mobile.ui.guide.Lesson
import app.natki.mobile.ui.guide.Place
import app.natki.mobile.ui.guide.Practice
import app.natki.mobile.ui.guide.Task
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LessonsTest {
    @Test
    fun `the player lesson is done by going through the player`() {
        val practice = Practice(Lesson.PLAYER)
        listOf(Place.LIST, Place.COVER, Place.LYRICS, Place.COVER).forEach(practice::wentTo)
        assertEquals(Task.NEXT_SONG, practice.ask)
        practice.did(Task.NEXT_SONG)
        practice.did(Task.HURRY)
        practice.wentTo(Place.QUEUE)
        // Straight from the queue is fine too
        assertEquals(Task.CLOSE_PLAYER, practice.ask)
        practice.wentTo(Place.LIST)
        assertTrue(practice.isDone)
        assertNull(practice.ask)
    }

    @Test
    fun `whoever wanders off is asked back first`() {
        val practice = Practice(Lesson.PLAYER)
        practice.wentTo(Place.COVER)
        practice.wentTo(Place.LIST)
        assertEquals(Task.OPEN_PLAYER, practice.ask)
        practice.wentTo(Place.COVER)
        assertEquals(1, practice.done)
        practice.wentTo(Place.QUEUE)
        assertEquals(Task.BACK_TO_COVER, practice.ask)
        assertEquals(1, practice.done)
    }

    @Test
    fun `a closed menu is opened again before the next choice`() {
        val practice = Practice(Lesson.SONGS)
        practice.wentTo(Place.MENU)
        practice.did(Task.DOWNLOAD)
        practice.wentTo(Place.LIST)
        assertEquals(Task.HOLD_SONG, practice.ask)
        practice.wentTo(Place.MENU)
        assertEquals(Task.ADD_TO_PLAYLIST, practice.ask)
        practice.did(Task.ADD_TO_PLAYLIST)
        practice.did(Task.PULL_SONG)
        assertTrue(practice.isDone)
    }

    @Test
    fun `something done too early does not count`() {
        val practice = Practice(Lesson.QUEUE)
        practice.did(Task.MOVE_SONG)
        assertEquals(0, practice.done)
        practice.wentTo(Place.COVER)
        practice.wentTo(Place.QUEUE)
        practice.did(Task.MOVE_SONG)
        assertTrue(practice.isDone)
    }

    /** Every lesson can be finished by doing what is asked, wherever one is when it is. */
    @Test
    fun `doing what is asked always ends`() {
        Lesson.entries.forEach { lesson ->
            Place.entries.forEach { start ->
                val practice = Practice(lesson).apply { wentTo(start) }
                var turns = 0
                while (!practice.isDone && turns++ < 30) practice.ask?.let { ask -> ask.goal?.let(practice::wentTo) ?: practice.did(ask) }
                assertTrue("$lesson from $start", practice.isDone)
            }
        }
    }

    @Test
    fun `only newcomers see the first run, and go on where they were`() {
        assertEquals(GuideStep.HELLO, GuideProgress.resume("", hasMusic = false))
        assertNull(GuideProgress.resume("", hasMusic = true))
        // The library may have come from the computer halfway
        assertEquals(GuideStep.NAME, GuideProgress.resume("NAME", hasMusic = true))
        assertNull(GuideProgress.resume(GuideProgress.DONE, hasMusic = false))
        assertEquals(GuideStep.HELLO, GuideProgress.resume("SOMETHING_OLD", hasMusic = true))
    }
}
