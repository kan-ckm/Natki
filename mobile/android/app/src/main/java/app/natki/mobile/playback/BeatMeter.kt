package app.natki.mobile.playback

import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.Format
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.ForwardingAudioSink
import java.nio.ByteBuffer
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLongArray
import kotlin.math.PI
import kotlin.math.exp
import kotlin.math.max
import kotlin.math.sqrt

/**
 * How hard the bass hits at every moment of the song. Sound is handed over well before it is heard, so each moment is kept
 * with its time and looked up once the speaker gets there. Written by the playback thread, read while drawing.
 */
class BeatMeter {
    /** Nothing is worked out while nobody looks, as with the screen off. */
    private val watchers = AtomicInteger()
    val isWatched get() = watchers.get() > 0

    fun watch() = watchers.incrementAndGet()

    fun unwatch() = watchers.decrementAndGet()

    /** Only the Audio Lab draws these two. */
    val spectrum = SpectrumMeter()

    @Volatile
    private var turnAtZero = 0.0

    @Volatile
    private var turnsPerSec = 0f

    /** 8D is at [turn] at this moment of the song. */
    fun turned(turn: Double, perSec: Float, timeUs: Long) {
        turnsPerSec = perSec
        turnAtZero = turn - timeUs / 1e6 * perSec
    }

    /** Where 8D is heard to be at [nowNs], in turns from 0 to 1, or null while it doesn't go round. */
    fun turnAt(nowNs: Long): Float? {
        val time = heardUs(nowNs) ?: return null
        if (turnsPerSec == 0f) return null
        return (turnAtZero + time / 1e6 * turnsPerSec).mod(1.0).toFloat()
    }

    /** The moment of the song that is heard at [nowNs]. */
    fun heardUs(nowNs: Long): Long? = heardOffsetUs.takeIf { it != Long.MIN_VALUE }?.let { nowNs / 1_000 - it }

    /** What to take from the clock to get the place in the sound that is being heard. */
    @Volatile
    private var heardOffsetUs = Long.MIN_VALUE

    /** The moment in the upper half, how hard it hits in the lower one. */
    private val kept = AtomicLongArray(KEPT).also { for (i in 0 until KEPT) it.set(i, NOTHING) }

    private var rate = 0
    private var smoothing = 0f
    private var low = 0f
    private var lower = 0f
    private var moment = -1L
    private var energy = 0f
    private var frames = 0
    private var usual = 0f
    private var loudest = QUIET
    private var level = 0f

    fun heard(positionUs: Long, nowNs: Long) {
        heardOffsetUs = nowNs / 1_000 - positionUs
    }

    /** 0 to 1, for what is heard at [nowNs]. */
    fun at(nowNs: Long): Float {
        val wanted = (heardUs(nowNs) ?: return 0f) / MOMENT_US
        if (wanted < 0) return 0f
        val found = kept.get((wanted % KEPT).toInt())
        return if (found ushr 32 == wanted and MOMENT_MASK) Float.fromBits(found.toInt()) else 0f
    }

    /** One frame of the sound, all its channels together. */
    fun hear(sample: Float, timeUs: Long, sampleRate: Int) {
        if (sampleRate != rate) {
            rate = sampleRate
            smoothing = 1f - exp(-2f * PI.toFloat() * BASS_HZ / sampleRate)
        }
        val now = timeUs / MOMENT_US
        if (now != moment) {
            if (moment >= 0 && now == moment + 1 && frames > 0) keep() else startOver()
            moment = now
            energy = 0f
            frames = 0
        }
        // Twice, or voices and guitars still come through
        low += (sample - low) * smoothing
        lower += (low - lower) * smoothing
        energy += lower * lower
        frames++
    }

    fun forget() {
        for (i in 0 until KEPT) kept.set(i, NOTHING)
        moment = -1
        spectrum.forget()
        startOver()
    }

    private fun startOver() {
        low = 0f
        lower = 0f
        usual = 0f
        loudest = QUIET
        level = 0f
    }

