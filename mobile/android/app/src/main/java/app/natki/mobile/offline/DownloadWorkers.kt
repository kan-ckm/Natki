package app.natki.mobile.offline

import android.content.Context
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkInfo
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import app.natki.mobile.NatkiApplication
import app.natki.mobile.core.StreamErrorKindUi
import app.natki.mobile.core.offline.DownloadOrigin
import app.natki.mobile.core.offline.OfflineSong
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.core.offline.SmartConfig
import app.natki.mobile.core.offline.SmartDownloadPlanner
import app.natki.mobile.core.offline.SmartRun
import app.natki.mobile.core.offline.SmartUpdate
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import java.util.concurrent.TimeUnit
import kotlin.random.Random
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.transformLatest
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

@OptIn(ExperimentalCoroutinesApi::class)
object OfflineScheduler {
    private const val QUEUE_WORK = "natki-downloads"
    private const val SMART_WORK = "natki-smart-downloads"
    private const val SMART_NOW_WORK = "natki-smart-downloads-now"

    fun drainQueue(context: Context, policy: ExistingWorkPolicy = ExistingWorkPolicy.APPEND_OR_REPLACE) {
        val wifiOnly = NatkiApplication.from(context).prefsStore.load().downloadWifiOnly
        val network = if (wifiOnly) NetworkType.UNMETERED else NetworkType.CONNECTED
        val request = OneTimeWorkRequestBuilder<DownloadQueueWorker>()
            .setConstraints(Constraints.Builder().setRequiredNetworkType(network).build())
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 1, TimeUnit.MINUTES)
            .build()
        WorkManager.getInstance(context).enqueueUniqueWork(QUEUE_WORK, policy, request)
    }

    fun stopQueue(context: Context) {
        WorkManager.getInstance(context).cancelUniqueWork(QUEUE_WORK)
    }

    fun applySettings(context: Context, smart: SmartConfig, wifiOnly: Boolean) {
        val app = NatkiApplication.from(context)
        // Work already waiting keeps its old network constraint, so queue it again under the new one
        if (!app.offline.isPaused.value && app.offline.songs.value.any { it.status == OfflineStatus.QUEUED }) {
            drainQueue(context, ExistingWorkPolicy.REPLACE)
        }
        val workManager = WorkManager.getInstance(context)
        if (!smart.enabled) {
            workManager.cancelUniqueWork(SMART_WORK)
            workManager.cancelUniqueWork(SMART_NOW_WORK)
            return
        }
        val request = PeriodicWorkRequestBuilder<SmartDownloadWorker>(12, TimeUnit.HOURS)
            .setConstraints(
                Constraints.Builder()
                    .setRequiredNetworkType(NetworkType.UNMETERED)
                    .setRequiresBatteryNotLow(true)
                    .setRequiresStorageNotLow(true)
                    .build(),
            )
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.MINUTES)
            .build()
        workManager.enqueueUniquePeriodicWork(
            SMART_WORK,
            ExistingPeriodicWorkPolicy.CANCEL_AND_REENQUEUE,
            request,
        )
    }

    /** Asked for by hand, so a low battery doesn't hold it up. It still waits for Wi-Fi. */
    suspend fun runSmartNow(context: Context): SmartUpdate {
        val request = OneTimeWorkRequestBuilder<SmartDownloadWorker>()
            .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.UNMETERED).setRequiresStorageNotLow(true).build())
            .setInputData(workDataOf(SmartDownloadWorker.BY_HAND to true))
            .build()
        val workManager = WorkManager.getInstance(context)
        workManager.enqueueUniqueWork(SMART_NOW_WORK, ExistingWorkPolicy.REPLACE, request)
        val done = workManager.getWorkInfoByIdFlow(request.id).filterNotNull().first { it.state.isFinished }.outputData
        return SmartUpdate(done.getInt(SmartDownloadWorker.DOWNLOADED, 0), done.getBoolean(SmartDownloadWorker.HELD_UP, false))
    }

    fun smartRun(context: Context): Flow<SmartRun> {
        val workManager = WorkManager.getInstance(context)
        return combine(workManager.getWorkInfosForUniqueWorkFlow(SMART_WORK), workManager.getWorkInfosForUniqueWorkFlow(SMART_NOW_WORK)) { planned, asked ->
            when {
                (planned + asked).any { it.state == WorkInfo.State.RUNNING } -> SmartRun.RUNNING
                asked.any { it.state == WorkInfo.State.ENQUEUED } -> SmartRun.WAITING
                else -> SmartRun.IDLE
            }
        }.distinctUntilChanged().transformLatest {
            // Every run waits for a moment before it starts
            if (it == SmartRun.WAITING) delay(1_500)
            emit(it)
        }
    }
}

private enum class FetchOutcome { DONE, FAILED, BACK_OFF, NO_ROOM }

