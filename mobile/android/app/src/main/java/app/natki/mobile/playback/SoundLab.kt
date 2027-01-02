package app.natki.mobile.playback

import app.natki.mobile.core.Crossfeed
import app.natki.mobile.core.LoudnessPrefs
import app.natki.mobile.core.OrbitPrefs
import app.natki.mobile.core.RoomPrefs
import app.natki.mobile.core.SoundPrefs
import app.natki.mobile.core.StereoPrefs
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.log10
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt

/**
 * The desktop's effects, in its order: stereo, room, 8D, loudness (native/src/audio/spatial.rs, reverb.rs and limiter.rs).
 * Sound comes as left and right in turn, and is changed in place. Whatever is off costs nothing once it has faded out.
 */
class SoundLab {
    private val stereo = Stereo()
    private val room = Room()
    private val orbit = Orbit()
    private val loudness = Loudness()

    val turn: Double get() = orbit.turn

    fun startOver(rate: Int, prefs: SoundPrefs) {
        if (rate <= 0) return
        stereo.startOver(rate, prefs.stereo)
        room.startOver(rate)
        orbit.startOver(rate)
        loudness.startOver(rate)
    }

    fun isBusy(prefs: SoundPrefs): Boolean =
        !prefs.stereo.isPlain || prefs.room.isOn || prefs.orbit.isOn || prefs.loudness.isOn || !(stereo.isResting && room.isResting && orbit.isResting && loudness.isResting)

    fun run(prefs: SoundPrefs, sound: FloatArray, frames: Int) {
        if (!prefs.stereo.isPlain || !stereo.isResting) stereo.run(prefs.stereo, sound, frames)
        // 8D goes round in a room of its own unless there is one already
        val around = if (!prefs.room.isOn && prefs.orbit.isOn && prefs.orbit.room > 0.01f) roomFor(prefs.orbit) else prefs.room
        if (around.isOn || !room.isResting) room.run(around, sound, frames)
        if (prefs.orbit.isOn || !orbit.isResting) orbit.run(prefs.orbit, sound, frames)
        if (prefs.loudness.isOn || !loudness.isResting) loudness.run(prefs.loudness, sound, frames)
    }

    private var orbitSeen: OrbitPrefs? = null
    private var orbitRoom = RoomPrefs()

    private fun roomFor(orbit: OrbitPrefs): RoomPrefs {
        if (orbit != orbitSeen) {
            orbitSeen = orbit
            orbitRoom = RoomPrefs(true, mix = orbit.room * 0.55f, size = 0.45f + orbit.room * 0.42f, damping = 0.4f, wet = 0.55f, width = 1f, preDelayMs = 14f, lowCutHz = 180f)
        }
        return orbitRoom
    }
}

/** A number that never jumps: a knob that is turned, or something switched on, would crackle. */
private class Glide(private val rest: Float) {
    var now = rest
    private var share = 1f

    fun startOver(rate: Int) {
        now = rest
        share = 1f - exp(-1f / (rate * SECS))
    }

    fun next(to: Float): Float {
        now += (to - now) * share
        return now
    }

    /** What is left of the way can't be heard. */
    fun settle(to: Float) {
        if (abs(to - now) < 1e-4f) now = to
    }

    val isResting get() = now == rest

    private companion object {
        const val SECS = 0.012f
    }
}

private class Stereo {
    private val width = Glide(1f)
    private val mono = Glide(0f)
    private val swap = Glide(0f)
    private val feed = Glide(0f)
    private val bass = Glide(0f)
    private val left = Glide(1f)
    private val right = Glide(1f)
    private val all = arrayOf(width, mono, swap, feed, bass, left, right)

    private var rate = 48_000
    private var bassShare = 0f
    private var bassLeft = 0f
    private var bassRight = 0f

    private var fed = Crossfeed.OFF
    private var a0Low = 0f
    private var b1Low = 0f
    private var a0High = 0f
    private var a1High = 0f
    private var b1High = 0f
    private var level = 1f
    private var lowLeft = 0f
    private var lowRight = 0f
    private var highLeft = 0f
    private var highRight = 0f
    private var lastLeft = 0f
    private var lastRight = 0f

    val isResting get() = all.all { it.isResting }

    fun startOver(rate: Int, prefs: StereoPrefs) {
        this.rate = rate
        all.forEach { it.startOver(rate) }
        fed = Crossfeed.OFF
        bassLeft = 0f
        bassRight = 0f
        lowLeft = 0f
        lowRight = 0f
        highLeft = 0f
        highRight = 0f
        lastLeft = 0f
        lastRight = 0f
        // The song begins as it is set, it doesn't get there
        width.now = prefs.width
        mono.now = if (prefs.mono) 1f else 0f
        swap.now = if (prefs.isSwapped) 1f else 0f
        left.now = side(prefs.balance, isLeft = true)
        right.now = side(prefs.balance, isLeft = false)
    }

