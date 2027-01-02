package app.natki.mobile

import app.natki.mobile.ui.components.pulledTo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class RowPullTest {
    @Test
    fun `a row stays under the finger until it does something`() {
        assertEquals(40f, pulledTo(40f, 100f), 0f)
        assertEquals(-100f, pulledTo(-100f, 100f), 0f)
    }

    @Test
    fun `from there on it gives way slowly, the same to both sides`() {
        val far = pulledTo(300f, 100f)
        assertTrue(far > 100f && far < 160f)
        assertEquals(-far, pulledTo(-300f, 100f), 0.001f)
    }
}
