package app.natki.mobile.playback

import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor
import androidx.media3.common.audio.BaseAudioProcessor
import androidx.media3.common.util.UnstableApi
import app.natki.mobile.core.EqPrefs
import app.natki.mobile.core.SoundPrefs
import java.nio.ByteBuffer
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.pow
import kotlin.math.sin

/** What the listener has set. Every player asks it while it works, so a change is heard right away. */
class SoundControl {
    @Volatile
    var prefs = SoundPrefs()
}

/** Comes up at the beginning or goes down at the end, when two songs run into each other. */
class Fade {
    private class Way(val seconds: Float, val isUp: Boolean)

    @Volatile
    private var way: Way? = null
    private var running: Way? = null
    private var frames = 0L

    fun up(seconds: Float) {
        way = Way(seconds, isUp = true)
    }

    fun down(seconds: Float) {
        way = Way(seconds, isUp = false)
    }

    /** How much of the next frame is heard. Together the two songs stay as loud as one. */
    fun next(rate: Int): Float {
        val way = way ?: return 1f
        if (way !== running) {
            running = way
            frames = 0
        }
        val done = frames++ / (way.seconds * rate)
        if (done < 1f) return sin((if (way.isUp) done else 1f - done) * PI.toFloat() / 2f)
        return if (way.isUp) 1f.also { this.way = null } else 0f
    }

    val isRunning get() = way != null
}

/** Shapes the sound on its way to the speaker. It passes through untouched as long as nothing is set. */
@OptIn(UnstableApi::class)
class SoundShaper(private val control: SoundControl, private val fade: Fade) : BaseAudioProcessor() {
    private var seen: EqPrefs? = null
    private var filters: Array<EqFilter> = emptyArray()
    private var kept = FloatArray(0)

    /** All of it together, and how far it has come in: turning it on or off in one step would click. */
    private var level = 1f
    private var wet = 0f
    private var wetTo = 0f
    private var step = 0f

    private val lab = SoundLab()
    private val limiter = Limiter()

    /** Used again for every stretch, and only made anew for a longer one. */
    private var work = FloatArray(0)

    /** Where 8D is on its way round, of what comes in next. */
    val turn: Double get() = lab.turn
    val turnsPerSec: Float get() = control.prefs.orbit.let { if (it.isOn) it.turnsPerSec else 0f }

    override fun onConfigure(inputAudioFormat: AudioProcessor.AudioFormat): AudioProcessor.AudioFormat =
        if (inputAudioFormat.encoding == C.ENCODING_PCM_16BIT) inputAudioFormat else AudioProcessor.AudioFormat.NOT_SET

    override fun onFlush() {
        seen = null
        filters = emptyArray()
        kept = FloatArray(EqPrefs.BANDS.size * 2 * inputAudioFormat.channelCount.coerceAtLeast(0))
        step = if (inputAudioFormat.sampleRate > 0) 1f / (inputAudioFormat.sampleRate * SETTLES_SECS) else 1f
        follow(control.prefs.eq)
        wet = wetTo
        lab.startOver(inputAudioFormat.sampleRate, control.prefs)
        limiter.startOver(inputAudioFormat.sampleRate)
    }

    private fun follow(eq: EqPrefs) {
        if (eq === seen) return
        seen = eq
        val isHeard = eq.isOn && eq.gains.any { abs(it) >= 0.01f }
        wetTo = if (isHeard) 1f else 0f
        // On its way out it still sounds as it did
        if (!isHeard) return
        val rate = inputAudioFormat.sampleRate.toFloat()
        filters = Array(eq.gains.size) { EqFilter.of(it, eq.gains[it], rate) }
        level = 10f.pow(-EqCurve(eq.gains, rate).loudest / 20f)
    }

    override fun queueInput(inputBuffer: ByteBuffer) {
        // The chain also passes on its one empty buffer, and that can't be copied onto itself
        if (!inputBuffer.hasRemaining()) return
        val prefs = control.prefs
        follow(prefs.eq)
        val output = replaceOutputBuffer(inputBuffer.remaining())
        val channels = inputAudioFormat.channelCount
        val isEqHeard = wet != 0f || wetTo != 0f
        // There is nothing to place left or right in a single channel
        val isLabHeard = channels == 2 && (lab.isBusy(prefs) || !limiter.isResting)
        if (!isEqHeard && !isLabHeard && !fade.isRunning) {
            output.put(inputBuffer)
            output.flip()
            return
        }
        val count = inputBuffer.remaining() / (channels * 2) * channels
        if (work.size < count) work = FloatArray(count)
        val sound = work
        for (i in 0 until count) sound[i] = inputBuffer.getShort() / FULL
        if (isEqHeard) equalize(sound, count, channels)
        if (isLabHeard) {
            lab.run(prefs, sound, count / 2)
            limiter.run(sound, count / 2)
        }
        if (fade.isRunning) {
            for (frame in 0 until count / channels) {
                val heard = fade.next(inputAudioFormat.sampleRate)
                for (channel in 0 until channels) sound[frame * channels + channel] *= heard
            }
        }
        for (i in 0 until count) output.putShort(Math.round((sound[i] * FULL).coerceIn(-FULL, FULL - 1f)).toShort())
        output.flip()
    }

    private fun equalize(sound: FloatArray, count: Int, channels: Int) {
        for (frame in 0 until count / channels) {
            if (wet != wetTo) wet = if (wetTo > wet) (wet + step).coerceAtMost(wetTo) else (wet - step).coerceAtLeast(wetTo)
            for (channel in 0 until channels) {
                val at = frame * channels + channel
                val dry = sound[at]
                var shaped = dry * level
                for (band in filters.indices) shaped = filters[band].run(shaped, kept, (band * channels + channel) * 2)
                sound[at] = dry + (shaped - dry) * wet
            }
        }
    }

    private companion object {
        const val SETTLES_SECS = 0.03f
        const val FULL = 32_768f
    }
}
