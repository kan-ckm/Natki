package app.natki.mobile.playback

import android.app.PendingIntent
import android.content.Intent
import android.os.Bundle
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.HttpDataSource
import androidx.media3.exoplayer.upstream.DefaultLoadErrorHandlingPolicy
import androidx.media3.exoplayer.upstream.LoadErrorHandlingPolicy
import androidx.media3.session.LibraryResult
import androidx.media3.session.MediaLibraryService
import androidx.media3.session.MediaSession
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionError
import androidx.media3.session.SessionResult
import app.natki.mobile.MainActivity
import app.natki.mobile.NatkiApplication
import app.natki.mobile.core.attempt
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import app.natki.mobile.i18n.stringsFor
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.google.common.util.concurrent.SettableFuture
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** A refused link stays refused, so whoever plays it asks for a new one right away instead of after several silent tries. */
@OptIn(UnstableApi::class)
internal object RefusedLinkPolicy : DefaultLoadErrorHandlingPolicy() {
    override fun getRetryDelayMsFor(loadErrorInfo: LoadErrorHandlingPolicy.LoadErrorInfo): Long {
        val refused = (loadErrorInfo.exception as? HttpDataSource.InvalidResponseCodeException)?.responseCode == 403
        return if (refused) C.TIME_UNSET else super.getRetryDelayMsFor(loadErrorInfo)
    }
}

@kotlin.OptIn(ExperimentalCoroutinesApi::class)
@OptIn(UnstableApi::class)
class NatkiPlaybackService : MediaLibraryService(), SongMixer {

    companion object {
        const val ACTION_SET_HEADERS = "app.natki.mobile.SET_HEADERS"
        const val EXTRA_HEADERS = "headers"
        const val ACTION_SKIP_SILENCE = "app.natki.mobile.SKIP_SILENCE"
        const val EXTRA_ON = "on"
        private const val LIBRARY_SETTLES_MS = 2_000L
        private val LIBRARY_COMMANDS = listOf(
            SessionCommand.COMMAND_CODE_LIBRARY_GET_LIBRARY_ROOT,
            SessionCommand.COMMAND_CODE_LIBRARY_SUBSCRIBE,
            SessionCommand.COMMAND_CODE_LIBRARY_UNSUBSCRIBE,
            SessionCommand.COMMAND_CODE_LIBRARY_GET_CHILDREN,
            SessionCommand.COMMAND_CODE_LIBRARY_GET_ITEM,
            SessionCommand.COMMAND_CODE_LIBRARY_SEARCH,
            SessionCommand.COMMAND_CODE_LIBRARY_GET_SEARCH_RESULT,
        )
    }

    private val scope = MainScope()
    private var mediaSession: MediaLibrarySession? = null
    private val library by lazy { CarLibrary(NatkiApplication.from(this)) }

    /** The one that is heard, or coming up. */
    private lateinit var deck: Deck

    /** Has the next song loaded shortly before it comes in. */
    private var waiting: Deck? = null
    private val playback get() = NatkiApplication.from(this).playback

