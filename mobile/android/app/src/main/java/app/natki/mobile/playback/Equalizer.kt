package app.natki.mobile.playback

import app.natki.mobile.core.EqPrefs
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.log10
import kotlin.math.max
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt

/** One filter of the equalizer, the same maths as native/src/audio/eq.rs: a shelf at either end and peaks between them. */
class EqFilter private constructor(private val b0: Float, private val b1: Float, private val b2: Float, private val a1: Float, private val a2: Float) {
    /** How much louder [hz] comes out, in decibels. */
    fun gainAt(hz: Float, rate: Float): Float {
        val w = 2.0 * PI * hz / rate
        val over = hypot(b0 + b1 * cos(w) + b2 * cos(2 * w), b1 * sin(w) + b2 * sin(2 * w))
        val under = hypot(1 + a1 * cos(w) + a2 * cos(2 * w), a1 * sin(w) + a2 * sin(2 * w))
        return (20 * log10(max(over / under, 1e-9))).toFloat()
    }

    /** [kept] holds the two numbers that go from one sample to the next, beginning at [at]. */
    fun run(sample: Float, kept: FloatArray, at: Int): Float {
        val out = b0 * sample + kept[at]
        kept[at] = b1 * sample - a1 * out + kept[at + 1]
        kept[at + 1] = b2 * sample - a2 * out
        return out
    }

    companion object {
        /** [band] counts through [EqPrefs.BANDS]. */
        fun of(band: Int, gainDb: Float, rate: Float): EqFilter {
            val isShelf = band == 0 || band == EqPrefs.BANDS.lastIndex
            val a = 10.0.pow(gainDb / 40.0)
            val w = 2.0 * PI * EqPrefs.BANDS[band].toDouble().coerceAtMost(rate * 0.49) / rate
            val alpha = sin(w) / (2.0 * if (isShelf) 0.71 else 1.41)
            if (!isShelf) return normal(1 + alpha * a, -2 * cos(w), 1 - alpha * a, 1 + alpha / a, -2 * cos(w), 1 - alpha / a)
            val s = 2 * sqrt(a) * alpha
            // The high shelf is the low one mirrored
            val c = if (band == 0) cos(w) else -cos(w)
            val side = if (band == 0) 1 else -1
            return normal(
                a * ((a + 1) - (a - 1) * c + s),
                side * 2 * a * ((a - 1) - (a + 1) * c),
                a * ((a + 1) - (a - 1) * c - s),
                (a + 1) + (a - 1) * c + s,
                side * -2 * ((a - 1) + (a + 1) * c),
                (a + 1) + (a - 1) * c - s,
            )
        }

        private fun normal(b0: Double, b1: Double, b2: Double, a0: Double, a1: Double, a2: Double) =
            EqFilter((b0 / a0).toFloat(), (b1 / a0).toFloat(), (b2 / a0).toFloat(), (a1 / a0).toFloat(), (a2 / a0).toFloat())
    }
}

/** What [gains] do to every pitch, and so how much quieter all of it has to be for nothing to be cut off. */
class EqCurve(gains: List<Float>, private val rate: Float = 48_000f) {
    private val filters = gains.mapIndexed { band, gain -> EqFilter.of(band, gain, rate) }

    fun at(hz: Float): Float = filters.sumOf { it.gainAt(hz, rate).toDouble() }.toFloat()

    val loudest: Float get() = (0..LOOKS).maxOf { at(20f * 1_000f.pow(it / LOOKS.toFloat())) }.coerceAtLeast(0f)

    private companion object {
        const val LOOKS = 48
    }
}
