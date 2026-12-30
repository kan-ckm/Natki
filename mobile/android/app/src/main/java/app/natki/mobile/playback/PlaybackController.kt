package app.natki.mobile.playback

import android.content.ComponentName
import android.content.Context
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import androidx.core.content.ContextCompat
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionToken
import app.natki.mobile.core.NatkiCoreClient
import app.natki.mobile.core.StreamErrorInfo
import app.natki.mobile.core.Track
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import com.google.common.util.concurrent.ListenableFuture
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

enum class RepeatUiMode {
    OFF,
    ALL,
    ONE,
}

data class PlaybackUiState(
    val currentTrack: Track? = null,
    val queue: List<Track> = emptyList(),
    val currentIndex: Int = -1,
    val isPlaying: Boolean = false,
    val isBuffering: Boolean = false,
    val isResolving: Boolean = false,
    val positionMs: Long = 0L,
    val durationMs: Long = 0L,
    val repeatMode: RepeatUiMode = RepeatUiMode.OFF,
    val shuffleEnabled: Boolean = false,
    val sleepTimerOption: SleepTimerOption = SleepTimerOption.OFF,
    val sleepRemainingMs: Long? = null,
    val focusTimer: FocusTimerUiState = FocusTimerUiState(),
    val formatLabel: String = "",
    val error: String? = null,
    val streamError: StreamErrorInfo? = null,
)

/**
 * App-scoped owner of the queue. It must outlive the activity: music keeps playing through a rotation
 * or a swiped-away screen, and the next song is chosen here.
 */