    override fun onCreate() {
        super.onCreate()

        deck = newDeck()

        val launchIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP
        }
        val sessionActivity = PendingIntent.getActivity(
            this,
            0,
            launchIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        val callback = object : MediaLibrarySession.Callback {
            override fun onConnect(
                session: MediaSession,
                controller: MediaSession.ControllerInfo,
            ): MediaSession.ConnectionResult {
                val base = super.onConnect(session, controller)
                val commands = base.availableSessionCommands.buildUpon()
                    .add(SessionCommand(ACTION_SET_HEADERS, Bundle.EMPTY))
                    .add(SessionCommand(ACTION_SKIP_SILENCE, Bundle.EMPTY))
                    .apply { SessionButtons.commands.forEach(::add) }
                    .apply { if (!CarLibrary.isFor(controller, NatkiApplication.from(this@NatkiPlaybackService))) LIBRARY_COMMANDS.forEach { remove(it) } }
                    .build()
                return MediaSession.ConnectionResult.AcceptedResultBuilder(session)
                    .setAvailableSessionCommands(commands)
                    .setAvailablePlayerCommands(base.availablePlayerCommands)
                    .build()
            }

            override fun onCustomCommand(
                session: MediaSession,
                controller: MediaSession.ControllerInfo,
                customCommand: SessionCommand,
                args: Bundle,
            ): ListenableFuture<SessionResult> {
                if (customCommand.customAction == ACTION_SET_HEADERS) {
                    val headerBundle = args.getBundle(EXTRA_HEADERS)
                    val headers = mutableMapOf<String, String>()
                    headerBundle?.keySet()?.forEach { key ->
                        headerBundle.getString(key)?.let { value ->
                            headers[key] = value
                        }
                    }
                    deck.setHeaders(headers)
                    return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
                }
                if (customCommand.customAction == ACTION_SKIP_SILENCE) {
                    deck.player.skipSilenceEnabled = args.getBoolean(EXTRA_ON)
                    return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
                }
                if (SessionButtons.press(customCommand.customAction, NatkiApplication.from(this@NatkiPlaybackService).playback)) {
                    return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
                }
                return super.onCustomCommand(session, controller, customCommand, args)
            }

            /** The player only ever holds one song, so what someone picks elsewhere goes through the app's own queue. */
            override fun onSetMediaItems(
                session: MediaSession,
                controller: MediaSession.ControllerInfo,
                items: List<MediaItem>,
                startIndex: Int,
                startPositionMs: Long,
            ): ListenableFuture<MediaSession.MediaItemsWithStartPosition> {
                if (controller.packageName == packageName) return super.onSetMediaItems(session, controller, items, startIndex, startPositionMs)
                val wanted = items.getOrNull(startIndex.coerceAtLeast(0))
                if (wanted != null) {
                    scope.launch {
                        val found = playback.awaitReady() && attempt { library.play(wanted, playback) }.getOrDefault(false)
                        NatkiLog.info(LogCategory.PLAYBACK, "Asked for by ${controller.packageName}", "found=$found")
                    }
                }
                return Futures.immediateFailedFuture(UnsupportedOperationException("Plays from the app's own queue"))
            }

            override fun onGetLibraryRoot(session: MediaLibrarySession, browser: MediaSession.ControllerInfo, params: LibraryParams?) =
                Futures.immediateFuture(LibraryResult.ofItem(library.root, params))

            override fun onGetItem(session: MediaLibrarySession, browser: MediaSession.ControllerInfo, mediaId: String) =
                answer { library.item(mediaId)?.let { LibraryResult.ofItem(it, null) } ?: LibraryResult.ofError(SessionError.ERROR_BAD_VALUE) }

            override fun onGetChildren(session: MediaLibrarySession, browser: MediaSession.ControllerInfo, parentId: String, page: Int, pageSize: Int, params: LibraryParams?) =
                answer { library.children(parentId)?.let { LibraryResult.ofItemList(it.page(page, pageSize), params) } ?: LibraryResult.ofError(SessionError.ERROR_BAD_VALUE) }

            override fun onSearch(session: MediaLibrarySession, browser: MediaSession.ControllerInfo, query: String, params: LibraryParams?): ListenableFuture<LibraryResult<Void>> {
                scope.launch { session.notifySearchResultChanged(browser, query, library.find(query).size, params) }
                return Futures.immediateFuture(LibraryResult.ofVoid())
            }

            override fun onGetSearchResult(session: MediaLibrarySession, browser: MediaSession.ControllerInfo, query: String, page: Int, pageSize: Int, params: LibraryParams?) =
                answer { LibraryResult.ofItemList(library.find(query).page(page, pageSize), params) }
        }

        mediaSession = MediaLibrarySession.Builder(this, QueuePlayer(deck.player) { playback }, callback)
            .setSessionActivity(sessionActivity)
            .build()
            .also(::keepButtons)
            .also(::keepLibrary)
        playback.mixer = this
        scope.launch { playback.state.map { it.crossfadeSecs }.distinctUntilChanged().collect { deck.replan() } }
        NatkiLog.info(LogCategory.PLAYBACK, "NatkiPlaybackService created (OkHttpDataSource)")
    }

