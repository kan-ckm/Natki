package app.natki.mobile.core

import org.json.JSONArray
import org.json.JSONObject

/** Everything in the Audio Lab the way someone liked it, under a name. */
data class SoundMix(val id: String, val name: String, val sound: SoundPrefs)

/** There from the beginning, so that one tap is enough to hear what the lab does. */
enum class StarterMix(val sound: SoundPrefs) {
    BASS(SoundPrefs(eq = EqPrefs(true, EqPreset.BASS.gains))),
    ORBIT(SoundPrefs(orbit = OrbitPreset.BALANCED.prefs)),
    HALL(SoundPrefs(room = RoomPreset.HALL.prefs)),
    LATE_NIGHT(SoundPrefs(eq = EqPrefs(true, EqPreset.LATE_NIGHT.gains), loudness = LoudnessPrefs(true))),
    DREAMY(SoundPrefs(room = RoomPreset.DREAMY.prefs, eq = EqPrefs(true, EqPreset.WARM.gains))),
    ;

    val id = "starter-${name.lowercase()}"
}

const val MOST_MIXES = 50
private const val MOST_MIX_NAME = 48

/** Only what is on can be heard, however the rest was left. */
private fun SoundPrefs.audible() = SoundPrefs(
    eq = if (eq.isHeard) eq else EqPrefs(),
    orbit = if (orbit.isOn) orbit else OrbitPrefs(),
    room = if (room.isOn) room else RoomPrefs(),
    stereo = stereo,
    loudness = if (loudness.isOn) loudness else LoudnessPrefs(),
)

/** Whether the main switch is on makes no difference here. */
fun SoundPrefs.soundsLike(other: SoundPrefs) = audible() == other.audible()

/** What is heard: a song may have a sound of its own in place of that of all the others. */
fun PlaybackPrefs.soundFor(tuning: SongTuning): SoundPrefs = (tuning.sound ?: sound).heard

/** A name that is taken gets a number. */
fun PlaybackPrefs.keeping(id: String, name: String, sound: SoundPrefs): PlaybackPrefs {
    val plain = name.trim().take(MOST_MIX_NAME)
    val taken = mixes.mapTo(HashSet()) { it.name }
    val free = if (plain !in taken) plain else generateSequence(2) { it + 1 }.map { "$plain $it" }.first { it !in taken }
    return copy(mixes = mixes + SoundMix(id, free, sound.forMix()))
}

fun PlaybackPrefs.withMix(mix: SoundMix) =
    copy(mixes = mixes.map { if (it.id == mix.id) SoundMix(mix.id, mix.name.trim().take(MOST_MIX_NAME), mix.sound.forMix()) else it })

fun PlaybackPrefs.withoutMix(id: String) = copy(mixes = mixes.filter { it.id != id })

/** Takes back [withoutMix]. */
fun PlaybackPrefs.withMixAt(place: Int, mix: SoundMix) = copy(mixes = mixes.toMutableList().apply { add(place.coerceIn(0, size), mix) })

private fun SoundPrefs.forMix() = copy(isBypassed = false, mixId = null)

fun SoundPrefs.toText(): String = JSONObject(numbers()).toString()

fun soundOfText(text: String?): SoundPrefs? = text?.let { attempt { JSONObject(it) }.getOrNull() }?.let(::soundOf)

private fun soundOf(kept: JSONObject) = soundOf { key -> kept.optString(key).ifEmpty { null } }

fun List<SoundMix>.toText(): String =
    JSONArray(map { mix -> JSONObject(mix.sound.numbers()).put("id", mix.id).put("name", mix.name) }).toString()

/** What can't be read is left out, the others stay. */
fun mixesOf(text: String?): List<SoundMix> {
    val all = attempt { JSONArray(text.orEmpty()) }.getOrNull() ?: return emptyList()
    return (0 until all.length()).mapNotNull { at ->
        val kept = all.optJSONObject(at) ?: return@mapNotNull null
        val id = kept.optString("id").ifEmpty { return@mapNotNull null }
        val name = kept.optString("name").ifBlank { return@mapNotNull null }
        SoundMix(id, name, soundOf(kept).forMix())
    }.distinctBy { it.id }
}