class PlaybackController(
    private val context: Context,
    private val core: NatkiCoreClient,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var controllerFuture: ListenableFuture<MediaController>? = null
    private var mediaController: MediaController? = null
    private var progressJob: Job? = null
    private var sleepTimerJob: Job? = null
    private var focusTimerJob: Job? = null
    private var resolveJob: Job? = null
    private var highQuality = true
    private var appInForeground = true
    private var unshuffledQueue: List<Track> = emptyList()
    private var sleepDeadlineElapsedMs: Long? = null
    private var focusDeadlineElapsedMs: Long? = null

    private val listenTracker = ListenTracker(SystemClock::elapsedRealtime)

    private val _state = MutableStateFlow(PlaybackUiState())
    val state: StateFlow<PlaybackUiState> = _state.asStateFlow()

    private val playerListener = object : Player.Listener {
        override fun onIsPlayingChanged(isPlaying: Boolean) {
            _state.update { it.copy(isPlaying = isPlaying) }
            listenTracker.setPlaying(isPlaying)
            if (isPlaying && appInForeground) startProgressPolling() else stopProgressPolling()
        }

        override fun onPlaybackStateChanged(playbackState: Int) {
            val stateName = when (playbackState) {
                Player.STATE_IDLE -> "IDLE"
                Player.STATE_BUFFERING -> "BUFFERING"
                Player.STATE_READY -> "READY"
                Player.STATE_ENDED -> "ENDED"
                else -> "UNKNOWN($playbackState)"
            }
            val trackId = _state.value.currentTrack?.id ?: "-"
            NatkiLog.info(LogCategory.PLAYBACK, "Player state -> $stateName", "track=$trackId")

            val buffering = playbackState == Player.STATE_BUFFERING
            val controller = mediaController
            val duration = controller?.duration?.takeIf { it > 0L } ?: _state.value.durationMs
            _state.update { it.copy(isBuffering = buffering, durationMs = duration) }

            if (playbackState == Player.STATE_ENDED) {
                handleTrackEnded()
            }
        }

        override fun onPlayerError(error: PlaybackException) {
            val trackId = _state.value.currentTrack?.id ?: "-"
            NatkiLog.error(
                LogCategory.PLAYBACK,
                "Player error (${error.errorCodeName})",
                "track=$trackId",
                error,
            )
            _state.update {
                it.copy(
                    isPlaying = false,
                    isBuffering = false,
                    error = error.localizedMessage ?: "Playback failed.",
                )
            }
        }
    }

    init {
        connect()
    }

    private fun connect() {
        if (controllerFuture != null) return
        val token = SessionToken(context, ComponentName(context, NatkiPlaybackService::class.java))
        val listener = object : MediaController.Listener {
            override fun onDisconnected(controller: MediaController) {
                // The system killed the service; the next time the app is opened connects again
                mediaController = null
                controllerFuture = null
                _state.update { it.copy(isPlaying = false, isBuffering = false) }
            }
        }
        controllerFuture = MediaController.Builder(context, token).setListener(listener).buildAsync().also { future ->
            future.addListener(
                {
                    runCatching { future.get() }
                        .onSuccess { controller ->
                            mediaController = controller
                            controller.addListener(playerListener)
                            syncFromPlayer()
                            if (controller.isPlaying && appInForeground) {
                                startProgressPolling()
                            }
                        }
                        .onFailure { controllerFuture = null }
                },
                ContextCompat.getMainExecutor(context),
            )
        }
    }

    fun setHighQuality(enabled: Boolean) {
        highQuality = enabled
    }

    fun setAppInForeground(inForeground: Boolean) {
        appInForeground = inForeground
        if (inForeground) {
            connect()
            syncFromPlayer()
            updateSleepRemaining()
            updateFocusRemaining()
            if (_state.value.isPlaying) {
                startProgressPolling()
            }
        } else {
            stopProgressPolling()
        }
    }

    fun playFromQueue(queue: List<Track>, startIndex: Int) {
        if (queue.isEmpty()) return
        val index = startIndex.coerceIn(queue.indices)
        val selectedTrack = queue[index]
        val finalQueue: List<Track>
        val finalIndex: Int
        if (_state.value.shuffleEnabled && queue.size > 1) {
            val res = QueueLogic.enableShuffle(queue, index)
            finalQueue = res.queue
            finalIndex = res.currentIndex
            unshuffledQueue = res.unshuffled
        } else {
            finalQueue = queue
            finalIndex = index
            unshuffledQueue = if (_state.value.shuffleEnabled) queue else emptyList()
        }
        _state.update {
            it.copy(
                queue = finalQueue,
                currentIndex = finalIndex,
                currentTrack = selectedTrack,
                positionMs = 0L,
                durationMs = (selectedTrack.durationSecs ?: 0L) * 1000L,
                error = null,
                streamError = null,
            )
        }
        resolveAndPlay(selectedTrack)
    }

    fun retryCurrentTrack() {
        val current = _state.value.currentTrack ?: return
        resolveAndPlay(current)
    }

    fun togglePlayPause() {
        val controller = mediaController ?: return
        if (controller.isPlaying) {
            controller.pause()
        } else if (controller.mediaItemCount > 0) {
            controller.play()
        } else {
            _state.value.currentTrack?.let { resolveAndPlay(it) }
        }
    }

    fun seekTo(positionMs: Long) {
        val controller = mediaController ?: return
        val target = positionMs.coerceAtLeast(0L)
        controller.seekTo(target)
        _state.update { it.copy(positionMs = target) }
    }

    fun skipNext() {
        val snapshot = _state.value
        if (snapshot.queue.isEmpty()) return
        val nextIndex = if (snapshot.currentIndex + 1 < snapshot.queue.size) {
            snapshot.currentIndex + 1
        } else if (snapshot.repeatMode == RepeatUiMode.ALL) {
            0
        } else {
            return
        }
        jumpToQueueIndex(nextIndex)
    }

    fun skipPrevious() {
        val controller = mediaController
        if (controller != null && controller.currentPosition > 3_000L) {
            seekTo(0L)
            return
        }
        val snapshot = _state.value
        if (snapshot.queue.isEmpty()) return
        val prevIndex = if (snapshot.currentIndex - 1 >= 0) {
            snapshot.currentIndex - 1
        } else if (snapshot.repeatMode == RepeatUiMode.ALL) {
            snapshot.queue.lastIndex
        } else {
            0
        }
        jumpToQueueIndex(prevIndex)
    }

    fun jumpToQueueIndex(index: Int) {
        val snapshot = _state.value
        if (index !in snapshot.queue.indices) return
        val track = snapshot.queue[index]
        _state.update {
            it.copy(
                currentIndex = index,
                currentTrack = track,
                positionMs = 0L,
                durationMs = (track.durationSecs ?: 0L) * 1000L,
                error = null,
                streamError = null,
            )
        }
        resolveAndPlay(track)
    }

    fun toggleShuffle() {
        val snapshot = _state.value
        if (!snapshot.shuffleEnabled) {
            val res = QueueLogic.enableShuffle(snapshot.queue, snapshot.currentIndex)
            unshuffledQueue = res.unshuffled
            _state.update {
                it.copy(
                    shuffleEnabled = true,
                    queue = res.queue,
                    currentIndex = res.currentIndex,
                )
            }
        } else {
            val restored = QueueLogic.disableShuffle(
                unshuffled = unshuffledQueue,
                currentTrackId = snapshot.currentTrack?.id,
                fallbackQueue = snapshot.queue,
                fallbackIndex = snapshot.currentIndex,
            )
            unshuffledQueue = emptyList()
            _state.update {
                it.copy(
                    shuffleEnabled = false,
                    queue = restored.queue,
                    currentIndex = restored.currentIndex,
                )
            }
        }
    }

    fun playNext(track: Track) {
        val snapshot = _state.value
        if (snapshot.queue.isEmpty() || snapshot.currentTrack == null) {
            playFromQueue(listOf(track), 0)
            return
        }
        val next = QueueLogic.insertPlayNext(snapshot.queue, snapshot.currentIndex, track)
        _state.update { it.copy(queue = next.queue, currentIndex = next.currentIndex) }
        if (snapshot.shuffleEnabled && unshuffledQueue.isNotEmpty()) {
            unshuffledQueue = unshuffledQueue + track
        }
    }

    fun addToQueue(track: Track) {
        val snapshot = _state.value
        if (snapshot.queue.isEmpty() || snapshot.currentTrack == null) {
            playFromQueue(listOf(track), 0)
            return
        }
        val next = QueueLogic.appendToQueue(snapshot.queue, snapshot.currentIndex, track)
        _state.update { it.copy(queue = next.queue, currentIndex = next.currentIndex) }
        if (snapshot.shuffleEnabled && unshuffledQueue.isNotEmpty()) {
            unshuffledQueue = unshuffledQueue + track
        }
    }

    fun removeFromQueue(index: Int) {
        val snapshot = _state.value
        if (index == snapshot.currentIndex) return
        val next = QueueLogic.removeAt(snapshot.queue, snapshot.currentIndex, index)
        _state.update { it.copy(queue = next.queue, currentIndex = next.currentIndex) }
    }

    fun moveQueueItem(fromIndex: Int, toIndex: Int) {
        val snapshot = _state.value
        val next = QueueLogic.moveItem(snapshot.queue, snapshot.currentIndex, fromIndex, toIndex)
        _state.update { it.copy(queue = next.queue, currentIndex = next.currentIndex) }
    }

    fun clearUpcomingQueue() {
        val snapshot = _state.value
        val next = QueueLogic.clearUpcoming(snapshot.queue, snapshot.currentIndex)
        unshuffledQueue = next.queue
        _state.update { it.copy(queue = next.queue, currentIndex = next.currentIndex) }
    }

    fun setSleepTimer(option: SleepTimerOption) {
        sleepTimerJob?.cancel()
        sleepTimerJob = null
        sleepDeadlineElapsedMs = null

        val durationMs = option.durationMs
        if (option == SleepTimerOption.OFF) {
            _state.update { it.copy(sleepTimerOption = SleepTimerOption.OFF, sleepRemainingMs = null) }
            return
        }
        if (option == SleepTimerOption.END_OF_TRACK) {
            _state.update { it.copy(sleepTimerOption = SleepTimerOption.END_OF_TRACK, sleepRemainingMs = null) }
            return
        }
        if (durationMs != null) {
            sleepDeadlineElapsedMs = SystemClock.elapsedRealtime() + durationMs
            _state.update {
                it.copy(
                    sleepTimerOption = option,
                    sleepRemainingMs = durationMs,
                )
            }
            sleepTimerJob = scope.launch {
                while (isActive) {
                    val deadline = sleepDeadlineElapsedMs ?: break
                    val remaining = (deadline - SystemClock.elapsedRealtime()).coerceAtLeast(0L)
                    if (remaining == 0L) {
                        mediaController?.pause()
                        sleepDeadlineElapsedMs = null
                        _state.update {
                            it.copy(
                                sleepTimerOption = SleepTimerOption.OFF,
                                sleepRemainingMs = null,
                            )
                        }
                        NatkiLog.info(LogCategory.PLAYBACK, "Sleep timer finished -> paused")
                        break
                    }
                    if (appInForeground) {
                        _state.update { it.copy(sleepRemainingMs = remaining) }
                    }
                    delay(1_000L.coerceAtMost(remaining))
                }
            }
        }
    }

    fun setFocusPreset(preset: FocusPreset) {
        cancelFocusJob()
        _state.update { it.copy(focusTimer = FocusTimerLogic.selectPreset(it.focusTimer, preset)) }
    }

    fun setFocusAutoPause(enabled: Boolean) {
        _state.update { it.copy(focusTimer = it.focusTimer.copy(autoPauseOnEnd = enabled)) }
    }

    fun resetFocusTimer() {
        cancelFocusJob()
        _state.update { it.copy(focusTimer = FocusTimerLogic.reset(it.focusTimer)) }
    }

    fun toggleFocusTimer() {
        val current = _state.value.focusTimer
        val now = SystemClock.elapsedRealtime()
        if (current.isRunning) {
            val deadline = focusDeadlineElapsedMs
            cancelFocusJob()
            _state.update { it.copy(focusTimer = FocusTimerLogic.pause(current, deadline, now)) }
            return
        }

        val (started, deadline) = FocusTimerLogic.start(current, now)
        focusDeadlineElapsedMs = deadline
        _state.update { it.copy(focusTimer = started) }
        focusTimerJob?.cancel()
        focusTimerJob = scope.launch {
            while (isActive) {
                val targetDeadline = focusDeadlineElapsedMs ?: break
                val remaining = FocusTimerLogic.remainingFromDeadline(targetDeadline, SystemClock.elapsedRealtime())
                if (remaining == 0L) {
                    focusDeadlineElapsedMs = null
                    val shouldPause = _state.value.focusTimer.autoPauseOnEnd
                    if (shouldPause) {
                        mediaController?.pause()
                    }
                    _state.update { it.copy(focusTimer = FocusTimerLogic.complete(it.focusTimer)) }
                    NatkiLog.info(
                        LogCategory.PLAYBACK,
                        "Focus session completed",
                        "preset=${started.preset.minutes}m, autoPause=$shouldPause",
                    )
                    break
                }
                if (appInForeground) {
                    _state.update { it.copy(focusTimer = it.focusTimer.copy(remainingMs = remaining)) }
                }
                delay(1_000L.coerceAtMost(remaining))
            }
        }
    }

    private fun cancelFocusJob() {
        focusTimerJob?.cancel()
        focusTimerJob = null
        focusDeadlineElapsedMs = null
    }

    private fun updateFocusRemaining() {
        val deadline = focusDeadlineElapsedMs ?: return
        val remaining = FocusTimerLogic.remainingFromDeadline(deadline, SystemClock.elapsedRealtime())
        _state.update { it.copy(focusTimer = it.focusTimer.copy(remainingMs = remaining)) }
    }

    fun cycleRepeatMode() {
        val next = when (_state.value.repeatMode) {
            RepeatUiMode.OFF -> RepeatUiMode.ALL
            RepeatUiMode.ALL -> RepeatUiMode.ONE
            RepeatUiMode.ONE -> RepeatUiMode.OFF
        }
        _state.update { it.copy(repeatMode = next) }
        mediaController?.repeatMode = if (next == RepeatUiMode.ONE) {
            Player.REPEAT_MODE_ONE
        } else {
            Player.REPEAT_MODE_OFF
        }
    }

    fun clearError() {
        _state.update { it.copy(error = null, streamError = null) }
    }

    private fun updateSleepRemaining() {
        val deadline = sleepDeadlineElapsedMs ?: return
        val remaining = (deadline - SystemClock.elapsedRealtime()).coerceAtLeast(0L)
        _state.update { it.copy(sleepRemainingMs = remaining) }
    }

    private fun finishListen(reachedEnd: Boolean = false) {
        val listen = listenTracker.finish() ?: return
        scope.launch { core.recordListen(listen.track, listen.startedAtMs, listen.listenedMs, reachedEnd) }
    }

    private fun handleTrackEnded() {
        finishListen(reachedEnd = true)
        val snapshot = _state.value
        if (snapshot.sleepTimerOption == SleepTimerOption.END_OF_TRACK) {
            _state.update {
                it.copy(
                    isPlaying = false,
                    sleepTimerOption = SleepTimerOption.OFF,
                    sleepRemainingMs = null,
                )
            }
            NatkiLog.info(LogCategory.PLAYBACK, "Sleep timer (end of track) -> stopped")
            return
        }
        when (snapshot.repeatMode) {
            RepeatUiMode.ONE -> {
                seekTo(0L)
                mediaController?.play()
            }
            RepeatUiMode.ALL -> {
                if (snapshot.queue.isNotEmpty()) {
                    val next = (snapshot.currentIndex + 1) % snapshot.queue.size
                    jumpToQueueIndex(next)
                }
            }
            RepeatUiMode.OFF -> {
                if (snapshot.currentIndex + 1 < snapshot.queue.size) {
                    jumpToQueueIndex(snapshot.currentIndex + 1)
                } else {
                    _state.update { it.copy(isPlaying = false) }
                }
            }
        }
    }

    private fun resolveAndPlay(track: Track) {
        resolveJob?.cancel()
        finishListen()
        resolveJob = scope.launch {
            NatkiLog.info(LogCategory.PLAYBACK, "Starting track ${track.id}", track.title)
            _state.update {
                it.copy(
                    isResolving = true,
                    isBuffering = true,
                    error = null,
                    streamError = null,
                )
            }
            val result = core.resolveStream(track.id, highQuality)
            result.onSuccess { stream ->
                val controller = mediaController
                if (controller == null) {
                    _state.update {
                        it.copy(
                            isResolving = false,
                            isBuffering = false,
                            error = "Audio service is still starting.",
                        )
                    }
                    return@onSuccess
                }

                // Forward per-stream headers (User-Agent, etc.) to Media3's HTTP factory
                val headersBundle = Bundle().apply {
                    stream.headers.forEach { (k, v) -> putString(k, v) }
                }
                val args = Bundle().apply {
                    putBundle(NatkiPlaybackService.EXTRA_HEADERS, headersBundle)
                }
                controller.sendCustomCommand(
                    SessionCommand(NatkiPlaybackService.ACTION_SET_HEADERS, Bundle.EMPTY),
                    args,
                )

                val metadata = MediaMetadata.Builder()
                    .setTitle(track.title)
                    .setArtist(track.artist)
                    .setAlbumTitle(track.album.ifBlank { null })
                    .setArtworkUri(track.thumbnail.takeIf { it.isNotBlank() }?.let(Uri::parse))
                    .build()

                val mediaItem = MediaItem.Builder()
                    .setMediaId(track.id)
                    .setUri(stream.url)
                    .setMediaMetadata(metadata)
                    .setCustomCacheKey(stream.cacheKey)
                    .apply {
                        if (stream.isHls) setMimeType(MimeTypes.APPLICATION_M3U8)
                    }
                    .build()

                controller.setMediaItem(mediaItem)
                controller.repeatMode = if (_state.value.repeatMode == RepeatUiMode.ONE) {
                    Player.REPEAT_MODE_ONE
                } else {
                    Player.REPEAT_MODE_OFF
                }
                controller.prepare()
                controller.play()

                _state.update {
                    it.copy(
                        isResolving = false,
                        formatLabel = stream.formatLabel,
                        durationMs = stream.approxDurationSecs?.let { secs -> (secs * 1000.0).toLong() }
                            ?: it.durationMs,
                    )
                }
                val startedAtMs = core.recordPlay(track)
                listenTracker.start(track, startedAtMs, controller.isPlaying)
            }.onFailure { err ->
                val raw = err.message ?: ""
                val clean = raw
                    .removePrefix("detail=")
                    .replace("Message: detail=", "")
                    .trim()
                val classified = runCatching { core.classifyStreamError(clean) }.getOrNull()
                _state.update {
                    it.copy(
                        isResolving = false,
                        isBuffering = false,
                        isPlaying = false,
                        error = clean.ifBlank { "Unable to stream this track right now." },
                        streamError = classified,
                    )
                }
            }
        }
    }

    private fun startProgressPolling() {
        if (!appInForeground || progressJob?.isActive == true) return
        progressJob = scope.launch {
            while (isActive && appInForeground) {
                syncFromPlayer()
                delay(250L)
            }
        }
    }

    private fun stopProgressPolling() {
        progressJob?.cancel()
        progressJob = null
    }

    private fun syncFromPlayer() {
        val controller = mediaController ?: return
        _state.update {
            it.copy(
                isPlaying = controller.isPlaying,
                positionMs = controller.currentPosition.coerceAtLeast(0L),
                durationMs = controller.duration.takeIf { d -> d > 0L } ?: it.durationMs,
            )
        }
    }
}
