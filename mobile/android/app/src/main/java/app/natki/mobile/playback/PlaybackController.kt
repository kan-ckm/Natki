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
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionToken
import app.natki.mobile.core.NatkiCoreClient
import app.natki.mobile.core.PersonalStore
import app.natki.mobile.core.PlaybackPrefs
import app.natki.mobile.core.ResolvedStream
import app.natki.mobile.core.SongVideo
import app.natki.mobile.core.StorageTrouble
import app.natki.mobile.core.StreamErrorInfo
import app.natki.mobile.core.StreamErrorKindUi
import app.natki.mobile.core.Track
import app.natki.mobile.core.attempt
import app.natki.mobile.core.db.QueueStore
import app.natki.mobile.core.isNoRoom
import app.natki.mobile.core.soundFor
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import com.google.common.util.concurrent.ListenableFuture
import kotlin.math.pow
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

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
    /** Goes up when something was written to the library from here: a play, a while after the song was chosen, or a like. */
    val saves: Int = 0,
    /** The song that was passed over because it wouldn't play, until someone has been told. */
    val skipped: Track? = null,
    /** The same for a song whose video is gone, so that another upload of it plays. */
    val replaced: Track? = null,
    /** How fast the song goes by, for whatever moves along with it. */
    val speed: Float = 1f,
    /** For how long a song runs into the next one. Zero when it doesn't, as when it is repeated or the last one tonight. */
    val crossfadeSecs: Int = 0,
    /** The album, playlist or artist the queue was started from. */
    val source: String? = null,
)

/** A song that is ready to be played, as it is meant to sound. */
class NextSong(val item: MediaItem, val headers: Map<String, String>, val volume: Float, val parameters: PlaybackParameters)

/** Plays two songs at once while one runs into the other. */
interface SongMixer {
    /** [next] is about to come in, and is loaded so that it starts without a wait. */
    fun getReady(next: NextSong, seconds: Float)

    fun runInto(next: NextSong, seconds: Float)
}

/** Everything but the place in the song, which moves four times a second and would redraw every screen with it. */
fun PlaybackUiState.withoutPlace(): PlaybackUiState = copy(positionMs = 0L)

/**
 * App-scoped owner of the queue. It must outlive the activity: music keeps playing through a rotation
 * or a swiped-away screen, and the next song is chosen here.
 */
