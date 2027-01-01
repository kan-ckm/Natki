package app.natki.mobile

import app.natki.mobile.playback.BeatMeter
import kotlin.math.PI
import kotlin.math.exp
import kotlin.math.sin
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class BeatTest {
    private val meter = BeatMeter()

    private fun play(seconds: Float, sound: (Float) -> Float) {
        for (i in 0 until (seconds * RATE).toInt()) meter.hear(sound(i / RATE.toFloat()), i * 1_000_000L / RATE, RATE)
        meter.heard(0, 0)
    }

    private fun at(seconds: Float) = meter.at((seconds * 1e9f).toLong())

    /** Twice a second, as a bass drum does. */
    private fun drum(t: Float): Float = (t % 0.5f).let { sin(2 * PI.toFloat() * 60 * it) * exp(-it * 18) * 0.6f }

    @Test
    fun itHitsWithTheDrumAndRestsBetween() {
        play(4f, ::drum)
        for (beat in listOf(2f, 2.5f, 3f)) {
            assertTrue("on the beat at $beat: ${at(beat + 0.05f)}", at(beat + 0.05f) > 0.5f)
            assertTrue("before the next one: ${at(beat + 0.45f)}", at(beat + 0.45f) < 0.2f)
        }
    }

    @Test
    fun aQuietSongBeatsAsMuchAsALoudOne() {
        play(4f) { drum(it) * 0.35f }
        assertTrue("${at(2.55f)}", at(2.55f) > 0.5f)
    }

    @Test
    fun voicesLongNotesAndSilenceAreNoBeat() {
        play(4f) { sin(2 * PI.toFloat() * 1_500 * it) * 0.6f }
        assertTrue("a voice: ${at(3f)}", at(3f) < 0.1f)
        meter.forget()
        play(4f) { sin(2 * PI.toFloat() * 55 * it) * 0.6f }
        assertTrue("a long note: ${at(3.5f)}", at(3.5f) < 0.15f)
        meter.forget()
        play(1f) { 0f }
        assertEquals(0f, at(0.5f))
    }

    @Test
    fun nothingIsLeftOfWhatWasNeverHeardOrIsLongGone() {
        assertEquals(0f, at(1f))
        play(2f, ::drum)
        assertEquals("not handed over yet", 0f, at(3f))
        assertEquals("another round of what is kept", 0f, at(1.55f + 5.12f))
        meter.forget()
        assertEquals(0f, at(1.55f))
    }

    private companion object {
        const val RATE = 44_100
    }
}
