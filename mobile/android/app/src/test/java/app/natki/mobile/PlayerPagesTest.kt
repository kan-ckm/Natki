package app.natki.mobile

import app.natki.mobile.ui.PlayerPages
import app.natki.mobile.ui.PlayerPanel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PlayerPagesTest {
    @Test
    fun everyWayLeadsWhereItLies() {
        assertEquals(PlayerPanel.QUEUE, PlayerPanel.COVER.beside(0f, -1f))
        assertNull("Down closes the player, sideways changes the song", PlayerPanel.COVER.beside(0f, 1f) ?: PlayerPanel.COVER.beside(1f, 0f))
        assertEquals(PlayerPanel.QUEUE, PlayerPanel.LYRICS.beside(-1f, 0f))
        assertEquals(PlayerPanel.LYRICS, PlayerPanel.QUEUE.beside(1f, 0f))
        assertEquals(PlayerPanel.COVER, PlayerPanel.LYRICS.beside(0f, 1f))
        assertEquals(PlayerPanel.COVER, PlayerPanel.QUEUE.beside(0f, 1f))
        assertNull("Nothing lies beyond either end", PlayerPanel.LYRICS.beside(1f, 0f) ?: PlayerPanel.QUEUE.beside(-1f, 0f))
    }

    @Test
    fun aPageTurnsWhenItIsMeantTo() {
        fun turns(moved: Float, velocity: Float) = PlayerPages.turns(moved, velocity, flick = 500f, far = 64f)
        assertTrue("Pulled far enough, slowly", turns(-70f, 0f))
        assertTrue("A short flick", turns(-20f, -900f))
        assertFalse("Only touched", turns(-20f, 0f))
        assertFalse("A twitch", turns(-5f, -900f))
        assertFalse("Thrown back again", turns(-90f, 900f))
    }

    @Test
    fun togglingAPanelFoldsBackToTheCover() {
        assertEquals(PlayerPanel.LYRICS, PlayerPanel.COVER.toggle(PlayerPanel.LYRICS))
        assertEquals(PlayerPanel.COVER, PlayerPanel.LYRICS.toggle(PlayerPanel.LYRICS))
        assertEquals(PlayerPanel.QUEUE, PlayerPanel.LYRICS.toggle(PlayerPanel.QUEUE))
        assertEquals(PlayerPanel.COVER, PlayerPanel.QUEUE.toggle(PlayerPanel.QUEUE))
    }
}
