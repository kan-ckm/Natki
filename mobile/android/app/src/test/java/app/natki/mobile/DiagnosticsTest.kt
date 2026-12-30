package app.natki.mobile

import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.LogLevel
import app.natki.mobile.diag.LogRingBuffer
import app.natki.mobile.diag.LogSanitizer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DiagnosticsTest {
    @Test
    fun sanitizerRedactsSecretsAndKeepsSafeText() {
        val raw = """
            Authorization: Bearer secretToken123456
            X-Natki-Auth: v2 dev1 123456 nonce sighex
            Cookie: SAPISID=abc123; sp_dc=xyz999
            https://alice:hunter2@example.com/music?id=1&sig=longSignature98765&keep=ok
            resolveStream abc123 (OPUS 160kbps), 210ms
        """.trimIndent()

        val cleaned = LogSanitizer.sanitize(raw)
        assertFalse(cleaned.contains("secretToken123456"))
        assertFalse(cleaned.contains("sighex"))
        assertFalse(cleaned.contains("abc123;"))
        assertFalse(cleaned.contains("xyz999"))
        assertFalse(cleaned.contains("alice:hunter2"))
        assertFalse(cleaned.contains("longSignature98765"))
        assertTrue(cleaned.contains("keep=ok"))
        assertTrue(cleaned.contains("resolveStream abc123 (OPUS 160kbps), 210ms"))
    }

    @Test
    fun ringBufferCapsCapacityAndFiltersProperly() {
        val buffer = LogRingBuffer(maxEntries = 3)
        buffer.add("00:00:01.000", LogLevel.INFO, LogCategory.APP, "start")
        buffer.add("00:00:02.000", LogLevel.INFO, LogCategory.CORE, "search")
        buffer.add("00:00:03.000", LogLevel.ERROR, LogCategory.PLAYBACK, "error")
        buffer.add("00:00:04.000", LogLevel.WARN, LogCategory.UPDATE, "warn")

        val snap = buffer.snapshot()
        assertEquals(3, snap.size)
        assertEquals("search", snap.first().message)
        assertEquals("warn", snap.last().message)

        val errors = LogRingBuffer.filter(snap, errorsOnly = true)
        assertEquals(1, errors.size)
        assertEquals(LogCategory.PLAYBACK, errors.first().category)

        val coreOnly = LogRingBuffer.filter(snap, category = LogCategory.CORE)
        assertEquals(1, coreOnly.size)
        assertEquals("search", coreOnly.first().message)
    }
}