    /** Together as loud as before, wherever the middle is moved. */
    private fun side(balance: Float, isLeft: Boolean): Float {
        // Worked out it would be a hair less than one, and the song would never be left alone
        if (balance == 0f) return 1f
        val angle = (balance + 1f) * PI.toFloat() / 4f
        return (if (isLeft) cos(angle) else sin(angle)) * sqrt(2f)
    }

    /** The bs2b filters: the other side comes lower and softer, as it does around a head. */
    private fun follow(crossfeed: Crossfeed) {
        if (crossfeed == fed || crossfeed == Crossfeed.OFF) return
        fed = crossfeed
        val lowDb = crossfeed.feedDb * -5.0 / 6.0 - 3.0
        val highDb = crossfeed.feedDb / 6.0 - 3.0
        val low = 10.0.pow(lowDb / 20.0)
        val high = 1.0 - 10.0.pow(highDb / 20.0)
        val highHz = crossfeed.cutoffHz * 2.0.pow((lowDb - 20.0 * log10(high)) / 12.0)
        val xLow = exp(-2.0 * PI * crossfeed.cutoffHz / rate)
        val xHigh = exp(-2.0 * PI * highHz / rate)
        b1Low = xLow.toFloat()
        a0Low = (low * (1.0 - xLow)).toFloat()
        b1High = xHigh.toFloat()
        a0High = (1.0 - high * (1.0 - xHigh)).toFloat()
        a1High = (-xHigh).toFloat()
        level = (1.0 / (1.0 - high + low)).toFloat()
    }

    fun run(prefs: StereoPrefs, sound: FloatArray, frames: Int) {
        follow(prefs.crossfeed)
        val hasBass = prefs.monoBassHz >= StereoPrefs.LOWEST_BASS
        if (hasBass) bassShare = 1f - exp(-2f * PI.toFloat() * prefs.monoBassHz / rate)
        val monoTo = if (prefs.mono) 1f else 0f
        val swapTo = if (prefs.isSwapped) 1f else 0f
        val feedTo = if (prefs.crossfeed == Crossfeed.OFF) 0f else 1f
        val bassTo = if (hasBass) 1f else 0f
        val leftTo = side(prefs.balance, isLeft = true)
        val rightTo = side(prefs.balance, isLeft = false)
        for (frame in 0 until frames) {
            val inLeft = sound[frame * 2]
            val inRight = sound[frame * 2 + 1]
            val swapped = swap.next(swapTo)
            var l = inLeft + (inRight - inLeft) * swapped
            var r = inRight + (inLeft - inRight) * swapped

            bassLeft += bassShare * (l - bassLeft)
            bassRight += bassShare * (r - bassRight)
            val middle = (bassLeft + bassRight) * 0.5f
            val deep = bass.next(bassTo)
            l += (middle - bassLeft) * deep
            r += (middle - bassRight) * deep

            val mid = (l + r) * 0.5f
            // Mono is no width at all
            val side = (l - r) * 0.5f * width.next(prefs.width) * (1f - mono.next(monoTo))
            l = mid + side
            r = mid - side

            lowLeft = a0Low * l + b1Low * lowLeft
            lowRight = a0Low * r + b1Low * lowRight
            highLeft = a0High * l + a1High * lastLeft + b1High * highLeft
            highRight = a0High * r + a1High * lastRight + b1High * highRight
            lastLeft = l
            lastRight = r
            val share = feed.next(feedTo)
            l += ((highLeft + lowRight) * level - l) * share
            r += ((highRight + lowLeft) * level - r) * share

            sound[frame * 2] = l * left.next(leftTo)
            sound[frame * 2 + 1] = r * right.next(rightTo)
        }
        width.settle(prefs.width)
        mono.settle(monoTo)
        swap.settle(swapTo)
        feed.settle(feedTo)
        bass.settle(bassTo)
        left.settle(leftTo)
        right.settle(rightTo)
    }
}

/** Freeverb: echoes that run round in eight lines for each ear and are smeared by four more. */
private class Room {
    private class Comb(length: Int) {
        private val line = FloatArray(length)
        private var at = 0
        private var soft = 0f

        fun run(send: FloatArray, out: FloatArray, frames: Int, feedback: Float, damping: Float) {
            var i = at
            var kept = soft
            for (frame in 0 until frames) {
                val echo = line[i]
                kept = echo * (1f - damping) + kept * damping
                // Numbers that have all but died away are slow to work with
                if (abs(kept) < 1e-18f) kept = 0f
                line[i] = send[frame] + kept * feedback
                if (++i == line.size) i = 0
                out[frame] += echo
            }
            at = i
            soft = kept
        }