    private fun keep() {
        val bass = sqrt(energy / frames)
        loudest = max(bass, QUIET + (loudest - QUIET) * LOUDEST_FADES)
        // Only what stands out from the bass around it is a beat, a long deep note isn't
        val hit = ((bass - usual) / (loudest * 0.6f)).coerceIn(0f, 1f)
        usual += (bass - usual) * USUAL_FOLLOWS
        level = if (hit > level) level + (hit - level) * RISES else max(hit, level * FADES)
        kept.set((moment % KEPT).toInt(), ((moment and MOMENT_MASK) shl 32) or (level.toRawBits().toLong() and 0xffffffffL))
    }

    private companion object {
        const val MOMENT_US = 10_000L
        const val MOMENT_MASK = 0x7fffffffL

        /** Five seconds, several times what is handed over ahead. */
        const val KEPT = 512
        const val NOTHING = -1L
        const val BASS_HZ = 110f

        /** Below this it is silence or noise, and must not be blown up to a beat. */
        const val QUIET = 0.02f
        const val LOUDEST_FADES = 0.998f
        const val USUAL_FOLLOWS = 0.04f
        const val RISES = 0.6f
        const val FADES = 0.94f
    }
}

/** Lets [meter] listen to what goes to the speaker. This is the one place that knows both the sound and when it is heard. */
@OptIn(UnstableApi::class)
class BeatSink(sink: AudioSink, private val meter: BeatMeter, private val shaper: SoundShaper) : ForwardingAudioSink(sink) {
    private var rate = 0
    private var channels = 0
    private var isPcm = false
    private var heardBuffer: ByteBuffer? = null

    /** False for a song that is fading out, the meter goes on with the next one. */
    @Volatile
    var isHeard = true

    override fun configure(inputFormat: Format, specifiedBufferSize: Int, outputChannels: IntArray?) {
        rate = inputFormat.sampleRate
        channels = inputFormat.channelCount
        isPcm = inputFormat.pcmEncoding == C.ENCODING_PCM_16BIT && rate > 0 && channels > 0
        super.configure(inputFormat, specifiedBufferSize, outputChannels)
    }

    override fun handleBuffer(buffer: ByteBuffer, presentationTimeUs: Long, encodedAccessUnitCount: Int): Boolean {
        // The same one comes back until there is room for all of it
        if (buffer !== heardBuffer) {
            heardBuffer = buffer
            if (isHeard && isPcm) {
                // All that came before has been through the shaper by now
                meter.turned(shaper.turn, shaper.turnsPerSec, presentationTimeUs)
                if (meter.isWatched || meter.spectrum.isWatched) listen(buffer, presentationTimeUs)
            }
        }
        val isTaken = super.handleBuffer(buffer, presentationTimeUs, encodedAccessUnitCount)
        if (isTaken) heardBuffer = null
        return isTaken
    }

    override fun getCurrentPositionUs(sourceEnded: Boolean): Long {
        val position = super.getCurrentPositionUs(sourceEnded)
        if (isHeard && position != AudioSink.CURRENT_POSITION_NOT_SET) meter.heard(position, System.nanoTime())
        return position
    }

    override fun flush() {
        heardBuffer = null
        if (isHeard) meter.forget()
        super.flush()
    }

    private fun listen(buffer: ByteBuffer, startUs: Long) {
        val frameBytes = channels * 2
        val start = buffer.position()
        val isBeatWatched = meter.isWatched
        val isSpectrumWatched = meter.spectrum.isWatched
        for (frame in 0 until buffer.remaining() / frameBytes) {
            var sum = 0
            for (channel in 0 until channels) sum += buffer.getShort(start + frame * frameBytes + channel * 2)
            val sample = sum / (channels * 32_768f)
            val timeUs = startUs + frame * 1_000_000L / rate
            if (isBeatWatched) meter.hear(sample, timeUs, rate)
            if (isSpectrumWatched) meter.spectrum.hear(sample, timeUs, rate)
        }
    }
}
