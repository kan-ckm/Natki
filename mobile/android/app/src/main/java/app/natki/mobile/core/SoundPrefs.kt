package app.natki.mobile.core

import kotlin.math.pow

/** What the Audio Lab does to the sound. Each part keeps how it was set while it is off. */
data class SoundPrefs(
    val eq: EqPrefs = EqPrefs(),
    val orbit: OrbitPrefs = OrbitPrefs(),
    val room: RoomPrefs = RoomPrefs(),
    val stereo: StereoPrefs = StereoPrefs(),
    val loudness: LoudnessPrefs = LoudnessPrefs(),
    /** The main switch is off: the song is heard as it is, and all of this waits. */
    val isBypassed: Boolean = false,
    /** The [SoundMix] this was before anything was moved. */
    val mixId: String? = null,
) {
    /** Something is turned on, whatever the main switch says. */
    val isSet: Boolean get() = eq.isHeard || orbit.isOn || room.isOn || !stereo.isPlain || loudness.isOn
    val isOn: Boolean get() = isSet && !isBypassed

    /** What is to be done to the music. */
    val heard: SoundPrefs get() = if (isBypassed) allOff() else this

    fun allOff() = SoundPrefs(eq.copy(isOn = false), orbit.copy(isOn = false), room.copy(isOn = false), StereoPrefs(), loudness.copy(isOn = false))
}

/** The equalizer: how much louder or quieter each of its [BANDS] is, in decibels. */
data class EqPrefs(val isOn: Boolean = false, val gains: List<Float> = EqPreset.FLAT.gains) {
    val preset: EqPreset? get() = EqPreset.entries.firstOrNull { it.gains == gains }

    /** A flat line leaves the song as it is. */
    val isHeard: Boolean get() = isOn && preset != EqPreset.FLAT

    companion object {
        /** The same six as EQ_FREQS in native/src/shell/settings_prefs.rs. */
        val BANDS = listOf(60, 230, 910, 3_600, 7_500, 14_000)
        const val MOST = 12f

        /** The knobs stand evenly apart, so what lies between them is spread to fit. [u] goes from the left edge to the right one. */
        fun hzAt(u: Float): Float {
            val at = u * BANDS.size - 0.5f
            val band = at.toInt().coerceIn(0, BANDS.size - 2)
            return (BANDS[band] * (BANDS[band + 1].toFloat() / BANDS[band]).pow(at - band)).coerceIn(25f, 18_000f)
        }
    }
}

/** EQ_PRESETS of the desktop. */
enum class EqPreset(vararg gains: Float) {
    FLAT(0f, 0f, 0f, 0f, 0f, 0f),
    BASS(5.5f, 3f, 0f, -0.5f, 0.5f, 1f),
    VOCAL(-1.5f, 0.5f, 3.5f, 4f, 1.5f, -0.5f),
    WARM(3f, 2.5f, 0.5f, -1.5f, -2f, -2.5f),
    BRIGHT(-1f, 0f, 1f, 2.5f, 4f, 4.5f),
    V_SHAPE(4.5f, 1.5f, -2.5f, -1f, 2.5f, 4.5f),
    LATE_NIGHT(-3.5f, 1f, 2f, 1.5f, -1f, -3f),
    ;

    val gains: List<Float> = gains.toList()
}

/** 8D: the song goes round the listener's head. EightDParams of native/src/audio/reverb.rs, and the same for the others below. */
data class OrbitPrefs(val isOn: Boolean = false, val turnsPerSec: Float = 0.15f, val depth: Float = 0.85f, val room: Float = 0.4f) {
    val preset: OrbitPreset? get() = OrbitPreset.entries.firstOrNull { it.prefs == copy(isOn = true) }

    fun clamped() = copy(turnsPerSec = turnsPerSec.coerceIn(SLOWEST, FASTEST), depth = depth.coerceIn(0f, 1f), room = room.coerceIn(0f, 1f))

    companion object {
        const val SLOWEST = 0.05f
        const val FASTEST = 0.5f
    }
}

enum class OrbitPreset(val prefs: OrbitPrefs) {
    CHILL(OrbitPrefs(true, 0.08f, 0.45f, 0.2f)),
    BALANCED(OrbitPrefs(true)),
    EXTREME(OrbitPrefs(true, 0.5f, 1f, 0.85f)),
}

/** The echo of a room: [mix] is how much of it is heard, [damping] how soft its walls are. */
data class RoomPrefs(
    val isOn: Boolean = false,
    val mix: Float = 0.5f,
    val size: Float = 0.55f,
    val damping: Float = 0.45f,
    val wet: Float = 0.6f,
    val width: Float = 1f,
    val preDelayMs: Float = 12f,
    val lowCutHz: Float = 180f,
) {
    val preset: RoomPreset? get() = RoomPreset.entries.firstOrNull { it.prefs == copy(isOn = true) }

    fun clamped() = copy(
        mix = mix.coerceIn(0f, 1f),
        size = size.coerceIn(0f, 1f),
        damping = damping.coerceIn(0f, 1f),
        wet = wet.coerceIn(0f, 1f),
        width = width.coerceIn(0f, 1f),
        preDelayMs = preDelayMs.coerceIn(0f, MOST_DELAY_MS),
        lowCutHz = lowCutHz.coerceIn(20f, 1_000f),
    )

    companion object {
        const val MOST_DELAY_MS = 120f
    }
}

