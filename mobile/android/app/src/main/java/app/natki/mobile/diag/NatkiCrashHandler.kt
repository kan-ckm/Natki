package app.natki.mobile.diag

import android.content.Context
import android.os.Build
import android.os.Process
import android.util.Log
import app.natki.mobile.BuildConfig
import java.io.PrintWriter
import java.io.StringWriter
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlin.system.exitProcess

class NatkiCrashHandler private constructor(
    private val appContext: Context,
) : Thread.UncaughtExceptionHandler {

    private val defaultHandler: Thread.UncaughtExceptionHandler? =
        Thread.getDefaultUncaughtExceptionHandler()

    override fun uncaughtException(thread: Thread, throwable: Throwable) {
        try {
            val report = LogSanitizer.sanitize(buildReport(thread, throwable))
            Log.e("NatkiCrash", report)
            NatkiLog.recordCrash(appContext, report)
            Process.killProcess(Process.myPid())
            exitProcess(1)
        } catch (e: Exception) {
            Log.e("NatkiCrash", "Failed while writing crash report", e)
            defaultHandler?.uncaughtException(thread, throwable)
        }
    }

    private fun buildReport(thread: Thread, throwable: Throwable): String {
        val trace = StringWriter().apply {
            throwable.printStackTrace(PrintWriter(this))
        }.toString()
        val time = SimpleDateFormat("yyyy-MM-dd HH:mm:ss Z", Locale.US).format(Date())

        return buildString {
            appendLine("Natki Mobile Crash Report")
            appendLine("Time: $time")
            appendLine("Version: ${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE})")
            appendLine("Device: ${Build.MANUFACTURER} ${Build.MODEL}")
            appendLine("Android: ${Build.VERSION.RELEASE} (SDK ${Build.VERSION.SDK_INT})")
            appendLine("Thread: ${thread.name}")
            appendLine("Exception: ${throwable::class.java.name}: ${throwable.message.orEmpty()}")
            appendLine()
            append(trace)
        }
    }

    companion object {
        fun install(context: Context) {
            Thread.setDefaultUncaughtExceptionHandler(NatkiCrashHandler(context.applicationContext))
        }
    }
}
