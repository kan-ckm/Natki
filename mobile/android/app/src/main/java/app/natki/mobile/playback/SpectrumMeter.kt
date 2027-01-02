package app.natki.mobile.playback

import app.natki.mobile.core.EqPrefs
import java.util.concurrent.atomic.AtomicInteger
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.log10
import kotlin.math.log2
import kotlin.math.max
import kotlin.math.sin

/** How loud the song is from deep to high, thirty times a second, each kept with its time as in [BeatMeter]. */
class SpectrumMeter {
    private val watchers = AtomicInteger()
    val isWatched get() = watchers.get() > 0

    fun watch() = watchers.incrementAndGet()

    fun unwatch() = watchers.decrementAndGet()

    private val sound = FloatArray(WINDOW)
    private var at = 0
    private var wait = HOP
    private var rate = 0
    private val real = FloatArray(WINDOW)
    private val imaginary = FloatArray(WINDOW)
    private val edges = IntArray(BARS + 1)

    private val kept = FloatArray(KEPT * BARS)
    private val times = LongArray(KEPT) { NEVER }
    private var slot = 0

    fun hear(sample: Float, timeUs: Long, sampleRate: Int) {
        if (sampleRate != rate) {
            rate = sampleRate
            for (edge in edges.indices) edges[edge] = (EqPrefs.hzAt(edge / BARS.toFloat()) * WINDOW / rate).toInt().coerceIn(1, WINDOW / 2 - 1)
        }
        sound[at] = sample
        at = (at + 1) % WINDOW
        if (--wait > 0) return
        wait = HOP
        keep(timeUs)
    }

    /** What is heard at [timeUs], put into [into]. False when nothing is known about it. */
    fun at(timeUs: Long, into: FloatArray): Boolean {
        var found = -1
        for (i in 0 until KEPT) if (times[i] in timeUs - OLD_US..timeUs && (found < 0 || times[i] > times[found])) found = i
        if (found < 0) return false
        kept.copyInto(into, 0, found * BARS, (found + 1) * BARS)
        return true
    }

    fun forget() = times.fill(NEVER)

    private fun keep(timeUs: Long) {
        for (i in 0 until WINDOW) {
            real[i] = sound[(at + i) % WINDOW] * HANN[i]
            imaginary[i] = 0f
        }
        transform()
        times[slot] = NEVER
        for (bar in 0 until BARS) {
            var loudest = 0f
            for (bin in edges[bar]..max(edges[bar], edges[bar + 1] - 1)) loudest = max(loudest, real[bin] * real[bin] + imaginary[bin] * imaginary[bin])
            val db = 10f * log10(loudest / (WINDOW * WINDOW / 16f) + 1e-9f)
            // High notes are softer in every song, and would never be seen
            val tilt = 3f * log2(EqPrefs.hzAt((bar + 0.5f) / BARS) / 1_000f)
            kept[slot * BARS + bar] = ((db + tilt + 62f) / 56f).coerceIn(0f, 1f)
        }
        times[slot] = timeUs
        slot = (slot + 1) % KEPT
    }

    private fun transform() {
        var j = 0
        for (i in 1 until WINDOW) {
            var bit = WINDOW shr 1
            while (j and bit != 0) {
                j = j xor bit
                bit = bit shr 1
            }
            j = j xor bit
            if (i < j) real[i] = real[j].also { real[j] = real[i] }
        }
        var length = 2
        while (length <= WINDOW) {
            val half = length / 2
            val stride = WINDOW / length
            for (start in 0 until WINDOW step length) {
                for (k in 0 until half) {
                    val c = COS[k * stride]
                    val s = SIN[k * stride]
                    val a = start + k
                    val b = a + half
                    val re = real[b] * c - imaginary[b] * s
                    val im = real[b] * s + imaginary[b] * c
                    real[b] = real[a] - re
                    imaginary[b] = imaginary[a] - im
                    real[a] += re
                    imaginary[a] += im
                }
            }
            length *= 2
        }
    }

    companion object {
        const val BARS = 24
        private const val WINDOW = 2_048
        private const val HOP = 1_600
        private const val KEPT = 64
        private const val OLD_US = 200_000L
        private const val NEVER = Long.MIN_VALUE
        private val HANN = FloatArray(WINDOW) { 0.5f - 0.5f * cos(2 * PI.toFloat() * it / WINDOW) }
        private val COS = FloatArray(WINDOW / 2) { cos(-2 * PI.toFloat() * it / WINDOW) }
        private val SIN = FloatArray(WINDOW / 2) { sin(-2 * PI.toFloat() * it / WINDOW) }
    }
}
