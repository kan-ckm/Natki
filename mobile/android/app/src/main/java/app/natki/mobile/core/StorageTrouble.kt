package app.natki.mobile.core

import android.database.sqlite.SQLiteDiskIOException
import android.database.sqlite.SQLiteFullException
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.asSharedFlow

/**
 * A phone without any room left refuses to keep things, which must not take the app and its music down. Work that
 * fails for that reason is given up and [news] says so, every other error is as bad as before.
 */
class StorageTrouble {
    private val _news = MutableSharedFlow<Unit>(extraBufferCapacity = 1)
    val news: Flow<Unit> = _news.asSharedFlow()

    private val isTold = AtomicBoolean()

    /** For what someone asked for: they hear of it every time. */
    val asked = handler { _news.tryEmit(Unit) }

    /** For what the app does by itself: told once, not with every song. */
    val behind = handler { if (isTold.compareAndSet(false, true)) _news.tryEmit(Unit) }

    private fun handler(tell: () -> Unit) = CoroutineExceptionHandler { _, error ->
        if (!error.isNoRoom()) throw error
        NatkiLog.error(LogCategory.APP, "Could not be saved, the storage is full", throwable = error)
        tell()
    }
}

internal fun Throwable.isNoRoom(): Boolean =
    generateSequence(this) { it.cause }.take(8).any { it is SQLiteFullException || it is SQLiteDiskIOException || it.message?.contains("ENOSPC") == true }
