package app.natki.mobile.core

import kotlinx.coroutines.CancellationException

/** Like runCatching, but a cancelled load stays cancelled instead of reporting a failure over the next one. */
internal inline fun <T> attempt(block: () -> T): Result<T> = try {
    Result.success(block())
} catch (e: CancellationException) {
    throw e
} catch (e: Throwable) {
    Result.failure(e)
}
