package app.natki.mobile

import app.natki.mobile.playback.LinkRenewal
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LinkRenewalTest {
    private var clock = 5_000L
    private val renewal = LinkRenewal { clock }

    @Test
    fun aSongThatKeepsFailingIsNotRenewedForever() {
        assertTrue(renewal.allow("a"))
        clock += 10_000L
        assertFalse(renewal.allow("a"))
        assertTrue("Another song has its own link", renewal.allow("b"))
    }

    @Test
    fun aLinkThatRunsOutMuchLaterIsRenewedAgain() {
        assertTrue(renewal.allow("a"))
        clock += 6 * 3_600_000L
        assertTrue(renewal.allow("a"))
    }
}
