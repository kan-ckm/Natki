package app.natki.mobile.ui.guide

import android.content.Context
import androidx.annotation.DrawableRes
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.natki.mobile.R
import app.natki.mobile.core.LyricLineUi
import app.natki.mobile.core.LyricsData
import app.natki.mobile.core.Track
import app.natki.mobile.core.offline.DownloadOrigin
import app.natki.mobile.core.offline.OfflineSong
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.playback.PlaybackUiState
import app.natki.mobile.playback.RepeatUiMode

private class Sample(val title: String, val artist: String, val secs: Long, @DrawableRes val cover: Int)

/** The songs of the desktop's first run, SONGS in native/src/shell/onboarding/stage.rs. */
private val SAMPLES = listOf(
    Sample("Midnight Echoes", "Nova Lane", 214, R.drawable.sample_midnight_echoes),
    Sample("Paper Moons", "Ida Vale", 187, R.drawable.sample_paper_moons),
    Sample("Glass Garden", "Kite & Co", 241, R.drawable.sample_glass_garden),
    Sample("Slow Tide", "Harbor Nine", 263, R.drawable.sample_slow_tide),
    Sample("Late Trains", "The Overpass", 198, R.drawable.sample_late_trains),
    Sample("Soft Static", "June Arcade", 225, R.drawable.sample_soft_static),
)

private val WORDS = listOf(
    "City lights go soft and low",
    "Every window knows your name",
    "Let the quiet carry on",
    "Midnight echoes, stay a while",
    "Turn it up and drift along",
    "We have nowhere else to be",
)
private const val LINE_MS = 4_000L

internal fun sampleSongs(context: Context): List<Track> = SAMPLES.map {
    Track("sample-${it.title}", it.title, it.artist, durationSecs = it.secs, thumbnail = "android.resource://${context.packageName}/${it.cover}")
}

internal val SampleLyrics = LyricsData("Natki", isSynced = true, lines = List(60) { LyricLineUi(it * LINE_MS, WORDS[it % WORDS.size]) })

/** A Natki to try things in: it answers like the real one, without a sound, and nothing of it is kept or loaded. */
@Stable
internal class SampleApp(val songs: List<Track>) {
    var playback by mutableStateOf(PlaybackUiState(songs.first(), songs, 0, isPlaying = true, durationMs = lengthOf(songs.first())))
        private set
    var placeMs by mutableLongStateOf(3 * LINE_MS)
        private set
    var liked by mutableStateOf(emptySet<String>())
        private set
    var downloads by mutableStateOf(emptyMap<String, OfflineSong>())
        private set
    var downloaded by mutableStateOf(emptyMap<String, Float>())
        private set

    fun play(index: Int) {
        val song = playback.queue.getOrNull(index) ?: return
        playback = playback.copy(currentTrack = song, currentIndex = index, isPlaying = true, durationMs = lengthOf(song))
        placeMs = 0L
    }

    fun skip(by: Int) = play(playback.currentIndex + by)

    /** Right behind the one that plays, wherever it was. */
    fun playNext(song: Track) {
        val now = playback.currentTrack
        if (song == now) return
        val others = playback.queue - song
        val at = others.indexOf(now)
        playback = playback.copy(queue = others.toMutableList().apply { add(at + 1, song) }, currentIndex = at)
    }

    fun hurry(isOn: Boolean) {
        playback = playback.copy(speed = if (isOn) 2f else 1f)
    }

    fun togglePlaying() {
        playback = playback.copy(isPlaying = !playback.isPlaying)
    }

    fun toggleShuffle() {
        playback = playback.copy(shuffleEnabled = !playback.shuffleEnabled)
    }

    fun cycleRepeat() {
        val modes = RepeatUiMode.entries
        playback = playback.copy(repeatMode = modes[(playback.repeatMode.ordinal + 1) % modes.size])
    }

    fun seek(toMs: Long) {
        placeMs = toMs
    }

    fun toggleLike(song: Track) {
        liked = if (song.id in liked) liked - song.id else liked + song.id
    }

    fun move(from: Int, to: Int) = queue(playback.queue.toMutableList().apply { add(to, removeAt(from)) })

    fun remove(index: Int) = queue(playback.queue.filterIndexed { at, _ -> at != index })

    fun clearUpcoming() = queue(playback.queue.take(playback.currentIndex + 1))

    private fun queue(songs: List<Track>) {
        playback = playback.copy(queue = songs)
    }

    /** What time does to it: the song goes on, and so do the downloads. */
    fun passes(ms: Long) {
        if (playback.isPlaying) placeMs = (placeMs + (ms * playback.speed).toLong()) % playback.durationMs
        downloads.values.filter { it.status == OfflineStatus.DOWNLOADING }.forEach { song ->
            val share = (downloaded[song.track.id] ?: 0f) + ms / DOWNLOAD_MS
            downloaded = downloaded + (song.track.id to share)
            if (share >= 1f) downloads = downloads + (song.track.id to song.copy(status = OfflineStatus.READY))
        }
    }

    fun download(wanted: List<Track>) {
        downloads = downloads + wanted.filter { it.id !in downloads }.associate { it.id to OfflineSong(it, OfflineStatus.DOWNLOADING, DownloadOrigin.MANUAL, 0L) }
    }

    fun forget(ids: Set<String>) {
        downloads = downloads - ids
        downloaded = downloaded - ids
    }

    private companion object {
        const val DOWNLOAD_MS = 2_200f

        fun lengthOf(song: Track) = (song.durationSecs ?: 0L) * 1_000L
    }
}
