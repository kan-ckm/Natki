package app.natki.mobile

import app.natki.mobile.core.ListeningPeriod
import app.natki.mobile.core.Track
import app.natki.mobile.core.listeningStats
import app.natki.mobile.core.listeningStreak
import app.natki.mobile.core.offline.PlayRecord
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneOffset
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ListeningTest {
    private val now = at(31, 20)

    private fun at(day: Int, hour: Int) = LocalDateTime.of(2026, 12, day, hour, 0).toInstant(ZoneOffset.UTC).toEpochMilli()

    private fun play(id: String, artist: String, day: Int, hour: Int, minutes: Long = 3) =
        PlayRecord(Track(id, id, artist), at(day, hour), minutes * 60_000L)

    private val plays = listOf(
        play("a", "X", 31, 9), play("a", "X", 31, 9), play("b", "Y", 30, 22), play("c", "Y", 30, 9), play("d", "Y", 29, 7), play("e", "Z", 10, 9, minutes = 10),
    )

    @Test
    fun countsOnlyThePeriodAskedFor() {
        val week = listeningStats(plays, ListeningPeriod.WEEK, now, ZoneOffset.UTC)
        assertEquals(15L, week.minutes)
        assertEquals(5, week.plays)
        assertEquals(4, week.songs)
        assertEquals("a" to 2, week.topSongs.first().let { it.first.id to it.second })
        assertEquals(listOf("Y" to 3, "X" to 2), week.topArtists)
        assertEquals(9, week.peakHour)
        assertEquals(3, week.hourly[9])
        assertEquals(25L, listeningStats(plays, ListeningPeriod.ALL, now, ZoneOffset.UTC).minutes)
        assertNull("Nothing heard has no busiest hour", listeningStats(emptyList(), ListeningPeriod.ALL, now, ZoneOffset.UTC).peakHour)
    }

    @Test
    fun aQuietMorningDoesNotEndTheStreak() {
        assertEquals(3, listeningStreak(plays, LocalDate.of(2026, 12, 31), ZoneOffset.UTC))
        assertEquals(3, listeningStreak(plays, LocalDate.of(2027, 1, 1), ZoneOffset.UTC))
        assertEquals(0, listeningStreak(plays, LocalDate.of(2027, 1, 2), ZoneOffset.UTC))
    }
}
