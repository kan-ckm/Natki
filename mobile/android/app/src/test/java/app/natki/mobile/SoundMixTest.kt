package app.natki.mobile

import app.natki.mobile.core.EqPrefs
import app.natki.mobile.core.EqPreset
import app.natki.mobile.core.OrbitPrefs
import app.natki.mobile.core.OrbitPreset
import app.natki.mobile.core.PlaybackPrefs
import app.natki.mobile.core.RoomPreset
import app.natki.mobile.core.SongTuning
import app.natki.mobile.core.SoundPrefs
import app.natki.mobile.core.StarterMix
import app.natki.mobile.core.keeping
import app.natki.mobile.core.mixesOf
import app.natki.mobile.core.soundFor
import app.natki.mobile.core.soundOfText
import app.natki.mobile.core.soundsLike
import app.natki.mobile.core.toText
import app.natki.mobile.core.withMix
import app.natki.mobile.core.withMixAt
import app.natki.mobile.core.withoutMix
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SoundMixTest {
    private val night = SoundPrefs(eq = EqPrefs(true, EqPreset.LATE_NIGHT.gains), room = RoomPreset.HALL.prefs)
    private val round = SoundPrefs(orbit = OrbitPreset.EXTREME.prefs)
    private val two = PlaybackPrefs(sound = round).keeping("n", "Đêm", night).keeping("r", "Xoay", round)

    @Test
    fun mixesComeBackAsTheyWereKept() {
        assertEquals(two.mixes, mixesOf(two.mixes.toText()))
        assertEquals(emptyList<Any>(), mixesOf(null))
        assertEquals(emptyList<Any>(), mixesOf("not a list"))
        // one that is damaged doesn't take the others along
        val text = two.mixes.toText().replaceFirst("\"id\":\"n\"", "\"id\":\"\"")
        assertEquals(listOf("r"), mixesOf(text).map { it.id })
    }

    @Test
    fun aNameIsOnlyThereOnce() {
        val again = two.keeping("x", " Đêm ", night).keeping("y", "Đêm", night)
        assertEquals(listOf("Đêm", "Xoay", "Đêm 2", "Đêm 3"), again.mixes.map { it.name })
    }

    @Test
    fun whatIsOffMakesNoDifference() {
        val flat = EqPrefs(true, EqPreset.FLAT.gains)
        assertTrue(round.soundsLike(round.copy(eq = flat)))
        assertFalse(SoundPrefs(eq = flat).isSet)
        assertTrue(night.soundsLike(night.copy(orbit = OrbitPrefs(isOn = false, depth = 0.1f))))
        assertFalse(night.soundsLike(night.copy(orbit = OrbitPrefs(isOn = true, depth = 0.1f))))
    }

    @Test
    fun aSongHearsItsOwnSound() {
        val tuning = SongTuning(sound = night)
        assertFalse(tuning.isPlain)
        assertEquals(night, two.soundFor(tuning))
        assertEquals(round, two.soundFor(SongTuning()))
        assertEquals("its own sound doesn't hang on the mix", night, two.withoutMix("n").soundFor(tuning))
        assertEquals(two.mixes, two.withoutMix("n").withMixAt(0, two.mixes[0]).mixes)
        assertEquals(night, soundOfText(night.toText()))
        assertNull(soundOfText(null))
        assertNull(soundOfText("damaged"))
    }

    @Test
    fun theMainSwitchForgetsNothing() {
        val off = night.copy(isBypassed = true, mixId = "n")
        assertFalse(off.isOn)
        assertTrue(off.isSet)
        assertFalse(two.copy(sound = off).soundFor(SongTuning()).isSet)
        assertEquals(off, soundOfText(off.toText()))
        assertTrue(off.soundsLike(night))
        // a mix is only ever the sound
        assertEquals(night, two.keeping("o", "Tắt", off).mixes.last().sound)
        assertEquals(night, two.withMix(two.mixes[1].copy(sound = off)).mixes[1].sound)
    }

    @Test
    fun theOnesThereFromTheBeginningAllDoSomethingElse() {
        val all = StarterMix.entries.map { it.sound }
        assertTrue(all.all { it.isOn })
        all.forEachIndexed { at, one -> assertTrue(all.drop(at + 1).none { it.soundsLike(one) }) }
    }
}
