package app.natki.mobile.ui.theme

import org.junit.Assert.assertEquals
import org.junit.Test

class FormattersTest {
    @Test
    fun formatsMinutesAndSeconds() {
        assertEquals("0:00", formatDurationMs(0L))
        assertEquals("0:00", formatDurationMs(-500L))
        assertEquals("0:09", formatDurationMs(9_000L))
        assertEquals("3:05", formatDurationMs(185_000L))
    }

    @Test
    fun formatsHoursMinutesAndSeconds() {
        assertEquals("1:02:03", formatDurationMs(3_723_000L))
    }
}