        fun clear() {
            line.fill(0f)
            soft = 0f
        }
    }

    private class Smear(length: Int) {
        private val line = FloatArray(length)
        private var at = 0

        fun run(out: FloatArray, frames: Int) {
            var i = at
            for (frame in 0 until frames) {
                val echo = line[i]
                val sample = out[frame]
                line[i] = sample + echo * 0.5f
                if (++i == line.size) i = 0
                out[frame] = echo - sample
            }
            at = i
        }

        fun clear() = line.fill(0f)
    }

    /** Only made for someone who uses it. */
    private class Lines(rate: Int) {
        private val scale = rate / 44_100f
        private val spread = (23 * scale).roundToInt()
        val combsLeft = COMBS.map { Comb((it * scale).roundToInt()) }
        val combsRight = COMBS.map { Comb((it * scale).roundToInt() + spread) }
        val smearsLeft = SMEARS.map { Smear((it * scale).roundToInt()) }
        val smearsRight = SMEARS.map { Smear((it * scale).roundToInt() + spread) }
        val delay = FloatArray((rate * RoomPrefs.MOST_DELAY_MS / 1_000f).toInt() + 2)

        fun clear() {
            (combsLeft + combsRight).forEach { it.clear() }
            (smearsLeft + smearsRight).forEach { it.clear() }
            delay.fill(0f)
        }
    }

    private var rate = 48_000
    private var lines: Lines? = null
    private var linesRate = 0
    private var isClear = true
    private var delayAt = 0
    private var cutIn = 0f
    private var cutOut = 0f
    private var send = FloatArray(0)
    private var left = FloatArray(0)
    private var right = FloatArray(0)

    private val dry = Glide(1f)
    private val same = Glide(0f)
    private val other = Glide(0f)

    val isResting get() = dry.isResting && same.isResting && other.isResting

    fun startOver(rate: Int) {
        this.rate = rate
        dry.startOver(rate)
        same.startOver(rate)
        other.startOver(rate)
        clear()
    }

    private fun clear() {
        if (isClear) return
        lines?.clear()
        cutIn = 0f
        cutOut = 0f
        isClear = true
    }

    /** While it fades out it is still the room it was. */
    private var around = RoomPrefs()

    fun run(prefs: RoomPrefs, sound: FloatArray, frames: Int) {
        if (prefs.isOn) around = prefs
        val lines = lines?.takeIf { linesRate == rate } ?: Lines(rate).also {
            lines = it
            linesRate = rate
        }
        isClear = false
        if (send.size < frames) {
            send = FloatArray(frames)
            left = FloatArray(frames)
            right = FloatArray(frames)
        }

        val cut = 1f / (1f + 2f * PI.toFloat() * around.lowCutHz / rate)
        val late = (around.preDelayMs * rate / 1_000f).roundToInt().coerceIn(0, lines.delay.size - 1)
        for (frame in 0 until frames) {
            val middle = (sound[frame * 2] + sound[frame * 2 + 1]) * 0.5f
            // Deep notes would only turn into a hum
            cutOut = cut * (cutOut + middle - cutIn)
            cutIn = middle
            lines.delay[delayAt] = cutOut * 0.015f
            var from = delayAt - late
            if (from < 0) from += lines.delay.size
            send[frame] = lines.delay[from]
            if (++delayAt == lines.delay.size) delayAt = 0
        }
        left.fill(0f, 0, frames)
        right.fill(0f, 0, frames)
        val feedback = (around.size * 0.28f + 0.7f).coerceAtMost(0.975f)
        val damping = around.damping * 0.4f
        for (comb in lines.combsLeft) comb.run(send, left, frames, feedback, damping)
        for (comb in lines.combsRight) comb.run(send, right, frames, feedback, damping)
        for (smear in lines.smearsLeft) smear.run(left, frames)
        for (smear in lines.smearsRight) smear.run(right, frames)

        val wet = if (prefs.isOn) around.wet * around.mix * 3f else 0f
        val sameTo = wet * (around.width * 0.5f + 0.5f)
        val otherTo = wet * (1f - around.width) * 0.5f
        val dryTo = if (prefs.isOn) 1f - around.mix * 0.35f else 1f
        for (frame in 0 until frames) {
            val straight = dry.next(dryTo)
            val near = same.next(sameTo)
            val far = other.next(otherTo)
            sound[frame * 2] = sound[frame * 2] * straight + left[frame] * near + right[frame] * far
            sound[frame * 2 + 1] = sound[frame * 2 + 1] * straight + right[frame] * near + left[frame] * far
        }
        dry.settle(dryTo)
        same.settle(sameTo)
        other.settle(otherTo)
        // An old echo must not be there when it is turned on again
        if (isResting) clear()
    }

