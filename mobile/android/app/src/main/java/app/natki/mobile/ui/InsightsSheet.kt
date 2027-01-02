package app.natki.mobile.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.ListeningPeriod
import app.natki.mobile.core.ListeningStats
import app.natki.mobile.core.listeningStats
import app.natki.mobile.core.listeningStreak
import app.natki.mobile.core.offline.PlayRecord
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import java.time.LocalDate
import kotlin.math.max

@Composable
fun InsightsRow(actions: ProfileActions) {
    val colors = NatkiTheme.colors
    val words = NatkiTheme.strings.screens.profile
    var open by remember { mutableStateOf(false) }
    Column(modifier = Modifier.clip(RoundedCornerShape(20.dp)).background(colors.surface)) {
        SettingRow(R.drawable.ic_chart, words.insights, Modifier.clickable { open = true }, words.insightsNote) {
            Glyph(R.drawable.ic_chevron, null, colors.textTertiary, 16.dp)
        }
    }
    if (open) InsightsSheet(actions) { open = false }
}

@Composable
private fun InsightsSheet(actions: ProfileActions, onDismiss: () -> Unit) {
    val words = NatkiTheme.strings.screens.profile
    val plays by produceState<List<PlayRecord>?>(null) { value = actions.listens() }
    var period by remember { mutableStateOf(ListeningPeriod.MONTH) }
    NatkiSheet(onDismiss, title = words.insights) {
        NatkiDropletSegmentedBar(
            items = ListeningPeriod.entries,
            selected = period,
            onSelect = { period = it },
            label = {
                when (it) {
                    ListeningPeriod.WEEK -> words.week
                    ListeningPeriod.MONTH -> words.month
                    ListeningPeriod.ALL -> words.allTime
                }
            },
        )
        val heard = plays ?: return@NatkiSheet
        val stats = remember(heard, period) { listeningStats(heard, period, System.currentTimeMillis()) }
        if (stats.plays == 0) {
            PlanetNote(title = words.nothingYet, modifier = Modifier.fillMaxWidth().padding(vertical = 24.dp))
        } else {
            Numbers(stats, remember(heard) { listeningStreak(heard, LocalDate.now()) })
            Rhythm(stats)
            TopSongs(stats, actions)
            TopArtists(stats)
        }
    }
}

@Composable
private fun Numbers(stats: ListeningStats, streak: Int) {
    val words = NatkiTheme.strings.screens.profile
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Number(stats.minutes.toString(), words.minutes)
        Number(stats.plays.toString(), words.plays)
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Number(stats.songs.toString(), words.songs)
        Number(streak.toString(), words.streak)
    }
}

@Composable
private fun RowScope.Number(value: String, label: String) {
    val colors = NatkiTheme.colors
    Column(modifier = Modifier.weight(1f).clip(RoundedCornerShape(18.dp)).background(colors.surface).padding(horizontal = 16.dp, vertical = 13.dp)) {
        Text(value, style = NatkiTypography.display(26f, colors.textPrimary).copy(fontFeatureSettings = "tnum"), maxLines = 1)
        Text(label, color = colors.textSecondary, fontSize = 12.5.sp)
    }
}

/** When in the day the music plays, the busiest hour lit. */
@Composable
private fun Rhythm(stats: ListeningStats) {
    val colors = NatkiTheme.colors
    Card(NatkiTheme.strings.screens.profile.rhythm) {
        Canvas(modifier = Modifier.fillMaxWidth().height(72.dp).padding(horizontal = 8.dp)) {
            val step = size.width / stats.hourly.size
            val most = stats.hourly.max().coerceAtLeast(1)
            val width = step - 3.dp.toPx()
            stats.hourly.forEachIndexed { hour, count ->
                val height = (size.height * count / most).coerceAtLeast(3.dp.toPx())
                drawRoundRect(
                    color = if (hour == stats.peakHour) colors.accent else colors.textPrimary.copy(alpha = if (count > 0) 0.32f else 0.1f),
                    topLeft = Offset(hour * step + (step - width) / 2f, size.height - height),
                    size = Size(width, height),
                    cornerRadius = CornerRadius(width / 2f),
                )
            }
        }
        Row(modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp), horizontalArrangement = Arrangement.SpaceBetween) {
            listOf("00", "06", "12", "18", "23").forEach { Text(it, style = NatkiTypography.mono(10.5f, colors.textTertiary)) }
        }
    }
}

@Composable
private fun TopSongs(stats: ListeningStats, actions: ProfileActions) {
    val words = NatkiTheme.strings.screens.profile
    val songs = stats.topSongs.map { it.first }
    Card(words.topSongs) {
        stats.topSongs.forEachIndexed { index, (own, plays) ->
            val song = own.shown()
            CoverRow(
                title = song.title,
                detail = song.artist,
                onClick = { actions.play(songs, index) },
                trailing = { Text(words.playCount(plays), style = NatkiTypography.mono(11.5f, NatkiTheme.colors.textSecondary)) },
            ) { ArtworkBox(song.thumbnail, 46.dp, 10.dp) }
        }
    }
}

@Composable
private fun TopArtists(stats: ListeningStats) {
    val colors = NatkiTheme.colors
    val words = NatkiTheme.strings.screens.profile
    Card(words.topArtists) {
        stats.topArtists.forEachIndexed { index, (artist, plays) ->
            Row(modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("${index + 1}", style = NatkiTypography.mono(12f, colors.textTertiary), modifier = Modifier.width(24.dp))
                Text(artist, color = colors.textPrimary, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                Text(words.playCount(plays), style = NatkiTypography.mono(11.5f, colors.textSecondary))
            }
        }
    }
}

@Composable
private fun Card(title: String, content: @Composable () -> Unit) {
    val colors = NatkiTheme.colors
    Column(
        modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(18.dp)).background(colors.surface).padding(horizontal = 8.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(title, color = colors.textPrimary, fontSize = 15.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 8.dp).padding(bottom = 4.dp))
        content()
    }
}
