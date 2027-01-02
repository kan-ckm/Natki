package app.natki.mobile

import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor
import androidx.media3.common.audio.AudioProcessor.AudioFormat
import app.natki.mobile.core.EqPrefs
import app.natki.mobile.core.EqPreset
import app.natki.mobile.core.SongTuning
import app.natki.mobile.core.SoundPrefs
import app.natki.mobile.playback.EqCurve
import app.natki.mobile.playback.Fade
import app.natki.mobile.playback.SoundControl
import app.natki.mobile.playback.SoundShaper
import app.natki.mobile.ui.label
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.log10
import kotlin.math.sin
import kotlin.math.sqrt
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SoundTest {
    private val control = SoundControl()
    private val fade = Fade()
    private val shaper = SoundShaper(control, fade)

    private fun start() {
        shaper.configure(AudioFormat(RATE, 2, C.ENCODING_PCM_16BIT))
        shaper.flush()
    }

    /** One second of a tone on both sides, and what becomes of it. */
    private fun tone(hz: Int, peak: Int = 8_000) = ShortArray(RATE * 2) { (sin(2 * PI * hz * (it / 2) / RATE) * peak).toInt().toShort() }

    private fun pass(sound: ShortArray): ShortArray {
        val input = ByteBuffer.allocateDirect(sound.size * 2).order(ByteOrder.nativeOrder())
        sound.forEach(input::putShort)
        input.flip()
        shaper.queueInput(input)
        val output = shaper.output
        return ShortArray(output.remaining() / 2) { output.getShort() }
    }

    private fun ShortArray.loudness(): Double = sqrt(drop(size / 2).sumOf { it.toDouble() * it } / (size / 2))

    private fun gain(hz: Int): Double = tone(hz).let { 20 * log10(pass(it).loudness() / it.loudness()) }

    @Test
    fun nothingIsTouchedWhileItIsOffOrFlat() {
        start()
        val sound = tone(440)
        assertArrayEquals(sound, pass(sound))
        control.prefs = SoundPrefs(eq = EqPrefs(isOn = true))
        assertArrayEquals(sound, pass(sound))
    }

    @Test
    fun theEmptyBufferOfTheChainIsNoSound() {
        start()
        shaper.queueInput(AudioProcessor.EMPTY_BUFFER)
        assertTrue(!shaper.output.hasRemaining())
        val sound = tone(440)
        assertArrayEquals(sound, pass(sound))
    }

    @Test
    fun whatIsHeardIsWhatTheCurveShows() {
        control.prefs = SoundPrefs(eq = EqPrefs(true, EqPreset.BASS.gains))
        val curve = EqCurve(EqPreset.BASS.gains)
        for (hz in listOf(40, 230, 1_000, 6_000)) {
            start()
            assertEquals("$hz Hz", curve.at(hz.toFloat()) - curve.loudest.toDouble(), gain(hz), 0.1)
        }
        assertTrue("bass is louder than the voice", curve.at(40f) > curve.at(1_000f) + 4)
    }

    @Test
    fun noPresetMakesALoudSongClip() {
        for (preset in EqPreset.entries) {
            control.prefs = SoundPrefs(eq = EqPrefs(true, preset.gains))
            for (hz in listOf(50, 900, 12_000)) {
                start()
                assertTrue("$preset at $hz", pass(tone(hz, 32_000)).drop(RATE).none { it >= Short.MAX_VALUE || it <= Short.MIN_VALUE })
            }
        }
    }

    @Test
    fun turningItOnDoesNotClick() {
        start()
        val quiet = tone(100)
        pass(quiet)
        control.prefs = SoundPrefs(eq = EqPrefs(true, EqPreset.LATE_NIGHT.gains))
        val sound = pass(quiet)
        val most = (2 until sound.size step 2).maxOf { kotlin.math.abs(sound[it] - sound[it - 2]) }
        assertTrue("$most", most < 200)
    }

    @Test
    fun twoSongsRunningIntoEachOtherStayAsLoudAsOne() {
        val down = Fade().apply { down(1f) }
        val up = Fade().apply { up(1f) }
        repeat(100) {
            val out = down.next(100)
            val into = up.next(100)
            assertEquals(1f, out * out + into * into, 0.001f)
        }
        assertEquals("gone for good", 0f, down.next(100))
        assertEquals(1f, up.next(100))
        assertTrue(!up.isRunning)
    }

    @Test
    fun aSongSaysHowItDiffers() {
        assertNull(SongTuning().label())
        assertEquals("1.25×", SongTuning(speed = 1.25f).label())
        assertEquals("0.85× · -2", SongTuning(0.85f, -2f).label())
        assertEquals("+0.5", SongTuning(semitones = 0.5f).label())
    }

    private companion object {
        const val RATE = 48_000
    }
}