    private companion object {
        val COMBS = intArrayOf(1_116, 1_188, 1_277, 1_356, 1_422, 1_491, 1_557, 1_617)
        val SMEARS = intArrayOf(556, 441, 341, 225)
    }
}

/** 8D: from one ear to the other and back, as loud in all as before. */
private class Orbit {
    /** In whole turns. At zero the song is in the middle, at a quarter it is all the way right. Goes on when the listener moves about in the song. */
    var turn = 0.0
        private set
    private val depth = Glide(0f)
    private var rate = 48_000

    val isResting get() = depth.isResting

    fun startOver(rate: Int) {
        this.rate = rate
        depth.startOver(rate)
    }

    fun run(prefs: OrbitPrefs, sound: FloatArray, frames: Int) {
        val depthTo = if (prefs.isOn) prefs.depth else 0f
        val step = prefs.turnsPerSec.toDouble() / rate
        var frame = 0
        while (frame < frames) {
            val end = min(frame + 16, frames)
            val length = end - frame
            val around = sin(2.0 * PI * turn).toFloat()
            while (frame < end) {
                // A straight line between the corners of the circle would dip in the middle
                val angle = (around * depth.next(depthTo) + 1f) * PI.toFloat() / 4f
                sound[frame * 2] *= cos(angle) * ROOT
                sound[frame * 2 + 1] *= sin(angle) * ROOT
                frame++
            }
            turn = (turn + step * length) % 1.0
        }
        depth.settle(depthTo)
    }

    private companion object {
        val ROOT = sqrt(2f)
    }
}

private class Loudness {
    private val amount = Glide(0f)
    private var rises = 0f
    private var falls = 0f
    private var heard = 0f
    private var gain = 1f

    val isResting get() = amount.isResting

    fun startOver(rate: Int) {
        amount.startOver(rate)
        rises = 1f - exp(-1f / (rate * 0.015f))
        falls = 1f - exp(-1f / (rate * 0.18f))
        heard = 0f
        gain = 1f
    }

    fun run(prefs: LoudnessPrefs, sound: FloatArray, frames: Int) {
        val amountTo = if (prefs.isOn) 1f else 0f
        val threshold = -10f - 24f * prefs.compression
        val slope = 1f - 1f / (1f + 3f * prefs.compression)
        val made = prefs.boostDb - threshold * slope * 0.5f
        var frame = 0
        while (frame < frames) {
            val block = min(32, frames - frame)
            val over = 20f * log10(max(heard, 1e-6f)) - threshold
            val to = 10f.pow((made - max(over, 0f) * slope) / 20f)
            val step = (to - gain) / block
            repeat(block) {
                val peak = max(abs(sound[frame * 2]), abs(sound[frame * 2 + 1]))
                heard += (peak - heard) * if (peak > heard) rises else falls
                gain += step
                val all = 1f + (gain - 1f) * amount.next(amountTo)
                sound[frame * 2] *= all
                sound[frame * 2 + 1] *= all
                frame++
            }
        }
        amount.settle(amountTo)
    }
}

/**
 * Keeps the loudest moments from being cut off. It looks ahead within the stretch it is given, so unlike the desktop's it holds
 * nothing back and can come and go without a gap.
 */
class Limiter {
    private var rate = 48_000
    private var gain = 1f
    private var holds = 0
    private var gains = FloatArray(0)

    val isResting get() = gain == 1f

    fun startOver(rate: Int) {
        if (rate > 0) this.rate = rate
        gain = 1f
        holds = 0
    }

    fun run(sound: FloatArray, frames: Int) {
        if (gains.size < frames) gains = FloatArray(frames)
        val recovers = 1f - exp(-1f / (rate * 0.15f))
        var isNeeded = gain < 1f
        for (frame in 0 until frames) {
            val peak = max(abs(sound[frame * 2]), abs(sound[frame * 2 + 1]))
            if (peak > CEILING) {
                isNeeded = true
                holds = rate / 40
                gain = min(gain, CEILING / peak)
            } else if (holds > 0) {
                holds--
            } else if (gain < 1f) {
                gain += (1f - gain) * recovers
                if (gain > 0.9999f) gain = 1f
            }
            gains[frame] = gain
        }
        if (!isNeeded) return
        // Down before the loud moment comes, not at it
        val step = 1f / (rate * 0.005f)
        var next = gain
        for (frame in frames - 1 downTo 0) {
            next = min(gains[frame], next + step)
            sound[frame * 2] *= next
            sound[frame * 2 + 1] *= next
        }
    }

    private companion object {
        const val CEILING = 0.9885f
    }
}
