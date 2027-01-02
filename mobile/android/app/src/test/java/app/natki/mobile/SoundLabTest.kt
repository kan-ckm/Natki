package app.natki.mobile

import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor.AudioFormat
import app.natki.mobile.core.Crossfeed
import app.natki.mobile.core.EqPrefs
import app.natki.mobile.core.EqPreset
import app.natki.mobile.core.LoudnessPrefs
import app.natki.mobile.core.OrbitPrefs
import app.natki.mobile.core.OrbitPreset
import app.natki.mobile.core.RoomPrefs
import app.natki.mobile.core.RoomPreset
import app.natki.mobile.core.SoundPrefs
import app.natki.mobile.core.StereoPrefs
import app.natki.mobile.core.numbers
import app.natki.mobile.core.soundOf
import app.natki.mobile.playback.BeatMeter
import app.natki.mobile.playback.Fade
import app.natki.mobile.playback.SoundControl
import app.natki.mobile.playback.SoundShaper
import app.natki.mobile.playback.SpectrumMeter
import app.natki.mobile.ui.onStep
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.log10
import kotlin.math.sin
import kotlin.math.sqrt
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SoundLabTest {
    private val control = SoundControl()
    private val shaper = SoundShaper(control, Fade())

    private fun start(prefs: SoundPrefs = control.prefs, channels: Int = 2) {
        control.prefs = prefs
        shaper.configure(AudioFormat(RATE, channels, C.ENCODING_PCM_16BIT))
        shaper.flush()
    }

    /** Left and right in turn, handed over the way a player does, twenty milliseconds at a time. */
    private fun pass(sound: ShortArray, piece: Int = 1_920): ShortArray {
        val out = ArrayList<Short>(sound.size)
        for (from in sound.indices step piece) {
            val count = minOf(piece, sound.size - from)
            val input = ByteBuffer.allocateDirect(count * 2).order(ByteOrder.nativeOrder())
            for (i in from until from + count) input.putShort(sound[i])
            input.flip()
            shaper.queueInput(input)
            val output = shaper.output
            while (output.hasRemaining()) out += output.getShort()
        }
        return out.toShortArray()
    }

    private fun tone(hz: Int, secs: Float = 1f, left: Int = 8_000, right: Int = left) =
        ShortArray((RATE * secs).toInt() * 2) { (sin(2 * PI * hz * (it / 2) / RATE) * if (it % 2 == 0) left else right).toInt().toShort() }

    private fun ShortArray.side(side: Int, from: Float = 0f, to: Float = 1f): Double {
        val frames = (size / 2 * from).toInt() until (size / 2 * to).toInt()
        return sqrt(frames.sumOf { this[it * 2 + side].toDouble().let { s -> s * s } } / frames.count())
    }

    private fun db(a: Double, b: Double) = 20 * log10(a / b)

    private fun ShortArray.biggestStep() = (2 until size).maxOf { abs(this[it] - this[it - 2]) }

    private val everything = SoundPrefs(
        EqPrefs(true, EqPreset.V_SHAPE.gains),
        OrbitPreset.EXTREME.prefs,
        RoomPreset.DREAMY.prefs,
        StereoPrefs(Crossfeed.STRONG, width = 2f, balance = 0.5f, monoBassHz = 300f),
        LoudnessPrefs(true, 6f, 1f),
    )

    @Test
    fun theSongGoesRoundTheHead() {
        // One turn in two seconds: right first, then left
        start(SoundPrefs(orbit = OrbitPrefs(true, turnsPerSec = 0.5f, depth = 1f, room = 0f)))
        val sound = pass(tone(440, secs = 2f))
        assertTrue("right at a quarter", sound.side(1, 0.22f, 0.28f) > sound.side(0, 0.22f, 0.28f) * 10)
        assertTrue("left at three", sound.side(0, 0.72f, 0.78f) > sound.side(1, 0.72f, 0.78f) * 10)
        assertEquals("in the middle halfway", 0.0, db(sound.side(0, 0.49f, 0.51f), sound.side(1, 0.49f, 0.51f)), 0.7)
        assertEquals("one whole turn", 0.0, (shaper.turn + 0.5).mod(1.0) - 0.5, 0.001)
    }

    @Test
    fun allOfItTogetherNeverClipsOrBreaks() {
        start(everything)
        val sound = pass(tone(97, secs = 2f, left = 32_000))
        assertTrue(sound.none { it == Short.MAX_VALUE || it == Short.MIN_VALUE })
        assertTrue("still a song", sound.side(0, 0.5f) + sound.side(1, 0.5f) > 3_000)
    }

    @Test
    fun whatWasTurnedOffLeavesNothingBehind() {
        start(everything)
        pass(tone(440))
        control.prefs = everything.allOff()
        // It fades out, and so does what the limiter held down
        pass(tone(440, secs = 3f, left = 4_000))
        val sound = tone(440)
        assertArrayEquals(sound, pass(sound))
    }

    @Test
    fun turningAnythingOnOrOffDoesNotClick() {
        val quiet = tone(100, left = 6_000)
        val own = quiet.biggestStep()
        val ways = listOf(
            SoundPrefs(orbit = OrbitPrefs(true)),
            SoundPrefs(room = RoomPreset.HALL.prefs),
            SoundPrefs(stereo = StereoPrefs(Crossfeed.STRONG, 0.2f, 1f, 200f)),
            SoundPrefs(stereo = StereoPrefs(mono = true, isSwapped = true)),
            SoundPrefs(loudness = LoudnessPrefs(true, 0f, 0.3f)),
        )
        for (way in ways) {
            start(SoundPrefs())
            pass(quiet)
            control.prefs = way
            assertTrue("$way on", pass(quiet).biggestStep() < own * 4)
            control.prefs = SoundPrefs()
            assertTrue("$way off", pass(quiet).biggestStep() < own * 4)
        }
    }

    @Test
    fun aRoomEchoesAndForgets() {
        start(SoundPrefs(room = RoomPreset.CATHEDRAL.prefs))
        pass(tone(440, secs = 0.5f))
        val silence = ShortArray(RATE)
        assertTrue("it rings on", pass(silence).side(0) > 50)
        control.prefs = SoundPrefs()
        pass(silence)
        control.prefs = SoundPrefs(room = RoomPreset.CATHEDRAL.prefs)
        assertEquals("an old echo is gone", 0.0, pass(silence).side(0), 1.0)
    }

    @Test
    fun theSidesDoWhatTheyAreTold() {
        val leftOnly = tone(440, left = 8_000, right = 0)
        start(SoundPrefs(stereo = StereoPrefs(mono = true)))
        pass(leftOnly).let { assertEquals("mono", it.side(0, 0.2f), it.side(1, 0.2f), 1.0) }
        start(SoundPrefs(stereo = StereoPrefs(isSwapped = true)))
        pass(leftOnly).let { assertEquals("swapped", 0.0, it.side(0, 0.2f), 1.0) }
        start(SoundPrefs(stereo = StereoPrefs(balance = -1f)))
        pass(tone(440)).let { assertEquals("only left", 0.0, it.side(1, 0.2f), 1.0) }
        start(SoundPrefs(stereo = StereoPrefs(Crossfeed.STRONG)))
        pass(leftOnly).let { assertTrue("some of it crosses", db(it.side(1, 0.2f), it.side(0, 0.2f)) in -20.0..-3.0) }
        // Deep notes come to the middle, voices stay
        start(SoundPrefs(stereo = StereoPrefs(monoBassHz = 200f)))
        pass(tone(40, right = 0)).let { assertEquals("bass", 0.0, db(it.side(0, 0.3f), it.side(1, 0.3f)), 1.5) }
        start()
        pass(tone(4_000, right = 0)).let { assertTrue("voice", db(it.side(1, 0.3f), it.side(0, 0.3f)) < -20) }
    }

    @Test
    fun quietPartsComeCloserToLoudOnes() {
        val prefs = SoundPrefs(loudness = LoudnessPrefs(true, 0f, 0.6f))
        fun gain(peak: Int): Double {
            start(prefs)
            val sound = tone(440, left = peak)
            return db(pass(sound).side(0, 0.6f), sound.side(0, 0.6f))
        }
        assertTrue(gain(500) > gain(25_000) + 5)
    }

    @Test
    fun aSingleChannelIsLeftAsItIs() {
        start(SoundPrefs(orbit = OrbitPrefs(true), room = RoomPrefs(true)), channels = 1)
        val sound = tone(440)
        assertArrayEquals(sound, pass(sound))
    }

    @Test
    fun itIsFarFasterThanTheSong() {
        start(everything)
        pass(tone(440, secs = 3f))
        val sound = tone(440, secs = 5f)
        val began = System.nanoTime()
        pass(sound)
        val share = (System.nanoTime() - began) / 5e9
        println("Audio Lab with everything on takes ${"%.2f".format(share * 100)}% of the time")
        assertTrue("$share", share < 0.2)
    }

    @Test
    fun theSpectrumShowsWhereTheSongIs() {
        val meter = SpectrumMeter()
        val heard = FloatArray(SpectrumMeter.BARS)
        assertTrue(!meter.at(0, heard))
        for (frame in 0 until RATE / 2) meter.hear(sin(2 * PI * 1_000 * frame / RATE).toFloat() * 0.5f, frame * 1_000_000L / RATE, RATE)
        assertTrue(meter.at(450_000, heard))
        val loudest = heard.indices.maxBy { heard[it] }
        assertEquals(1_000f, EqPrefs.hzAt((loudest + 0.5f) / SpectrumMeter.BARS), 250f)
        assertTrue("deep notes are silent", heard[1] < 0.2f)
        meter.forget()
        assertTrue(!meter.at(450_000, heard))
    }

    @Test
    fun theyAreDrawnWhereTheyAreHeard() {
        val meter = BeatMeter()
        assertNull(meter.turnAt(0))
        // At ten seconds of the song it was a quarter round, and now twelve are heard
        meter.turned(0.25, 0.1f, 10_000_000)
        meter.heard(12_000_000, 5_000_000_000)
        assertEquals(0.45f, meter.turnAt(5_000_000_000)!!, 0.001f)
        meter.turned(0.25, 0f, 10_000_000)
        assertNull(meter.turnAt(5_000_000_000))
    }

    @Test
    fun settingsAreKept() {
        val kept = everything.copy(stereo = everything.stereo.copy(mono = true, isSwapped = true))
        assertEquals(kept, soundOf(kept.numbers()::get))
        assertEquals(SoundPrefs(), soundOf { null })
        assertEquals("not what it was made for", SoundPrefs(), soundOf { "1 NaN oops" })
        assertEquals(0.5f, soundOf { if (it == "lab_orbit") "1 90 0.5 0.5" else null }.orbit.turnsPerSec)
    }

    @Test
    fun aSliderFindsTheReadyMadeOnesAgain() {
        for (preset in RoomPreset.entries) with(preset.prefs) { listOf(mix, size, damping, wet, width).forEach { assertEquals(it, (it + 0.003f).onStep(0.01f)) } }
        for (preset in OrbitPreset.entries) with(preset.prefs) { listOf(turnsPerSec, depth, room).forEach { assertEquals(it, (it - 0.003f).onStep(0.01f)) } }
        assertEquals(180f, 177f.onStep(10f))
        assertEquals(1.3f, 1.31f.onStep(0.02f).onStep(0.1f))
    }

    @Test
    fun theKnobsStandWhereTheirNotesAre() {
        EqPrefs.BANDS.forEachIndexed { band, hz -> assertEquals(hz.toFloat(), EqPrefs.hzAt((band + 0.5f) / EqPrefs.BANDS.size), hz * 0.01f) }
    }

    private companion object {
        const val RATE = 48_000
    }
}
