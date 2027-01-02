package app.natki.mobile.core.phone

import android.Manifest
import android.content.ContentUris
import android.content.Context
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore.Audio.Media
import androidx.core.content.ContextCompat
import app.natki.mobile.core.ResolvedStream
import app.natki.mobile.core.Track
import app.natki.mobile.core.attempt
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import coil.ImageLoader
import coil.decode.DataSource
import coil.decode.ImageSource
import coil.fetch.FetchResult
import coil.fetch.Fetcher
import coil.fetch.SourceResult
import coil.request.Options
import java.io.FileNotFoundException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import okio.Buffer

/** Why a file on the phone doesn't play. */
class PhoneFileGone : Exception(MESSAGE) {
    companion object {
        const val MESSAGE = "phone-file-gone"
    }
}

class PhoneFileLocked : Exception(MESSAGE) {
    companion object {
        const val MESSAGE = "phone-file-locked"
    }
}

/** The music files Android knows of on this phone, read anew whenever they change. */
class PhoneMusic(private val context: Context, private val scope: CoroutineScope) {
    private val _library = MutableStateFlow(PhoneLibrary())
    val library: StateFlow<PhoneLibrary> = _library.asStateFlow()
    private val reading = Mutex()
    private var changed: Job? = null
    private var isWatching = false

    private val watcher = object : ContentObserver(Handler(Looper.getMainLooper())) {
        override fun onChange(selfChange: Boolean) {
            // Copying an album over says so for every song of it
            changed?.cancel()
            changed = scope.launch {
                delay(SETTLE_MS)
                look()
            }
        }
    }

    fun isAllowed(): Boolean = ContextCompat.checkSelfPermission(context, PERMISSION) == PackageManager.PERMISSION_GRANTED

    /** Only when it was never done or the answer to being allowed is another one now. */
    suspend fun lookIfNew() {
        val known = _library.value
        if (known.isAllowed != isAllowed() || (known.isAllowed && !known.isRead)) look()
    }

    suspend fun look(): Unit = withContext(Dispatchers.IO) {
        reading.withLock {
            if (!isAllowed()) {
                _library.value = PhoneLibrary()
                return@withLock
            }
            val started = System.currentTimeMillis()
            attempt { read() }
                .onSuccess {
                    _library.value = PhoneLibrary(it, isAllowed = true, isRead = true)
                    NatkiLog.info(LogCategory.CORE, "Music on the phone -> ${it.size} files", "${System.currentTimeMillis() - started}ms")
                }
                .onFailure {
                    _library.value = PhoneLibrary(_library.value.songs, isAllowed = true, isRead = true)
                    NatkiLog.error(LogCategory.CORE, "Music on the phone could not be read", throwable = it)
                }
            if (!isWatching) {
                isWatching = true
                context.contentResolver.registerContentObserver(Media.EXTERNAL_CONTENT_URI, true, watcher)
            }
        }
    }

    suspend fun find(id: String): PhoneSong? {
        lookIfNew()
        return _library.value.find(id)
    }

    suspend fun stream(id: String): Result<ResolvedStream> = withContext(Dispatchers.IO) {
        if (!isAllowed()) return@withContext Result.failure(PhoneFileLocked())
        val song = find(id) ?: return@withContext Result.failure(PhoneFileGone())
        // The list can be older than the file's end
        try {
            context.contentResolver.openFileDescriptor(Uri.parse(song.uri), "r")?.close()
        } catch (_: FileNotFoundException) {
            return@withContext Result.failure(PhoneFileGone())
        } catch (_: SecurityException) {
            return@withContext Result.failure(PhoneFileLocked())
        }
        Result.success(ResolvedStream(song.uri, codec = "", formatLabel = song.sound, isHls = false, approxDurationSecs = song.track.durationSecs?.toDouble(), headers = emptyMap()))
    }

