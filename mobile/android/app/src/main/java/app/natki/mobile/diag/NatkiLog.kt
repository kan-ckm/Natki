package app.natki.mobile.diag

import android.content.Context
import android.os.Build
import android.util.Log
import app.natki.mobile.BuildConfig
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.atomic.AtomicLong

enum class LogLevel {
    INFO,
    WARN,
    ERROR,
}

enum class LogCategory {
    APP,
    CORE,
    PLAYBACK,
    UPDATE,
    CRASH,
}

data class LogEntry(
    val id: Long,
    val timestamp: String,
    val level: LogLevel,
    val category: LogCategory,
    val message: String,
    val details: String? = null,
) {
    fun formatLine(): String = buildString {
        append(timestamp)
        append(" [")
        append(level.name)
        append('/')
        append(category.name)
        append("] ")
        append(message)
        if (!details.isNullOrBlank()) {
            append(" -- ")
            append(details)
        }
    }
}

class LogRingBuffer(private val maxEntries: Int = 400) {
    private val deque = ArrayDeque<LogEntry>(maxEntries)
    private val nextId = AtomicLong(1L)

    @Synchronized
    fun add(
        timestamp: String,
        level: LogLevel,
        category: LogCategory,
        message: String,
        details: String? = null,
    ): LogEntry {
        val entry = LogEntry(
            id = nextId.getAndIncrement(),
            timestamp = timestamp,
            level = level,
            category = category,
            message = message,
            details = details,
        )
        if (deque.size >= maxEntries) {
            deque.removeFirst()
        }
        deque.addLast(entry)
        return entry
    }

    @Synchronized
    fun snapshot(): List<LogEntry> = deque.toList()

    @Synchronized
    fun clear() {
        deque.clear()
    }

    companion object {
        fun filter(
            entries: List<LogEntry>,
            errorsOnly: Boolean = false,
            category: LogCategory? = null,
        ): List<LogEntry> = entries.filter { entry ->
            val levelOk = !errorsOnly || entry.level == LogLevel.ERROR || entry.category == LogCategory.CRASH
            val categoryOk = category == null || entry.category == category
            levelOk && categoryOk
        }
    }
}

object NatkiLog {
    private const val LOG_TAG = "NatkiMobile"
    private const val LOG_DIR = "logs"
    private const val LOG_FILE = "natki-mobile.log"
    private const val CRASH_FILE = "last_crash.txt"
    private const val EXPORT_FILE = "natki-diagnostics.txt"
    private const val MAX_FILE_BYTES = 512L * 1024L

    private val buffer = LogRingBuffer(maxEntries = 400)
    private val timeFormat = ThreadLocal.withInitial {
        SimpleDateFormat("HH:mm:ss.SSS", Locale.US)
    }

    private val _entries = MutableStateFlow<List<LogEntry>>(emptyList())
    val entries: StateFlow<List<LogEntry>> = _entries.asStateFlow()

    private val _lastCrash = MutableStateFlow<String?>(null)
    val lastCrash: StateFlow<String?> = _lastCrash.asStateFlow()

    @Volatile
    private var logDir: File? = null
    private val fileLock = Any()

    fun init(context: Context) {
        val dir = File(context.applicationContext.filesDir, LOG_DIR).apply { mkdirs() }
        logDir = dir

        val crashFile = File(dir, CRASH_FILE)
        if (crashFile.exists()) {
            _lastCrash.value = runCatching { crashFile.readText() }.getOrNull()?.takeIf { it.isNotBlank() }
        }

        val logFile = File(dir, LOG_FILE)
        if (logFile.exists()) {
            val tailLines = runCatching {
                logFile.readLines().takeLast(120)
            }.getOrDefault(emptyList())
            tailLines.forEach { raw ->
                parsePersistedLine(raw)
            }
            _entries.value = buffer.snapshot()
        }
    }

    fun info(category: LogCategory, message: String, details: String? = null) {
        record(LogLevel.INFO, category, message, details, null)
    }

    fun warn(category: LogCategory, message: String, details: String? = null, throwable: Throwable? = null) {
        record(LogLevel.WARN, category, message, details, throwable)
    }

    fun error(category: LogCategory, message: String, details: String? = null, throwable: Throwable? = null) {
        record(LogLevel.ERROR, category, message, details, throwable)
    }

    fun recordCrash(context: Context, rawReport: String) {
        val sanitized = LogSanitizer.sanitize(rawReport)
        val dir = File(context.applicationContext.filesDir, LOG_DIR).apply { mkdirs() }
        logDir = dir
        runCatching { File(dir, CRASH_FILE).writeText(sanitized) }
        _lastCrash.value = sanitized

        val timestamp = currentTimestamp()
        val firstLine = sanitized.lineSequence().firstOrNull { it.startsWith("Exception:") } ?: "App crashed"
        val entry = buffer.add(timestamp, LogLevel.ERROR, LogCategory.CRASH, firstLine, "Saved to last_crash.txt")
        _entries.value = buffer.snapshot()
        appendLineSync(dir, entry.formatLine())
    }

