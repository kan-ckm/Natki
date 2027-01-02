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
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import app.natki.mobile.NatkiApplication
import app.natki.mobile.core.StreamErrorKindUi
import app.natki.mobile.core.offline.DownloadOrigin
import app.natki.mobile.core.offline.OfflineSong
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.core.offline.SmartConfig
import app.natki.mobile.core.offline.SmartDownloadPlanner
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.withContext

object OfflineScheduler {
    private const val QUEUE_WORK = "natki-downloads"
    private const val SMART_WORK = "natki-smart-downloads"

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
}

private enum class FetchOutcome { DONE, FAILED, BACK_OFF }

/** Downloads one song, telling apart a bad song from trouble that would hit every song. */
private suspend fun NatkiApplication.fetchSong(song: OfflineSong): FetchOutcome {
    val id = song.track.id
    val highQuality = prefsStore.load().highQualityAudio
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
        FetchOutcome.FAILED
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
    override suspend fun doWork(): Result {
        val app = NatkiApplication.from(applicationContext)
        val offline = app.offline
        val config = app.prefsStore.load().smartDownloads
        if (!config.enabled) return Result.success()
        offline.awaitLoaded()
        // Songs the user asked for go first
        if (offline.nextQueued() != null) return Result.success()

        val listening = app.core.listeningSnapshot()
        val now = System.currentTimeMillis()
        SmartDownloadPlanner
            .planEvictions(offline.songs.value, config, listening, offline.protectedIds, now)
            ?.takeIf { it.isNotEmpty() }
            ?.let { offline.removeAll(it.toSet()) }

        val existing = offline.songs.value.map { it.track.id }.toSet() + offline.recentlyDismissed(now)
        var downloaded = 0
        var blocked = false
        for (candidate in SmartDownloadPlanner.selectCandidates(config, listening, existing, now)) {
            val evict = SmartDownloadPlanner.planEvictions(
                offline.songs.value, config, listening, offline.protectedIds, now, candidate,
            ) ?: break
            if (!offline.addSmart(candidate.track)) continue
            val song = offline.find(candidate.track.id) ?: continue
            when (app.fetchSong(song)) {
                FetchOutcome.DONE -> {
                    downloaded += 1
                    // Old songs go only once their replacement is safely on disk
                    if (evict.isNotEmpty()) offline.removeAll(evict.toSet())
                }
                FetchOutcome.FAILED -> offline.removeAll(setOf(candidate.track.id))
                FetchOutcome.BACK_OFF -> {
                    offline.removeAll(setOf(candidate.track.id))
                    blocked = true
                    break
                }
            }
        }
        NatkiLog.info(LogCategory.CORE, "Smart Downloads finished", "downloaded=$downloaded, blocked=$blocked")
        return if (blocked) Result.retry() else Result.success()
    }
}
