package app.natki.mobile.core.link

import android.content.Context
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import app.natki.mobile.NatkiApplication
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/**
 * Keeps the two libraries the same without anyone asking, as long as [isOn]. It is always the same piece of work that
 * waits for Wi-Fi, so what was changed on the way is told at home, also when the app was closed meanwhile.
 */
class AutoSync(private val context: Context, private val sync: LibrarySync, private val isOn: () -> Boolean, private val scope: CoroutineScope) {
    fun appOpened() {
        scope.launch {
            val last = sync.state.first { it.isRead }.memory.syncedAtMs
            if (System.currentTimeMillis() - last > FRESH_MS) enqueue(afterMs = 0)
        }
    }

    /** A moment later, since few like just one song. Turning it on counts as a change too. */
    fun libraryChanged() = enqueue(SETTLE_MS)

    fun stop() {
        WorkManager.getInstance(context).cancelUniqueWork(WORK)
    }

    private fun enqueue(afterMs: Long) {
        // The first sync is for the listener to start
        if (!sync.state.value.isShared || !isOn()) return
        val request = OneTimeWorkRequestBuilder<SyncWorker>()
            .setInitialDelay(afterMs, TimeUnit.MILLISECONDS)
            .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.UNMETERED).setRequiresBatteryNotLow(true).build())
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 10, TimeUnit.MINUTES)
            .build()
        WorkManager.getInstance(context).enqueueUniqueWork(WORK, ExistingWorkPolicy.REPLACE, request)
    }

    private companion object {
        const val WORK = "natki-library-sync"
        const val FRESH_MS = 15 * 60_000L
        const val SETTLE_MS = 10_000L
    }
}

class SyncWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result = when {
        NatkiApplication.from(applicationContext).librarySync.syncQuietly() -> Result.success()
        // On some other Wi-Fi for hours: opening the app starts over
        runAttemptCount >= MAX_TRIES -> Result.failure()
        else -> Result.retry()
    }

    private companion object {
        const val MAX_TRIES = 6
    }
}
