package app.natki.mobile

import android.app.Application
import android.content.Context
import android.os.Build
import androidx.compose.runtime.getValue
import app.natki.mobile.core.MusicService
import app.natki.mobile.core.FileAvatarStore
import app.natki.mobile.core.MobileCoreClient
import app.natki.mobile.core.SharedLink
import app.natki.mobile.core.SharedPreferencesNatkiPrefsStore
import app.natki.mobile.core.StorageTrouble
import app.natki.mobile.core.db.NatkiDatabaseHelper
import app.natki.mobile.core.db.SqliteLibraryStore
import app.natki.mobile.core.db.SqliteOfflineStore
import app.natki.mobile.core.db.SqlitePersonalStore
import app.natki.mobile.core.db.SqliteQueueStore
import app.natki.mobile.core.link.AutoSync
import app.natki.mobile.core.link.ComputerLink
import app.natki.mobile.core.link.LibrarySync
import app.natki.mobile.core.link.LinkFile
import app.natki.mobile.core.link.Listener
import app.natki.mobile.core.link.WifiFinder
import app.natki.mobile.core.link.phoneName
import app.natki.mobile.core.phone.EmbeddedCoverFetcher
import app.natki.mobile.core.phone.PhoneMusic
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiCrashHandler
import app.natki.mobile.diag.NatkiLog
import app.natki.mobile.importer.ImportSource
import app.natki.mobile.importer.ImportWorker
import app.natki.mobile.importer.LinkImporter
import app.natki.mobile.offline.OfflineCache
import app.natki.mobile.offline.OfflineRepository
import app.natki.mobile.playback.PlaybackController
import app.natki.mobile.widget.WidgetPainter
import coil.ImageLoader
import coil.ImageLoaderFactory
import coil.disk.DiskCache
import coil.memory.MemoryCache
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Owns the process-wide services. The activity, playback service and download workers must share one
 * core so a bot-check cooldown or IP switch hit by one of them applies to all.
 */
class NatkiApplication : Application(), ImageLoaderFactory {
    val storage = StorageTrouble()
    private val appScope = CoroutineScope(SupervisorJob() + Dispatchers.Default + storage.behind)

    val prefsStore by lazy { SharedPreferencesNatkiPrefsStore(this) }
    val avatars by lazy { FileAvatarStore(this) }
    val songCovers by lazy { FileAvatarStore(this, "song-covers", side = 1000) }

    val offline by lazy {
        OfflineRepository(
            context = this,
            store = SqliteOfflineStore(NatkiDatabaseHelper.get(this)),
            cache = OfflineCache(this),
            scope = appScope,
        )
    }

    private val library by lazy { SqliteLibraryStore(this, onDone = { autoSync.libraryChanged() }) }

    val personal by lazy { SqlitePersonalStore(this, appScope) }

    val phoneMusic by lazy { PhoneMusic(this, appScope) }

    val core by lazy {
        val saved = prefsStore.load()
        MobileCoreClient(
            context = this,
            installedVersion = BuildConfig.VERSION_NAME,
            store = library,
            offline = offline,
            personal = personal,
            phone = phoneMusic,
            ipFamily = saved.ipFamily,
            lyricSources = saved.lyrics.sources,
            playsWithAccount = saved.playsWithAccount,
        )
    }

    val queueStore by lazy { SqliteQueueStore(NatkiDatabaseHelper.get(this)) }

    val widgets by lazy { WidgetPainter(this, appScope) }

    private val playbackOnce = lazy {
        PlaybackController(this, core, personal, queueStore, storage).also {
            // A widget, a headset or a car can start the music without a screen that would tell it
            val saved = prefsStore.load()
            it.setHighQuality(saved.highQualityAudio)
            it.setPrefs(saved.playback, saved.suggestions.hideAi)
            widgets.follow(it)
        }
    }
    val playback by playbackOnce

    /** Null while nobody has asked for music yet, asking for it here starts the service. */
    val playbackIfUp: PlaybackController? get() = if (playbackOnce.isInitialized()) playback else null

    private val linkFile by lazy { LinkFile(this) }
    private val linkCalls by lazy { SharedLink({ linkFile.phoneId }, { phoneName(this) }, { core.accountsToShare }) }

    val computerLink by lazy { ComputerLink(linkFile, linkCalls, WifiFinder(this, { linkFile.phoneId }, { phoneName(this) }), appScope) }

    val librarySync by lazy { LibrarySync(computerLink, linkCalls, library, ::listener, appScope) { withContext(Dispatchers.IO) { prefsStore.load().shareAccounts } } }

    val autoSync: AutoSync by lazy { AutoSync(this, librarySync, { prefsStore.load().autoSync }, appScope) }

    private suspend fun listener(): Listener = withContext(Dispatchers.IO) {
        val profile = prefsStore.load().profile
        Listener(profile.name, avatars.packed(profile.photo))
    }

    val linkImporter by lazy { LinkImporter(core, appScope, core) { source -> ImportWorker.keepRunning(this, source) } }

    /** What accounts have that is new, for those that bring it by themselves. Not more than every few hours. */
    fun importFromAccounts() {
        appScope.launch {
            MusicService.entries.forEach { service ->
                linkImporter.state.first { !it.isRunning }
                if (core.isImportDue(service)) linkImporter.start(ImportSource.Account(service, isQuiet = true))
            }
        }
    }

    /** It may have been allowed in Android's settings meanwhile. */
    fun lookOnPhone() {
        appScope.launch { phoneMusic.lookIfNew() }
    }

    override fun onCreate() {
        super.onCreate()
        NatkiLog.init(this)
        NatkiCrashHandler.install(this)
        NatkiLog.info(
            LogCategory.APP,
            "Natki Mobile started (${BuildConfig.VERSION_NAME})",
            "${Build.MANUFACTURER} ${Build.MODEL}, Android ${Build.VERSION.RELEASE} (SDK ${Build.VERSION.SDK_INT})",
        )
        // Loading the shared core reads files, so it happens off the main thread before the first screen asks for it
        appScope.launch(Dispatchers.IO) { core.coreVersion() }
    }

    /** Cover URLs are immutable, so ignoring cache headers keeps downloaded songs' covers visible offline. */
    override fun newImageLoader(): ImageLoader = ImageLoader.Builder(this)
        .memoryCache { MemoryCache.Builder(this).maxSizePercent(0.20).build() }
        .diskCache {
            DiskCache.Builder()
                .directory(cacheDir.resolve("covers"))
                .maxSizeBytes(128L * 1024L * 1024L)
                .build()
        }
        .respectCacheHeaders(false)
        .components { add(EmbeddedCoverFetcher.Factory(this@NatkiApplication)) }
        .build()

    companion object {
        fun from(context: Context): NatkiApplication = context.applicationContext as NatkiApplication
    }
}
