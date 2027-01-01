package app.natki.mobile.core

import app.natki.mobile.core.offline.PlayRecord
import java.time.Instant
import java.time.ZoneId

enum class HistoryDay { TODAY, YESTERDAY, THIS_WEEK, EARLIER }

/** Plays from new to old under the day they belong to, a song played several times that day only once. */
fun historyByDay(plays: List<PlayRecord>, nowMs: Long, zone: ZoneId = ZoneId.systemDefault()): List<Pair<HistoryDay, List<Track>>> {
    fun day(ms: Long) = Instant.ofEpochMilli(ms).atZone(zone).toLocalDate()
    val today = day(nowMs)
    return plays.groupBy { play ->
        val date = day(play.playedAtMs)
        when {
            // A clock that was set back leaves plays from tomorrow
            !date.isBefore(today) -> HistoryDay.TODAY
            date == today.minusDays(1) -> HistoryDay.YESTERDAY
            date.isAfter(today.minusDays(7)) -> HistoryDay.THIS_WEEK
            else -> HistoryDay.EARLIER
        }
    }.toSortedMap().map { (day, those) -> day to those.map { it.track }.distinctBy { it.id } }
}
