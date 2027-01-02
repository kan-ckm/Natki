package app.natki.mobile.importer

import android.app.ActivityManager
import android.app.ActivityManager.RunningAppProcessInfo
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.SystemClock
import androidx.core.app.NotificationCompat
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import app.natki.mobile.MainActivity
import app.natki.mobile.NatkiApplication
import app.natki.mobile.R
import app.natki.mobile.core.attempt
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import app.natki.mobile.i18n.ImportStrings
import app.natki.mobile.i18n.NatkiStrings
import app.natki.mobile.i18n.stringsFor
import java.util.UUID
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.launch

/**
 * Keeps Android from ending a running import once the app is out of sight. If the app is ended anyway, the system starts
 * this again and the same import goes on from where it was.
 */
class ImportWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    private val app = NatkiApplication.from(context)
    private val notifications = context.getSystemService(NotificationManager::class.java)
    private val strings: NatkiStrings get() = stringsFor(app.prefsStore.load().language)
    private val text: ImportStrings get() = strings.importLink

    override suspend fun doWork(): Result {
        val source = ImportSource.read(inputData.getString(SOURCE) ?: return Result.failure())
        val importer = app.linkImporter
        val startedHere = inputData.getString(PROCESS) != thisProcess && !importer.state.value.isRunning
        if (startedHere) importer.start(source)
        if (!importer.state.value.isRunning) return Result.success()

        // Not allowed when the system restarts this in the background, it then runs without the notification
        attempt { setForeground(foreground(importer.state.value)) }
            .onFailure { NatkiLog.warn(LogCategory.CORE, "Import runs without its notification", throwable = it) }
        val end = coroutineScope {
            val watch = if (BackgroundPermission.isGranted(app)) null else launch { noticeFreezing(importer) }
            importer.state
                .onEach { if (it.isRunning) notifications.notify(PROGRESS_ID, progress(it)) }
                .first { !it.isRunning }
                .also { watch?.cancel() }
        }
        if (startedHere && end.phase == ImportPhase.FAILED && runAttemptCount < MAX_RETRIES) return Result.retry()
        if (isOutOfSight() && !end.isNotWorthTelling) notifications.notify(RESULT_ID, result(end))
        return Result.success()
    }

    /** A frozen app notices nothing, but the clock went on without it. */
    private suspend fun noticeFreezing(importer: LinkImporter) {
        while (true) {
            val before = SystemClock.elapsedRealtime()
            delay(WATCH_EVERY_MS)
            if (SystemClock.elapsedRealtime() - before > FROZEN_AFTER_MS) {
                NatkiLog.warn(LogCategory.CORE, "The phone froze the app during an import")
                importer.heldBack()
                return
            }
        }
    }

    private fun foreground(state: ImportState) =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ForegroundInfo(PROGRESS_ID, progress(state), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } else {
            ForegroundInfo(PROGRESS_ID, progress(state))
        }

    private fun progress(state: ImportState): Notification = builder(state)
        .setContentText(state.progressText(text))
        .setProgress(state.total, state.done, state.total == 0)
        .setOngoing(true)
        .build()

    private fun result(state: ImportState): Notification = builder(state)
        .setContentText(state.resultText(text))
        .setStyle(NotificationCompat.BigTextStyle().bigText(state.resultText(text)))
        .setAutoCancel(true)
        .build()

    private fun builder(state: ImportState): NotificationCompat.Builder {
        notifications.createNotificationChannel(
            NotificationChannel(CHANNEL, text.title, NotificationManager.IMPORTANCE_LOW),
        )
        val open = PendingIntent.getActivity(
            applicationContext,
            0,
            Intent(applicationContext, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Builder(applicationContext, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(state.account?.service?.label ?: state.title.ifBlank { text.title })
            .setContentIntent(open)
            .setOnlyAlertOnce(true)
    }

    private fun isOutOfSight(): Boolean {
        val info = RunningAppProcessInfo()
        ActivityManager.getMyMemoryState(info)
        return info.importance > RunningAppProcessInfo.IMPORTANCE_FOREGROUND
    }

    companion object {
        private const val WORK = "natki-import"
        private const val SOURCE = "url"
        private const val PROCESS = "process"
        private const val CHANNEL = "import"
        private const val PROGRESS_ID = 4101
        private const val RESULT_ID = 4102
        private const val MAX_RETRIES = 5
        private const val WATCH_EVERY_MS = 2_000L
        private const val FROZEN_AFTER_MS = 10_000L

        // Tells an import this process began from one that a process before it left unfinished
        private val thisProcess = UUID.randomUUID().toString()

        fun keepRunning(context: Context, source: String) {
            val request = OneTimeWorkRequestBuilder<ImportWorker>()
                .setInputData(workDataOf(SOURCE to source, PROCESS to thisProcess))
                .build()
            WorkManager.getInstance(context).enqueueUniqueWork(WORK, ExistingWorkPolicy.KEEP, request)
        }
    }
}