/** REVERB_PRESETS of the desktop. */
enum class RoomPreset(mix: Float, size: Float, damping: Float, wet: Float, width: Float, preDelayMs: Float, lowCutHz: Float) {
    ROOM(0.5f, 0.55f, 0.45f, 0.6f, 1f, 12f, 180f),
    STUDIO(0.4f, 0.3f, 0.65f, 0.45f, 0.8f, 5f, 250f),
    BATHROOM(0.5f, 0.42f, 0.05f, 0.7f, 0.6f, 2f, 120f),
    PLATE(0.45f, 0.65f, 0.1f, 0.55f, 1f, 0f, 300f),
    HALL(0.5f, 0.78f, 0.35f, 0.6f, 1f, 25f, 150f),
    CATHEDRAL(0.55f, 0.95f, 0.2f, 0.7f, 1f, 40f, 120f),
    STADIUM(0.6f, 0.9f, 0.5f, 0.65f, 1f, 60f, 200f),
    DREAMY(0.7f, 0.93f, 0.6f, 0.85f, 1f, 30f, 300f),
    ;

    val prefs = RoomPrefs(true, mix, size, damping, wet, width, preDelayMs, lowCutHz)
}

/** Lets a little of each side reach the other ear, the way loudspeakers do and headphones don't. The desktop calls them Default, Chu Moy and Meier. */
enum class Crossfeed(val cutoffHz: Float, val feedDb: Float) {
    OFF(700f, 4.5f),
    SOFT(700f, 4.5f),
    MEDIUM(700f, 6f),
    STRONG(650f, 9.5f),
}

data class StereoPrefs(
    val crossfeed: Crossfeed = Crossfeed.OFF,
    /** 0 is one point in the middle, 1 the song as it is. */
    val width: Float = 1f,
    /** -1 is all the way left. */
    val balance: Float = 0f,
    /** Everything below it comes from the middle, zero for nothing. */
    val monoBassHz: Float = 0f,
    val mono: Boolean = false,
    val isSwapped: Boolean = false,
) {
    val isPlain: Boolean get() = this == StereoPrefs()

    fun clamped() = copy(width = width.coerceIn(0f, 2f), balance = balance.coerceIn(-1f, 1f), monoBassHz = if (monoBassHz < LOWEST_BASS) 0f else monoBassHz.coerceAtMost(MOST_BASS))

    companion object {
        const val LOWEST_BASS = 40f
        const val MOST_BASS = 300f
    }
}

/** Brings quiet and loud closer together, for listening softly or where it is noisy. */
data class LoudnessPrefs(val isOn: Boolean = false, val boostDb: Float = 2f, val compression: Float = 0.4f) {
    fun clamped() = copy(boostDb = boostDb.coerceIn(0f, MOST_BOOST), compression = compression.coerceIn(0f, 1f))

    companion object {
        const val MOST_BOOST = 6f
    }
}

/** How the sound is kept among the settings: numbers in a row. Anything else there counts as never set. */
fun SoundPrefs.numbers(): Map<String, String> = mapOf(
    "lab_bypass" to row(isBypassed.toNumber()),
    "lab_mix" to mixId.orEmpty(),
    "lab_eq" to row(eq.isOn.toNumber(), *eq.gains.toFloatArray()),
    "lab_orbit" to row(orbit.isOn.toNumber(), orbit.turnsPerSec, orbit.depth, orbit.room),
    "lab_room" to row(room.isOn.toNumber(), room.mix, room.size, room.damping, room.wet, room.width, room.preDelayMs, room.lowCutHz),
    "lab_stereo" to row(stereo.crossfeed.ordinal.toFloat(), stereo.width, stereo.balance, stereo.monoBassHz, stereo.mono.toNumber(), stereo.isSwapped.toNumber()),
    "lab_loudness" to row(loudness.isOn.toNumber(), loudness.boostDb, loudness.compression),
)

fun soundOf(kept: (String) -> String?): SoundPrefs {
    val usual = SoundPrefs()
    fun numbers(key: String, count: Int): List<Float>? =
        kept(key)?.split(' ')?.mapNotNull(String::toFloatOrNull)?.takeIf { it.size == count && it.all(Float::isFinite) }
    return SoundPrefs(
        eq = numbers("lab_eq", 1 + EqPrefs.BANDS.size)?.let { EqPrefs(it[0] == 1f, it.drop(1).map { gain -> gain.coerceIn(-EqPrefs.MOST, EqPrefs.MOST) }) } ?: usual.eq,
        orbit = numbers("lab_orbit", 4)?.let { (isOn, turns, depth, room) -> OrbitPrefs(isOn == 1f, turns, depth, room).clamped() } ?: usual.orbit,
        room = numbers("lab_room", 8)?.let { RoomPrefs(it[0] == 1f, it[1], it[2], it[3], it[4], it[5], it[6], it[7]).clamped() } ?: usual.room,
        stereo = numbers("lab_stereo", 6)?.let {
            StereoPrefs(Crossfeed.entries.getOrElse(it[0].toInt()) { Crossfeed.OFF }, it[1], it[2], it[3], it[4] == 1f, it[5] == 1f).clamped()
        } ?: usual.stereo,
        loudness = numbers("lab_loudness", 3)?.let { (isOn, boost, compression) -> LoudnessPrefs(isOn == 1f, boost, compression).clamped() } ?: usual.loudness,
        isBypassed = numbers("lab_bypass", 1)?.single() == 1f,
        mixId = kept("lab_mix")?.takeIf { it.isNotEmpty() && it.none(Char::isWhitespace) },
    )
}

private fun row(vararg numbers: Float) = numbers.joinToString(" ")

private fun Boolean.toNumber() = if (this) 1f else 0f