    private fun <T : Any> answer(find: suspend () -> LibraryResult<T>): ListenableFuture<LibraryResult<T>> {
        val answer = SettableFuture.create<LibraryResult<T>>()
        scope.launch {
            answer.set(
                attempt { withContext(Dispatchers.IO) { find() } }
                    .onFailure { NatkiLog.warn(LogCategory.PLAYBACK, "The library could not be shown outside the app", throwable = it) }
                    .getOrElse { LibraryResult.ofError(SessionError.ERROR_UNKNOWN) },
            )
        }
        return answer
    }

    private fun <T> List<T>.page(page: Int, size: Int): List<T> = if (size <= 0 || size == Int.MAX_VALUE) this else drop((page * size.toLong()).coerceAtMost(Int.MAX_VALUE.toLong()).toInt()).take(size)

    /** What a car has open changes along with the library. */
    private fun keepLibrary(session: MediaLibrarySession) {
        scope.launch {
            NatkiApplication.from(this@NatkiPlaybackService).core.libraryEdits.drop(1).collectLatest {
                delay(LIBRARY_SETTLES_MS)
                CarLibrary.changing.forEach { place -> if (session.getSubscribedControllers(place).isNotEmpty()) session.notifyChildrenChanged(place, Int.MAX_VALUE, null) }
            }
        }
    }

    private fun newDeck(): Deck {
        val made = Deck(this, NatkiApplication.from(this).offline.cache, playback.beat, playback.sound)
        made.planEnd(
            seconds = { playback.state.value.crossfadeSecs },
            soon = playback::getNextReady,
            now = playback::endsSoon,
            changed = { if (made === deck) dropWaiting() },
        )
        return made
    }

    private fun dropWaiting() {
        waiting?.player?.release()
        waiting = null
    }

    override fun getReady(next: NextSong, seconds: Float) {
        dropWaiting()
        waiting = newDeck().apply { load(next, seconds) }
    }

    /** The song that is heard goes down while [next] comes up on a player of its own, which the session moves over to. */
    override fun runInto(next: NextSong, seconds: Float) {
        val session = mediaSession ?: return
        val before = deck
        val wanted = next.item
        val isReady = waiting?.player?.currentMediaItem?.let { it.mediaId == wanted.mediaId && it.localConfiguration?.uri == wanted.localConfiguration?.uri } == true
        if (!isReady) getReady(next, seconds)
        val coming = waiting ?: return
        waiting = null
        deck = coming
        coming.player.skipSilenceEnabled = before.player.skipSilenceEnabled
        before.goDown(seconds, stopsWith = coming.player)
        coming.comeUp()
        session.player = QueuePlayer(coming.player) { playback }
        NatkiLog.info(LogCategory.PLAYBACK, "Runs into ${wanted.mediaId}", "ready=$isReady")
    }

    /** The heart also changes in the app and by a sync, repeat only in the app. */
    private fun keepButtons(session: MediaSession) {
        val app = NatkiApplication.from(this)
        val song = app.playback.state.map { it.currentTrack?.id }.distinctUntilChanged()
        val isLiked = song.flatMapLatest { id -> if (id == null) flowOf(false) else app.core.likes(id) }
        val repeat = app.playback.state.map { it.repeatMode }.distinctUntilChanged()
        scope.launch {
            combine(isLiked, repeat, ::Pair).distinctUntilChanged().collect { (isLiked, repeat) ->
                session.setCustomLayout(SessionButtons.of(isLiked, repeat, stringsFor(app.prefsStore.load().language)))
            }
        }
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaLibrarySession? =
        mediaSession

    override fun onTaskRemoved(rootIntent: Intent?) {
        val player = mediaSession?.player
        if (player == null || !player.playWhenReady || player.mediaItemCount == 0) {
            stopSelf()
        }
    }

    override fun onDestroy() {
        NatkiLog.info(LogCategory.PLAYBACK, "NatkiPlaybackService destroyed")
        scope.cancel()
        playback.mixer = null
        dropWaiting()
        mediaSession?.run {
            player.release()
            release()
            mediaSession = null
        }
        super.onDestroy()
    }
}
