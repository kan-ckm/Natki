package app.natki.mobile.offline

import android.content.Context
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.database.StandaloneDatabaseProvider
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.cache.CacheDataSource
import androidx.media3.datasource.cache.NoOpCacheEvictor
import androidx.media3.datasource.cache.SimpleCache
import java.io.File

/**
 * On-disk audio store shared by the downloader and the player. It lives in noBackupFilesDir so
 * downloaded audio never counts against (and breaks) the user's 25 MB Google backup.
 */
@OptIn(UnstableApi::class)
class OfflineCache(context: Context) {
    private val directory = File(context.noBackupFilesDir, "offline/audio")
    private val cache by lazy {
        SimpleCache(directory, NoOpCacheEvictor(), StandaloneDatabaseProvider(context))
    }

    val freeBytes: Long get() = (directory.parentFile?.parentFile ?: directory).usableSpace

    fun keys(): Set<String> = cache.keys.toSet()

    fun bytesOf(key: String): Long = cache.getCachedBytes(key, 0L, C.LENGTH_UNSET.toLong())

    fun remove(keys: Collection<String>) = keys.forEach(cache::removeResource)

    /** Playback only reads; streamed songs must not silently fill up offline storage. */
    fun playbackFactory(upstream: DataSource.Factory): DataSource.Factory =
        CacheDataSource.Factory()
            .setCache(cache)
            .setUpstreamDataSourceFactory(upstream)
            .setCacheWriteDataSinkFactory(null)
            .setFlags(CacheDataSource.FLAG_IGNORE_CACHE_ON_ERROR)

    fun downloadFactory(upstream: DataSource.Factory): CacheDataSource.Factory =
        CacheDataSource.Factory()
            .setCache(cache)
            .setUpstreamDataSourceFactory(upstream)
}