    private fun read(): List<PhoneSong> {
        val hasBitrate = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R
        val columns = listOfNotNull(
            Media._ID, Media.TITLE, Media.ARTIST, Media.ALBUM, Media.ALBUM_ID, Media.DURATION, Media.DATA, Media.TRACK, Media.DATE_ADDED, Media.SIZE,
            Media.BITRATE.takeIf { hasBitrate },
        )
        val songs = ArrayList<PhoneSong>()
        context.contentResolver.query(Media.EXTERNAL_CONTENT_URI, columns.toTypedArray(), "${Media.IS_MUSIC} != 0", null, null)?.use { c ->
            while (c.moveToNext()) {
                val path = c.getString(6) ?: continue
                val kind = path.substringAfterLast('.', "").lowercase()
                if (kind in UNPLAYABLE) continue
                val mediaId = c.getLong(0)
                val albumId = c.getLong(4)
                val tagged = c.getString(2).orEmpty().let { it.isNotBlank() && it != "<unknown>" }
                val (title, artist) = nameOf(c.getString(1) ?: path.substringAfterLast('/').substringBeforeLast('.'), c.getString(2).orEmpty())
                val folder = path.substringBeforeLast('/')
                val lengthMs = c.getLong(5)
                val bytes = c.getLong(9)
                val bitrate = if (hasBitrate) c.getLong(10) else 0L
                songs += PhoneSong(
                    track = Track(
                        id = phoneSongId(path),
                        title = title,
                        artist = artist,
                        // Without tags Android takes the folder's name for it
                        album = c.getString(3).orEmpty().takeIf { it != "<unknown>" && (tagged || it != folder.substringAfterLast('/')) }.orEmpty(),
                        durationSecs = (lengthMs / 1000).takeIf { it > 0 },
                        thumbnail = "$ALBUM_ART/$albumId?$SONG=$mediaId",
                    ),
                    uri = ContentUris.withAppendedId(Media.EXTERNAL_CONTENT_URI, mediaId).toString(),
                    folder = folder,
                    format = kind.uppercase(),
                    kbps = ((if (bitrate > 0) bitrate else if (lengthMs > 0) bytes * 8_000 / lengthMs else 0) / 1000).toInt(),
                    bytes = bytes,
                    addedAtSecs = c.getLong(8),
                    albumId = albumId,
                    place = c.getInt(7),
                )
            }
        }
        return songs
    }

    companion object {
        val PERMISSION = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) Manifest.permission.READ_MEDIA_AUDIO else Manifest.permission.READ_EXTERNAL_STORAGE
        private const val SETTLE_MS = 1_500L
        private val UNPLAYABLE = setOf("wma", "mid", "midi", "ape", "aiff", "aif", "dsf", "dff", "ra", "amr")
    }
}

private const val ALBUM_ART = "content://media/external/audio/albumart"
private const val SONG = "song"
private const val EMBEDDED = "natki-embedded:"

fun isPhoneCover(url: String): Boolean = url.startsWith(ALBUM_ART)

/** Android's own picture of an album is a small one, the file has it as it was made. Null for every other address. */
fun embeddedCover(url: String): String? = if (isPhoneCover(url)) EMBEDDED + url.substringAfter("?$SONG=") else null

/** Reads what [embeddedCover] stands for. */
class EmbeddedCoverFetcher(private val context: Context, private val mediaId: Long) : Fetcher {
    override suspend fun fetch(): FetchResult = withContext(Dispatchers.IO) {
        val retriever = MediaMetadataRetriever()
        try {
            retriever.setDataSource(context, ContentUris.withAppendedId(Media.EXTERNAL_CONTENT_URI, mediaId))
            val picture = retriever.embeddedPicture ?: throw FileNotFoundException("No picture in the file")
            SourceResult(ImageSource(Buffer().write(picture), context), mimeType = null, dataSource = DataSource.DISK)
        } finally {
            retriever.release()
        }
    }

    class Factory(private val context: Context) : Fetcher.Factory<Uri> {
        override fun create(data: Uri, options: Options, imageLoader: ImageLoader): Fetcher? =
            data.toString().takeIf { it.startsWith(EMBEDDED) }?.removePrefix(EMBEDDED)?.toLongOrNull()?.let { EmbeddedCoverFetcher(context, it) }
    }
}