/** Downloads one song, telling apart a bad song from trouble that would hit every song. */
private suspend fun NatkiApplication.fetchSong(song: OfflineSong): FetchOutcome {
    val id = song.track.id
    // Nobody asked for this very song, so it takes up as little as it can
    val highQuality = song.origin == DownloadOrigin.MANUAL && prefsStore.load().highQualityAudio
    return try {
        offline.fetch(song, core.resolveStream(song.track, highQuality).getOrThrow())
        core.warmCover(song.track.thumbnail)
        core.keepLyrics(song.track)
        FetchOutcome.DONE
    } catch (e: CancellationException) {
        if (song.origin == DownloadOrigin.SMART) withContext(NonCancellable) { offline.removeAll(setOf(id)) }
        throw e
    } catch (e: CalledOffException) {
        FetchOutcome.FAILED
    } catch (e: NotEnoughStorageException) {
        NatkiLog.warn(LogCategory.CORE, "Downloads stopped, storage is almost full")
        offline.markFailed(id)
        FetchOutcome.NO_ROOM
    } catch (e: Exception) {
        val kind = core.classifyStreamError(e.message.orEmpty()).kind
        NatkiLog.warn(LogCategory.CORE, "Download $id failed", kind.name, e)
        when (kind) {
            StreamErrorKindUi.BOT_CHECK, StreamErrorKindUi.RATE_LIMITED, StreamErrorKindUi.NETWORK ->
                FetchOutcome.BACK_OFF
            else -> {
                offline.markFailed(id)
                FetchOutcome.FAILED
            }
        }
    }
}

class DownloadQueueWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        val app = NatkiApplication.from(applicationContext)
        while (true) {
            val song = app.offline.nextQueued() ?: return Result.success()
            // Hammering YouTube during a bot check only makes the block longer
            if (app.fetchSong(song) == FetchOutcome.BACK_OFF) return Result.retry()
        }
    }
}

class SmartDownloadWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    private val app = NatkiApplication.from(applicationContext)
    private val offline = app.offline

    override suspend fun doWork(): Result {
        val config = app.prefsStore.load().smartDownloads
        // The one asked for by hand and the one every few hours would pick the same songs
        if (!config.enabled || !oneAtATime.tryLock()) return Result.success()
        val update = try {
            run(config)
        } finally {
            oneAtATime.unlock()
        }
        NatkiLog.info(LogCategory.CORE, "Smart Downloads finished", update.toString())
        if (update.isHeldUp && !inputData.getBoolean(BY_HAND, false)) return Result.retry()
        return Result.success(workDataOf(DOWNLOADED to update.downloaded, HELD_UP to update.isHeldUp))
    }

    private suspend fun run(config: SmartConfig): SmartUpdate {
        offline.awaitLoaded()
        val listening = app.core.listeningSnapshot()
        val now = System.currentTimeMillis()
        SmartDownloadPlanner
            .planEvictions(offline.songs.value, config, listening, offline.protectedIds, now)
            ?.takeIf { it.isNotEmpty() }
            ?.let { offline.removeAll(it.toSet()) }

        app.phoneMusic.lookIfNew()
        val files = app.phoneMusic.library.value.songs.map { it.track }
        var downloaded = 0
        for ((index, candidate) in SmartDownloadPlanner.selectCandidates(config, listening, offline.notForSmart(now), now, files).withIndex()) {
            val evict = SmartDownloadPlanner.planEvictions(
                offline.songs.value, config, listening, offline.protectedIds, now, candidate,
            ) ?: break
            // YouTube takes song after song without a break for a bot
            if (index > 0) delay(Random.nextLong(PAUSE_MS, 2 * PAUSE_MS))
            letTheListenerGoFirst()
            // So do songs the user asked for
            if (offline.nextQueued() != null) return SmartUpdate(downloaded, isHeldUp = true)
            if (!offline.addSmart(candidate.track)) continue
            val song = offline.find(candidate.track.id) ?: continue
            val outcome = app.fetchSong(song)
            if (outcome == FetchOutcome.DONE) {
                downloaded += 1
                // Old songs go only once their replacement is safely on disk
                if (evict.isNotEmpty()) offline.removeAll(evict.toSet())
                continue
            }
            // Removed by hand while it came in, which is remembered elsewhere
            if (outcome == FetchOutcome.FAILED && offline.find(song.track.id) != null) offline.noteSmartFailure(song.track.id)
            offline.removeAll(setOf(song.track.id))
            if (outcome == FetchOutcome.BACK_OFF) return SmartUpdate(downloaded, isHeldUp = true)
            if (outcome == FetchOutcome.NO_ROOM) break
        }
        return SmartUpdate(downloaded)
    }

    /** While a song is being fetched to play it, the connection is all for that. */
    private suspend fun letTheListenerGoFirst() {
        val playback = app.playbackIfUp ?: return
        withTimeoutOrNull(LISTENER_MS) { playback.state.first { !it.isResolving && !it.isBuffering } }
    }

    companion object {
        const val BY_HAND = "by-hand"
        const val DOWNLOADED = "downloaded"
        const val HELD_UP = "held-up"
        private const val PAUSE_MS = 7_500L
        private const val LISTENER_MS = 60_000L
        private val oneAtATime = Mutex()
    }
}
