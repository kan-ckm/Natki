package app.natki.mobile.core

import androidx.compose.foundation.layout.size
import app.natki.mobile.core.offline.PlayRecord
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId

/** The same three as InsightsPeriod in native/src/pages/insights.rs. */
enum class ListeningPeriod(val days: Long?) { WEEK(7), MONTH(30), ALL(null) }

data class ListeningStats(
    val minutes: Long,
    val plays: Int,
    val songs: Int,
    /** Plays per hour of the day, 24 of them. */
    val hourly: List<Int>,
    val peakHour: Int?,
    val topSongs: List<Pair<Track, Int>>,
    val topArtists: List<Pair<String, Int>>,
)

fun listeningStats(plays: List<PlayRecord>, period: ListeningPeriod, nowMs: Long, zone: ZoneId = ZoneId.systemDefault()): ListeningStats {
    val since = period.days?.let { nowMs - it * DAY_MS } ?: Long.MIN_VALUE
    val counted = plays.filter { it.playedAtMs in since..nowMs }
    val hourly = IntArray(24)
    counted.forEach { hourly[Instant.ofEpochMilli(it.playedAtMs).atZone(zone).hour]++ }
    val songs = counted.groupBy { it.track.id }.values.map { it.first().track to it.size }
    val artists = counted.filter { it.track.artist.isNotBlank() }.groupingBy { it.track.artist }.eachCount().toList()
    return ListeningStats(
        minutes = counted.sumOf { it.listenedMs } / 60_000L,
        plays = counted.size,
        songs = songs.size,
        hourly = hourly.toList(),
        peakHour = hourly.indices.maxByOrNull { hourly[it] }?.takeIf { hourly[it] > 0 },
        topSongs = songs.sortedWith(compareByDescending<Pair<Track, Int>> { it.second }.thenBy { it.first.title }).take(TOP),
        topArtists = artists.sortedWith(compareByDescending<Pair<String, Int>> { it.second }.thenBy { it.first }).take(TOP),
    )
}

/** Days in a row with music, up to today, or yesterday while today is still quiet. */
fun listeningStreak(plays: List<PlayRecord>, today: LocalDate, zone: ZoneId = ZoneId.systemDefault()): Int {
    val days = plays.mapTo(HashSet()) { Instant.ofEpochMilli(it.playedAtMs).atZone(zone).toLocalDate() }
    val last = if (today in days) today else today.minusDays(1)
    return generateSequence(last) { it.minusDays(1) }.takeWhile { it in days }.count()
}

private const val DAY_MS = 86_400_000L
private const val TOP = 5