    fun deviceHeader(): String = buildString {
        appendLine("Natki Mobile Diagnostics")
        appendLine("Version: ${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE})")
        appendLine("Device: ${Build.MANUFACTURER} ${Build.MODEL}")
        appendLine("Android: ${Build.VERSION.RELEASE} (SDK ${Build.VERSION.SDK_INT})")
        appendLine("ABIs: ${Build.SUPPORTED_ABIS?.joinToString(", ").orEmpty()}")
    }

    fun buildExportText(includeLastCrash: Boolean = true): String = buildString {
        append(deviceHeader())
        val crash = _lastCrash.value
        if (includeLastCrash && !crash.isNullOrBlank()) {
            appendLine()
            appendLine("--- LAST CRASH REPORT ---")
            appendLine(crash.trim())
        }
        appendLine()
        appendLine("--- EVENT LOG (${_entries.value.size} entries) ---")
        _entries.value.forEach { entry ->
            appendLine(entry.formatLine())
        }
    }

    fun writeExportFile(context: Context): File {
        val dir = File(context.applicationContext.filesDir, LOG_DIR).apply { mkdirs() }
        val target = File(dir, EXPORT_FILE)
        target.writeText(buildExportText(includeLastCrash = true))
        return target
    }

    fun clear(context: Context) {
        buffer.clear()
        _entries.value = emptyList()
        _lastCrash.value = null
        val dir = File(context.applicationContext.filesDir, LOG_DIR)
        synchronized(fileLock) {
            runCatching { File(dir, LOG_FILE).delete() }
            runCatching { File(dir, CRASH_FILE).delete() }
            runCatching { File(dir, EXPORT_FILE).delete() }
        }
    }

    private fun record(
        level: LogLevel,
        category: LogCategory,
        message: String,
        details: String?,
        throwable: Throwable?,
    ) {
        val safeMsg = LogSanitizer.sanitize(message)
        val combinedDetails = buildString {
            if (!details.isNullOrBlank()) append(details)
            if (throwable != null) {
                if (isNotEmpty()) append(" | ")
                append(throwable::class.simpleName ?: "Exception")
                throwable.message?.takeIf { it.isNotBlank() }?.let { append(": $it") }
            }
        }.takeIf { it.isNotBlank() }?.let(LogSanitizer::sanitize)

        val timestamp = currentTimestamp()
        val entry = buffer.add(timestamp, level, category, safeMsg, combinedDetails)
        _entries.value = buffer.snapshot()

        // Guard android.util.Log so pure JVM unit tests can exercise NatkiLog safely
        runCatching {
            val tag = "$LOG_TAG/${category.name}"
            val text = if (combinedDetails != null) "$safeMsg -- $combinedDetails" else safeMsg
            when (level) {
                LogLevel.INFO -> Log.i(tag, text)
                LogLevel.WARN -> Log.w(tag, text, throwable)
                LogLevel.ERROR -> Log.e(tag, text, throwable)
            }
        }

        logDir?.let { dir ->
            appendLineSync(dir, entry.formatLine())
        }
    }

    private fun appendLineSync(dir: File, line: String) {
        synchronized(fileLock) {
            runCatching {
                val file = File(dir, LOG_FILE)
                if (file.exists() && file.length() > MAX_FILE_BYTES) {
                    val kept = file.readLines().takeLast(200)
                    file.writeText(kept.joinToString("\n", postfix = "\n"))
                }
                file.appendText(line + "\n")
            }
        }
    }

    private fun parsePersistedLine(raw: String) {
        val regex = Regex("""^(\d{2}:\d{2}:\d{2}\.\d{3}) \[([A-Z]+)/([A-Z]+)\] (.*)$""")
        val match = regex.matchEntire(raw) ?: return
        val level = runCatching { LogLevel.valueOf(match.groupValues[2]) }.getOrDefault(LogLevel.INFO)
        val category = runCatching { LogCategory.valueOf(match.groupValues[3]) }.getOrDefault(LogCategory.APP)
        val rest = match.groupValues[4]
        val parts = rest.split(" -- ", limit = 2)
        buffer.add(
            timestamp = match.groupValues[1],
            level = level,
            category = category,
            message = parts[0],
            details = parts.getOrNull(1),
        )
    }

    private fun currentTimestamp(): String =
        timeFormat.get()?.format(Date()) ?: "00:00:00.000"
}