class PlaybackController(
    private val context: Context,
    private val core: NatkiCoreClient,
    private val personal: PersonalStore,
    private val queueStore: QueueStore,
    storage: StorageTrouble,
) {
    /** The bass of what is heard, for the player to move with. */
    val beat = BeatMeter()

    val sound = SoundControl()

    /** The service, as long as it is there. */
    var mixer: SongMixer? = null
    private var isRunningInto = false

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate + storage.behind)
    private var controllerFuture: ListenableFuture<MediaController>? = null
    private var mediaController: MediaController? = null
    private var progressJob: Job? = null
    private var sleepTimerJob: Job? = null
    private var focusTimerJob: Job? = null
    private var resolveJob: Job? = null
    private var placeJob: Job? = null
    private var highQuality = true
    private var prefs = PlaybackPrefs()
    private var hideAi = false
    private var loudnessDb: Double? = null
    /** What the player was given. Asked itself, it leaves out where the sound comes from. */
    private var playingItem: MediaItem? = null
    private var moreJob: Job? = null
    /** The queue ran out before more songs were there. */
    private var waitsForMore = false
    private var failures = 0
    private var appInForeground = false
    private val isConnected = MutableStateFlow(false)
    private val isRestored = CompletableDeferred<Unit>()
    private var unshuffledQueue: List<Track> = emptyList()
    /** The collection all of which is in the queue, and whose songs may still be loading. */
    private var growsWith: String? = null
    /** For as long as a finger stays on the button for the next song. */
    private var isHurrying = false
    private var savedSongs: List<Track>? = null
    /** One write at a time and in order, so an older place never lands on top of a newer one. */
    private val saveOrder = Dispatchers.IO.limitedParallelism(1)
    private var sleepDeadlineElapsedMs: Long? = null
    private var focusDeadlineElapsedMs: Long? = null

    private val listenTracker = ListenTracker(SystemClock::elapsedRealtime)
    private val linkRenewal = LinkRenewal(SystemClock::elapsedRealtime)

    private val _state = MutableStateFlow(PlaybackUiState())
    val state: StateFlow<PlaybackUiState> = _state.asStateFlow()

    private val playerListener = object : Player.Listener {
        override fun onIsPlayingChanged(isPlaying: Boolean) {
            _state.update { it.copy(isPlaying = isPlaying) }
            listenTracker.setPlaying(isPlaying)
            if (isPlaying && appInForeground) startProgressPolling() else stopProgressPolling()
            if (isPlaying) startSavingPlace() else stopSavingPlace()
            if (isPlaying) failures = 0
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
            if (error.errorCode == PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS && renewLink()) return
            if (error.errorCode !in NO_CONNECTION && skipFailed()) return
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
        scope.launch {
            attempt { withContext(saveOrder) { queueStore.load() } }
                .onSuccess { saved -> if (saved != null) restore(saved) }
                .onFailure { NatkiLog.warn(LogCategory.PLAYBACK, "The last queue could not be read", throwable = it) }
            isRestored.complete(Unit)
            keepQueueSaved()
        }
        scope.launch { personal.state.map { it.edits }.distinctUntilChanged().collect { showNames() } }
        scope.launch { personal.state.map { it.tunings }.distinctUntilChanged().collect { applyTuning() } }
        scope.launch { combine(personal.state, _state.map { it.currentTrack?.id }, ::Pair).distinctUntilChanged().collect { applyMix() } }
        scope.launch {
            _state.map { it.repeatMode to it.sleepTimerOption }.distinctUntilChanged().collect { applyCrossfade() }
        }
    }

    private fun parametersOf(songId: String): PlaybackParameters =
        personal.state.value.tuning(songId).let { PlaybackParameters(if (isHurrying) maxOf(it.speed, HURRY_SPEED) else it.speed, 2f.pow(it.semitones / 12f)) }

    /** Goes through the song twice as fast while [isOn], and on as before after that. */
    fun hurry(isOn: Boolean) {
        if (isHurrying == isOn) return
        isHurrying = isOn
        applyTuning()
    }

    private fun applyTuning() {
        val songId = _state.value.currentTrack?.id ?: return
        val parameters = parametersOf(songId)
        _state.update { it.copy(speed = parameters.speed) }
        mediaController?.takeIf { it.currentMediaItem?.mediaId == songId }?.playbackParameters = parameters
    }

    /** A song may have a mix of its own in place of the sound of all the others. */
    private fun applyMix() {
        sound.prefs = prefs.soundFor(personal.state.value.tuning(_state.value.currentTrack?.id.orEmpty()))
    }

    private fun applyCrossfade() = _state.update {
        val runsOn = it.repeatMode != RepeatUiMode.ONE && it.sleepTimerOption != SleepTimerOption.END_OF_TRACK
        it.copy(crossfadeSecs = if (runsOn) prefs.crossfadeSecs else 0)
    }

    private fun nextIndex(): Int? {
        val now = _state.value
        return when {
            now.currentIndex + 1 < now.queue.size -> now.currentIndex + 1
            now.repeatMode == RepeatUiMode.ALL && now.queue.size > 1 -> 0
            else -> null
        }
    }

    fun getNextReady() {
        if (_state.value.crossfadeSecs == 0) return
        val next = nextIndex()?.let { _state.value.queue[it] } ?: return
        scope.launch {
            val stream = core.resolveStream(next, highQuality).getOrNull() ?: return@launch
            // It may have been moved or taken out meanwhile
            if (_state.value.crossfadeSecs > 0 && nextIndex()?.let { _state.value.queue[it].id } == next.id) {
                mixer?.getReady(songOf(next, stream), prefs.crossfadeSecs.toFloat())
            }
        }
    }

    private suspend fun songOf(track: Track, stream: ResolvedStream) = NextSong(
        item = MediaItem.Builder()
            .setMediaId(track.id)
            .setUri(stream.url)
            .setMediaMetadata(personal.now().shown(track).metadata())
            .setCustomCacheKey(stream.cacheKey)
            .apply { if (stream.isHls) setMimeType(MimeTypes.APPLICATION_M3U8) }
            .build(),
        headers = stream.headers,
        volume = if (prefs.evenVolume) evenedVolume(stream.loudnessDb) else 1f,
        parameters = parametersOf(track.id),
    )

    /** The song is nearly over, and the next one comes in over its end. */
    fun endsSoon() {
        val now = _state.value
        if (now.crossfadeSecs == 0 || !now.isPlaying || now.isResolving || mixer == null) return
        val next = nextIndex() ?: return
        finishListen(reachedEnd = true)
        isRunningInto = true
        jumpToQueueIndex(next)
    }

    /** The notification and the lock screen follow when a song gets another name or cover. */
    private suspend fun showNames() {
        val controller = mediaController ?: return
        val song = _state.value.currentTrack ?: return
        val item = playingItem?.takeIf { it.mediaId == song.id && controller.currentMediaItem?.mediaId == song.id } ?: return
        val named = item.buildUpon().setMediaMetadata(personal.now().shown(song).metadata()).build()
        if (named == item) return
        playingItem = named
        controller.replaceMediaItem(0, named)
    }

    /** Another recording plays for this song from now on, from its beginning if it is the one being heard. */
    fun versionChanged(songId: String) {
        val current = _state.value.currentTrack?.takeIf { it.id == songId } ?: return
        if (mediaController?.currentMediaItem?.mediaId == songId) resolveAndPlay(current, sameListen = true)
    }

    /** Brings the last queue back paused; a song started in the meantime wins. */
    private fun restore(saved: SavedQueue) {
        if (_state.value.queue.isNotEmpty()) return
        val current = saved.queue[saved.currentIndex]
        unshuffledQueue = saved.unshuffled
        savedSongs = saved.queue
        _state.update {
            it.copy(
                queue = saved.queue,
                currentIndex = saved.currentIndex,
                currentTrack = current,
                positionMs = saved.startMs(),
                durationMs = (current.durationSecs ?: 0L) * 1000L,
                shuffleEnabled = saved.shuffle,
                repeatMode = saved.repeatMode,
            )
        }
        NatkiLog.info(LogCategory.PLAYBACK, "Last queue restored", "songs=${saved.queue.size}, at=${saved.currentIndex}")
    }

    private suspend fun keepQueueSaved() {
        _state
            .map { listOf(it.queue, it.currentIndex, it.shuffleEnabled, it.repeatMode) }
            .distinctUntilChanged()
            .collectLatest {
                // Skipping through songs or dragging one down the queue is saved once, where it ends
                delay(SAVE_DELAY_MS)
                saveQueue()
            }
    }

    private suspend fun saveQueue() {
        val snapshot = _state.value
        if (snapshot.currentTrack == null || snapshot.currentIndex !in snapshot.queue.indices) return
        val saved = SavedQueue(
            queue = snapshot.queue,
            unshuffled = if (snapshot.shuffleEnabled) unshuffledQueue else emptyList(),
            currentIndex = snapshot.currentIndex,
            positionMs = currentPosition(),
            shuffle = snapshot.shuffleEnabled,
            repeatMode = snapshot.repeatMode,
        )
        val sameSongs = savedSongs === saved.queue
        attempt { withContext(saveOrder) { if (sameSongs) queueStore.savePlace(saved) else queueStore.save(saved) } }
            .onSuccess { savedSongs = saved.queue }
            .onFailure { NatkiLog.warn(LogCategory.PLAYBACK, "The queue could not be saved", throwable = it) }
    }

    /** Where the song is this very moment, [state] can be a quarter of a second behind. */
    fun placeNow(): Long = currentPosition()

    suspend fun findVideo(track: Track, sharp: Boolean): SongVideo? = core.songVideo(track, sharp).getOrNull()

    suspend fun findMovingCover(track: Track, sharp: Boolean): SongVideo? = core.movingCover(track, sharp).getOrNull()

    suspend fun forgetVideo(video: SongVideo) {
        if (!video.loops) core.forgetVideo(video.id)
    }

    /** The player still holds the song before while the next one is being looked up. */
    private fun currentPosition(): Long {
        val controller = mediaController
        val snapshot = _state.value
        return if (controller != null && controller.currentMediaItem?.mediaId == snapshot.currentTrack?.id) {
            controller.currentPosition.coerceAtLeast(0L)
        } else {
            snapshot.positionMs
        }
    }

    private fun startSavingPlace() {
        if (placeJob?.isActive == true) return
        placeJob = scope.launch {
            while (isActive) {
                delay(PLACE_EVERY_MS)
                saveQueue()
            }
        }
    }

    private fun stopSavingPlace() {
        placeJob?.cancel()
        placeJob = null
        scope.launch { saveQueue() }
    }

    private fun connect() {
        if (controllerFuture != null) return
        val token = SessionToken(context, ComponentName(context, NatkiPlaybackService::class.java))
        val listener = object : MediaController.Listener {
            override fun onDisconnected(controller: MediaController) {
                // The system killed the service; the next time the app is opened connects again
                mediaController = null
                controllerFuture = null
                isConnected.value = false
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
                            isConnected.value = true
                            applySound()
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

    /** For whoever wants music without the app being open. False when the service doesn't come up. */
    suspend fun awaitReady(): Boolean = withTimeoutOrNull(START_MS) {
        connect()
        isRestored.await()
        isConnected.first { it }
    } ?: false

    /** Goes on with what was on last. False when there was nothing. */
    suspend fun resume(): Boolean {
        if (!awaitReady() || _state.value.currentTrack == null) return false
        if (!_state.value.isPlaying && !_state.value.isResolving) togglePlayPause()
        return true
    }

    fun resumeSoon() {
        scope.launch { resume() }
    }

    fun setHighQuality(enabled: Boolean) {
        highQuality = enabled
    }

    fun setPrefs(playback: PlaybackPrefs, hideAi: Boolean) {
        prefs = playback
        this.hideAi = hideAi
        applyMix()
        applyCrossfade()
        applySound()
        if (_state.value.isPlaying) keepQueueFull()
    }

    private fun applySound() {
        val controller = mediaController ?: return
        controller.volume = if (prefs.evenVolume) evenedVolume(loudnessDb) else 1f
        controller.sendCustomCommand(
            SessionCommand(NatkiPlaybackService.ACTION_SKIP_SILENCE, Bundle.EMPTY),
            Bundle().apply { putBoolean(NatkiPlaybackService.EXTRA_ON, prefs.skipSilence) },
        )
    }

    /** Songs like the last one join before the queue runs out. What is repeated stays as it is. */
    private fun keepQueueFull() {
        val snapshot = _state.value
        if (!prefs.autoplay || snapshot.repeatMode != RepeatUiMode.OFF || moreJob?.isActive == true) return
        if (!QueueLogic.runsLow(snapshot.queue.size, snapshot.currentIndex)) return
        addSongsLike(snapshot.queue.last(), isWanted = { prefs.autoplay && it.repeatMode == RepeatUiMode.OFF })
    }

    /** [isWanted] is asked again once there is an answer, and [onNothing] hears when there was none. */
    private fun addSongsLike(seed: Track, isWanted: (PlaybackUiState) -> Boolean, onNothing: () -> Unit = {}) {
        moreJob = scope.launch {
            val found = core.radio(seed.id).getOrDefault(emptyList()).filterNot { personal.state.value.unwanted.has(it) || (hideAi && core.looksAiMade(it.title, it.artist)) }
            val now = _state.value
            // Another queue was started in the meantime, or the answer would land in the middle of this one
            val stillWanted = isWanted(now) && now.queue.lastOrNull()?.id == seed.id
            val fresh = if (stillWanted) QueueLogic.newSongs(now.queue, found) else emptyList()
            if (fresh.isNotEmpty()) {
                if (now.shuffleEnabled) unshuffledQueue = unshuffledQueue + fresh
                _state.update { it.copy(queue = it.queue + fresh) }
            }
            if (waitsForMore) {
                waitsForMore = false
                if (fresh.isNotEmpty()) skipNext() else _state.update { it.copy(isPlaying = false, isBuffering = false) }
            }
            if (found.isEmpty()) onNothing()
        }
    }

    /** [track] and then songs that go on from it. When it is the one being heard, only what comes after it changes. */
    fun startRadio(track: Track, onNothing: () -> Unit) {
        moreJob?.cancel()
        if (_state.value.currentTrack?.id == track.id) {
            growsWith = null
            unshuffledQueue = if (_state.value.shuffleEnabled) listOf(track) else emptyList()
            _state.update { it.copy(queue = listOf(track), currentIndex = 0, source = null) }
            if (!_state.value.isPlaying) togglePlayPause()
        } else {
            playFromQueue(listOf(track), 0)
        }
        addSongsLike(track, isWanted = { true }, onNothing)
    }

    /** On to the next song when this one won't play. A few in a row mean that something else is wrong. */
    private fun skipFailed(): Boolean {
        val snapshot = _state.value
        failures++
        if (!prefs.skipFailed || failures >= MOST_FAILURES || snapshot.currentIndex + 1 >= snapshot.queue.size) return false
        _state.update { it.copy(skipped = snapshot.currentTrack) }
        jumpToQueueIndex(snapshot.currentIndex + 1)
        return true
    }

    fun skippedShown() {
        _state.update { it.copy(skipped = null) }
    }

    fun replacedShown() {
        _state.update { it.copy(replaced = null) }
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
            scope.launch { saveQueue() }
        }
    }

    /** [isWhole] is false for songs picked out of their [source], what it still loads doesn't belong to them. */
    fun playFromQueue(queue: List<Track>, startIndex: Int, source: String? = null, isWhole: Boolean = true) {
        if (queue.isEmpty()) return
        growsWith = source.takeIf { isWhole }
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
                source = source,
                error = null,
                streamError = null,
            )
        }
        resolveAndPlay(selectedTrack)
    }

    /** A long playlist can be played before all of it has loaded; the rest joins the queue as it arrives. */
    fun addLateSongs(source: String, whole: List<Track>) {
        if (source != growsWith) return
        val snapshot = _state.value
        val late = QueueLogic.lateSongs(if (snapshot.shuffleEnabled) unshuffledQueue else snapshot.queue, whole) ?: return
        if (snapshot.shuffleEnabled) unshuffledQueue = whole
        _state.update { it.copy(queue = it.queue + if (it.shuffleEnabled) late.shuffled() else late) }
    }

    fun retryCurrentTrack() {
        val snapshot = _state.value
        val current = snapshot.currentTrack ?: return
        resolveAndPlay(current, snapshot.positionMs)
    }

    fun togglePlayPause() {
        val controller = mediaController ?: return
        if (controller.isPlaying) {
            controller.pause()
        } else if (controller.mediaItemCount > 0) {
            controller.play()
        } else {
            val snapshot = _state.value
            snapshot.currentTrack?.let { resolveAndPlay(it, snapshot.positionMs) }
        }
    }

    fun seekTo(positionMs: Long) {
        val target = positionMs.coerceAtLeast(0L)
        // With nothing loaded yet, a restored song starts from here once it is played
        mediaController?.takeIf { it.mediaItemCount > 0 }?.seekTo(target)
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

    /** [track] right now, and then on with what was there before. */
    fun hear(track: Track) {
        if (_state.value.currentTrack?.id == track.id) return togglePlayPause()
        val hadSong = _state.value.currentTrack != null
        playNext(track)
        if (hadSong) skipNext()
    }

    /** In the order they have on their album or playlist. */
    fun playNext(tracks: List<Track>) = if (_state.value.currentTrack == null) playFromQueue(tracks, 0) else tracks.asReversed().forEach(::playNext)

    fun addToQueue(tracks: List<Track>) = if (_state.value.currentTrack == null) playFromQueue(tracks, 0) else tracks.forEach(::addToQueue)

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
        keepQueueFull()
    }

    fun toggleLike() {
        val track = _state.value.currentTrack ?: return
        scope.launch {
            core.toggleLike(track)
            _state.update { it.copy(saves = it.saves + 1) }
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
                    if (prefs.autoplay) {
                        waitsForMore = true
                        keepQueueFull()
                        waitsForMore = moreJob?.isActive == true
                        if (waitsForMore) _state.update { it.copy(isBuffering = true) }
                    }
                }
            }
        }
    }

    /** Links run out and stop working on another network; the song goes on from the same place over a new one. */
    private fun renewLink(): Boolean {
        val track = _state.value.currentTrack ?: return false
        val controller = mediaController ?: return false
        if (controller.currentMediaItem?.mediaId != track.id || !linkRenewal.allow(track.id)) return false
        resolveAndPlay(track, controller.currentPosition, sameListen = true)
        return true
    }

    /** [sameListen] keeps the play that is already counted, and stays paused if it was. */
    private fun resolveAndPlay(track: Track, startMs: Long = 0L, sameListen: Boolean = false) {
        resolveJob?.cancel()
        val runsInto = isRunningInto
        isRunningInto = false
        if (!sameListen) finishListen()
        waitsForMore = false
        resolveJob = scope.launch {
            if (sameListen) core.forgetStream(track.id)
            NatkiLog.info(LogCategory.PLAYBACK, "Starting track ${track.id}", track.title)
            _state.update {
                it.copy(
                    isResolving = true,
                    isBuffering = true,
                    error = null,
                    streamError = null,
                )
            }
            val result = core.resolveStream(track, highQuality)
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

                val song = songOf(track, stream)
                playingItem = song.item
                loudnessDb = stream.loudnessDb
                val mixer = mixer.takeIf { runsInto && controller.isPlaying }
                if (mixer != null) {
                    mixer.runInto(song, prefs.crossfadeSecs.toFloat())
                } else {
                    // Forward per-stream headers (User-Agent, etc.) to Media3's HTTP factory
                    val headers = Bundle().apply { song.headers.forEach { (k, v) -> putString(k, v) } }
                    controller.sendCustomCommand(
                        SessionCommand(NatkiPlaybackService.ACTION_SET_HEADERS, Bundle.EMPTY),
                        Bundle().apply { putBundle(NatkiPlaybackService.EXTRA_HEADERS, headers) },
                    )
                    controller.volume = song.volume
                    controller.playbackParameters = song.parameters
                    controller.setMediaItem(song.item, startMs)
                    controller.repeatMode = if (_state.value.repeatMode == RepeatUiMode.ONE) {
                        Player.REPEAT_MODE_ONE
                    } else {
                        Player.REPEAT_MODE_OFF
                    }
                    controller.prepare()
                    if (!sameListen) controller.play()
                }

                _state.update {
                    it.copy(
                        isResolving = false,
                        // It goes straight on from a song that was playing, so nobody says that it does
                        isBuffering = it.isBuffering && mixer == null,
                        formatLabel = stream.formatLabel,
                        speed = song.parameters.speed,
                        replaced = if (stream.isStandIn) track else it.replaced,
                        durationMs = stream.approxDurationSecs?.let { secs -> (secs * 1000.0).toLong() }
                            ?: it.durationMs,
                    )
                }
                if (sameListen) return@onSuccess
                // A play that can't be written down is no reason to stop here, the queue still has to be filled
                val startedAtMs = attempt { core.recordPlay(track) }.getOrElse { if (it.isNoRoom()) System.currentTimeMillis() else throw it }
                _state.update { it.copy(saves = it.saves + 1) }
                listenTracker.start(track, startedAtMs, controller.isPlaying)
                keepQueueFull()
            }.onFailure { err ->
                val raw = err.message ?: ""
                val clean = raw
                    .removePrefix("detail=")
                    .replace("Message: detail=", "")
                    .trim()
                val classified = runCatching { core.classifyStreamError(clean) }.getOrNull()
                // Whatever would stop the next song just the same is no reason to go through the whole queue
                if (classified?.kind in THIS_SONG_ONLY && skipFailed()) return@onFailure
                // The song before would play on under this one's name. Left empty, the play button tries this one again.
                // Stopped first, as a player that is only emptied says its song has ended
                mediaController?.takeIf { it.currentMediaItem?.mediaId != track.id }?.run {
                    stop()
                    clearMediaItems()
                }
                _state.update {
                    it.copy(
                        positionMs = if (mediaController?.currentMediaItem?.mediaId == track.id) it.positionMs else startMs,
                        durationMs = track.durationSecs?.let { secs -> secs * 1000L } ?: it.durationMs,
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

    private fun Track.metadata() = MediaMetadata.Builder()
        .setTitle(title)
        .setArtist(artist)
        .setAlbumTitle(album.ifBlank { null })
        .setArtworkUri(thumbnail.takeIf { it.isNotBlank() }?.let(Uri::parse))
        .build()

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
        // An empty player knows nothing about the song that was restored or that it lost
        if (controller.mediaItemCount == 0) return
        _state.update {
            it.copy(
                isPlaying = controller.isPlaying,
                positionMs = controller.currentPosition.coerceAtLeast(0L),
                durationMs = controller.duration.takeIf { d -> d > 0L } ?: it.durationMs,
            )
        }
    }

    private companion object {
        const val SAVE_DELAY_MS = 500L
        const val START_MS = 8_000L
        const val PLACE_EVERY_MS = 20_000L
        const val MOST_FAILURES = 3
        const val HURRY_SPEED = 2f
        val THIS_SONG_ONLY = setOf(StreamErrorKindUi.GEO_OR_UNAVAILABLE, StreamErrorKindUi.PREMIUM_OR_AGE_RESTRICTED, StreamErrorKindUi.CDN_FORBIDDEN, StreamErrorKindUi.FILE_GONE, StreamErrorKindUi.OTHER)
        val NO_CONNECTION = setOf(PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED, PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT)
    }
}
