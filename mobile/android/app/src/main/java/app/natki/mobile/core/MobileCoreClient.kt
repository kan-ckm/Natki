package app.natki.mobile.core

import android.content.Context
import android.graphics.drawable.BitmapDrawable
import android.util.LruCache
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.items
import androidx.core.graphics.ColorUtils
import androidx.palette.graphics.Palette
import app.natki.mobile.core.db.LibraryStore
import app.natki.mobile.core.lyrics.LyricsLoader
import app.natki.mobile.core.offline.ListeningSnapshot
import app.natki.mobile.core.offline.PlayRecord
import app.natki.mobile.core.phone.PhoneFileGone
import app.natki.mobile.core.phone.PhoneFileLocked
import app.natki.mobile.core.phone.PhoneLibrary
import app.natki.mobile.core.phone.PhoneMusic
import app.natki.mobile.core.phone.isOnPhone
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import app.natki.mobile.offline.OfflineRepository
import coil.imageLoader
import coil.request.ImageRequest
import coil.request.SuccessResult
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext

/**
 * What the screens talk to. YouTube and lyrics come from the core shared with the desktop app, the
 * library, downloads and cover colours are this app's own.
 */
class MobileCoreClient(
    context: Context,
    private val installedVersion: String,
    private val store: LibraryStore,
    private val offline: OfflineRepository,
    private val personal: PersonalStore,
    private val phone: PhoneMusic,
    ipFamily: IpFamilyMode,
    lyricSources: LyricSources,
    playsWithAccount: Boolean,
) : NatkiCoreClient, AccountCalls {

    private val appContext = context.applicationContext
    private val shared = SharedCore(appContext.noBackupFilesDir.resolve("core"), accountKey(appContext.noBackupFilesDir.resolve("accounts-key")))
    private val proofWeb = ProofWeb(appContext)
    private val lyricsLoader = LyricsLoader(store, shared, offline)
    private val moodCovers = MoodCovers(appContext.cacheDir.resolve("mood-covers"))
    private val twins = LruCache<String, Track>(64)
    private val paletteCache = object : LruCache<String, CoverPalette>(64) {}

    init {
        // Downloads can start this process without any UI, so the saved choices are applied here
        if (ipFamily != IpFamilyMode.AUTO) runBlocking { shared.setIpFamily(ipFamily) }
        if (lyricSources != LyricSources()) runBlocking { useSources(lyricSources) }
        shared.lendPlayer(SpotifyPlayerWeb(appContext))
        if (playsWithAccount) runBlocking { playWithAccount(true) }
    }

    override suspend fun appVersion(): String = installedVersion

    override suspend fun coreVersion(): String = "natki-core ${shared.version}"

    override suspend fun setIpFamily(mode: IpFamilyMode): Result<Unit> = withContext(Dispatchers.IO) {
        attempt {
            shared.setIpFamily(mode)
            NatkiLog.info(LogCategory.CORE, "IP family set to ${mode.name}")
        }
    }

    override suspend fun currentIpFamily(): String = shared.ipFamilyLabel

    override suspend fun resetYouTubeSession() = withContext(Dispatchers.IO) {
        shared.resetSession()
        NatkiLog.info(LogCategory.CORE, "YouTube session reset")
    }

    override suspend fun classifyStreamError(rawError: String): StreamErrorInfo = when (rawError) {
        PhoneFileGone.MESSAGE -> StreamErrorInfo(StreamErrorKindUi.FILE_GONE, rawError)
        PhoneFileLocked.MESSAGE -> StreamErrorInfo(StreamErrorKindUi.FILE_LOCKED, rawError)
        else -> shared.classifyError(rawError)
    }

    override suspend fun extractCoverPalette(url: String): CoverPalette? = withContext(Dispatchers.IO) {
        val key = url.trim()
        if (key.isEmpty()) return@withContext null
        synchronized(paletteCache) { paletteCache.get(key) }?.let { return@withContext it }

        val extracted = runCatching {
            val req = ImageRequest.Builder(appContext)
                .data(key)
                .size(160)
                .allowHardware(false)
                .build()
            val result = appContext.imageLoader.execute(req)
            val bitmap = ((result as? SuccessResult)?.drawable as? BitmapDrawable)?.bitmap
                ?: return@runCatching null
            val palette = Palette.from(bitmap).maximumColorCount(12).generate()
            val swatch = palette.vibrantSwatch ?: palette.lightVibrantSwatch ?: palette.dominantSwatch
                ?: return@runCatching null
            val rawRgb = swatch.rgb
            val hsl = FloatArray(3)
            ColorUtils.colorToHSL(rawRgb, hsl)
            // Keep dark-mode accent bright enough without neon washout
            hsl[1] = hsl[1].coerceIn(0.18f, 0.72f)
            hsl[2] = hsl[2].coerceIn(0.56f, 0.80f)
            val accentRgb = ColorUtils.HSLToColor(hsl) and 0x00FFFFFF
            val lum = ColorUtils.calculateLuminance(0xFF000000.toInt() or accentRgb).toFloat()
            val inkRgb = if (lum > 0.42f) 0x0A0A0C else 0xFFFFFF
            hsl[2] = 0.14f
            val tintRgb = ColorUtils.HSLToColor(hsl) and 0x00FFFFFF
            CoverPalette(
                accentRgb = accentRgb,
                accentInkRgb = inkRgb,
                surfaceTintRgb = tintRgb,
                luminance = lum,
            )
        }.getOrNull()

        if (extracted != null) {
            synchronized(paletteCache) { paletteCache.put(key, extracted) }
        }
        extracted
    }

    override suspend fun homeFeed(): Result<List<HomeSection>> = withContext(Dispatchers.IO) {
        val started = System.currentTimeMillis()
        attempt { shared.home() }
            .onSuccess { sections ->
                val itemCount = sections.sumOf { it.items.size }
                NatkiLog.info(
                    LogCategory.CORE,
                    "homeFeed loaded (${sections.size} sections, $itemCount items)",
                    "${System.currentTimeMillis() - started}ms",
                )
            }
            .onFailure { err ->
                NatkiLog.error(LogCategory.CORE, "homeFeed failed", throwable = err)
            }
    }

    override suspend fun keptHome(): KeptHome = withContext(Dispatchers.IO) { shared.keptHome() }

    override suspend fun homeForYou(): Result<List<HomeSection>> =
        asked("home for this listener", { it.size }) { shared.homeFor(store.listeningSnapshot(), personal.now()) }

    override suspend fun search(query: String, scope: SearchScope): Result<FoundItems> =
        asked("search[${scope.name}] \"$query\"", { it.items.size }) { shared.search(query, scope) }

    override suspend fun searchMore(token: String): Result<FoundItems> = asked("more results", { it.items.size }) { shared.searchMore(token) }

    override suspend fun searchHints(typed: String): Result<SearchHints> = withContext(Dispatchers.IO) { attempt { shared.searchHints(typed) } }

    override suspend fun moods(): Result<List<MoodGroup>> = asked("moods", { it.size }) { shared.moods() }

    override suspend fun moodItems(mood: Mood): Result<List<HomeItem>> = asked("mood \"${mood.title}\"", { it.size }) { shared.moodItems(mood) }

    override suspend fun savedMoodCover(mood: Mood): String? = withContext(Dispatchers.IO) { moodCovers.get(mood) }

    override suspend fun saveMoodCover(mood: Mood, url: String) = withContext(Dispatchers.IO) { moodCovers.put(mood, url) }

    private suspend fun <T> asked(what: String, count: (T) -> Int, ask: suspend () -> T): Result<T> = withContext(Dispatchers.IO) {
        val started = System.currentTimeMillis()
        attempt { ask() }
            .onSuccess { NatkiLog.info(LogCategory.CORE, "$what -> ${count(it)} items", "${System.currentTimeMillis() - started}ms") }
            .onFailure { NatkiLog.error(LogCategory.CORE, "$what failed", throwable = it) }
    }

    override suspend fun fetchCollection(id: String, kind: CollectionKind): Result<CollectionDetail> =
        withContext(Dispatchers.IO) {
            when (kind) {
                CollectionKind.LIKED_SONGS -> Result.success(
                    CollectionDetail(
                        id = id,
                        title = "Liked songs",
                        subtitle = "",
                        thumbnail = "",
                        kind = CollectionKind.LIKED_SONGS,
                        songs = store.likedSongs(),
                    ),
                )
                CollectionKind.USER_PLAYLIST -> {
                    val found = store.playlists().firstOrNull { it.id == id }
                    if (found != null) Result.success(found.toDetail()) else Result.failure(IllegalArgumentException("Playlist not found"))
                }
                CollectionKind.PHONE -> {
                    phone.lookIfNew()
                    Result.success(phone.library.value.collection(id))
                }
                CollectionKind.YT_PLAYLIST, CollectionKind.YT_ALBUM -> {
                    val started = System.currentTimeMillis()
                    attempt { shared.collection(id, kind) }
                        .onSuccess { detail ->
                            NatkiLog.info(
                                LogCategory.CORE,
                                "fetchCollection ${kind.name} $id -> ${detail.songs.size} tracks",
                                "${System.currentTimeMillis() - started}ms",
                            )
                        }
                        .onFailure { err ->
                            NatkiLog.error(LogCategory.CORE, "fetchCollection $id failed", throwable = err)
                        }
                }
            }
        }

    override suspend fun moreSongs(token: String): Result<MoreSongs> = withContext(Dispatchers.IO) {
        attempt { shared.moreSongs(token) }
            .onFailure { err -> NatkiLog.warn(LogCategory.CORE, "The rest of a playlist failed to load", throwable = err) }
    }

    override fun isOtherServiceLink(text: String): Boolean = shared.isOtherServiceLink(text)

    override suspend fun openLink(url: String): Result<LinkedList> = withContext(Dispatchers.IO) {
        attempt { shared.openLink(url) }
            .onSuccess { NatkiLog.info(LogCategory.CORE, "Link opened (${it.key})", "tracks=${it.tracks.size}") }
            .onFailure { NatkiLog.error(LogCategory.CORE, "Link did not open", throwable = it) }
    }

    override fun findLinkedSongs(tracks: List<LinkedTrack>): Flow<MatchStep> = shared.findLinkedSongs(tracks)

    override val onPhone: StateFlow<PhoneLibrary> get() = phone.library

    override suspend fun lookOnPhone() = phone.lookIfNew()

    /** The song on YouTube that is the same recording as a file on the phone, null when there is none. Any other song is its own. */
    private suspend fun onYouTube(id: String): Track? {
        if (!isOnPhone(id)) return Track(id, "", "")
        val track = phone.find(id)?.track ?: return null
        twins[id]?.let { return it }
        return shared.standIns(personal.now().shown(track), emptySet()).firstOrNull()?.also { twins.put(id, it) }
    }

    override suspend fun candidates(track: LinkedTrack): Result<List<Track>> = asked("candidates for \"${track.title}\"", { it.size }) { shared.candidates(track) }

    override suspend fun songsToCheck(): List<SongToCheck> = withContext(Dispatchers.IO) { store.songsToCheck() }

    override suspend fun noteUnsure(listId: String, asked: List<LinkedTrack>, unsure: List<SongToCheck>) = withContext(Dispatchers.IO) { store.noteUnsure(listId, asked, unsure) }

    override suspend fun chooseMatch(check: SongToCheck, song: Track) = withContext(Dispatchers.IO) {
        shared.chooseMatch(check.wanted, song)
        store.chooseMatch(check, song)
    }

    override suspend fun forgetSongsToCheck() = withContext(Dispatchers.IO) { store.forgetSongsToCheck() }

    override suspend fun importedPlaylist(key: String, name: String, alike: String?): UserPlaylist = withContext(Dispatchers.IO) {
        store.importedPlaylist(key, name, alike)
    }

    override fun beginSignIn(service: MusicService): SignInSession = shared.beginSignIn(service)

    override suspend fun signIn(session: SignInSession): Result<MusicAccount> = withContext(Dispatchers.IO) {
        attempt { shared.signIn(session) }
            .onSuccess { NatkiLog.info(LogCategory.CORE, "Signed in to ${session.service.label}") }
            .onFailure { NatkiLog.warn(LogCategory.CORE, "Signing in to ${session.service.label} failed", throwable = it) }
    }

    override suspend fun signOut(service: MusicService) = withContext(Dispatchers.IO) { shared.signOut(service) }

    override suspend fun account(service: MusicService): MusicAccount = withContext(Dispatchers.IO) { shared.account(service) }

    override suspend fun refreshAccount(service: MusicService): Result<MusicAccount> = withContext(Dispatchers.IO) {
        attempt { shared.refreshAccount(service) }
            .onSuccess { NatkiLog.info(LogCategory.CORE, "${service.label} lists read", "lists=${it.lists.size}") }
            .onFailure { NatkiLog.warn(LogCategory.CORE, "${service.label} lists failed to load", throwable = it) }
    }

    override suspend fun chooseLists(service: MusicService, ids: Set<String>) = withContext(Dispatchers.IO) { shared.chooseLists(service, ids) }

    override suspend fun setAutoImport(service: MusicService, isOn: Boolean) = withContext(Dispatchers.IO) { shared.setAutoImport(service, isOn) }

    override suspend fun isImportDue(service: MusicService): Boolean = withContext(Dispatchers.IO) { shared.isImportDue(service) }

    override suspend fun accountSongs(service: MusicService, list: String): Result<AccountSongs> = withContext(Dispatchers.IO) {
        attempt { shared.accountSongs(service, list) }
            .onFailure { NatkiLog.warn(LogCategory.CORE, "A ${service.label} list failed to load", throwable = it) }
    }

    override suspend fun listBrought(service: MusicService, list: String, playlistId: String) =
        withContext(Dispatchers.IO) { shared.listBrought(service, list, playlistId) }

    override suspend fun importEnded(service: MusicService, brought: BroughtOver) = withContext(Dispatchers.IO) { shared.importEnded(service, brought) }

    override suspend fun listSongs(service: MusicService, list: String): Result<List<AccountSong>> =
        asked("songs of a list at ${service.label}", { it.size }) { shared.listSongs(service, list) }

    override suspend fun leaveOut(service: MusicService, list: String, out: Set<String>, back: Set<String>) =
        withContext(Dispatchers.IO) { shared.leaveOut(service, list, out, back) }

    override suspend fun accountArtists(service: MusicService): Result<List<AccountArtist>> = asked("artists at ${service.label}", { it.size }) { shared.accountArtists(service) }

    override suspend fun findArtist(artist: AccountArtist, step: Int): Result<AccountArtist?> = withContext(Dispatchers.IO) {
        attempt { shared.findArtist(artist, step) }.onFailure { NatkiLog.warn(LogCategory.CORE, "Looking for artists stopped", throwable = it) }
    }

    override suspend fun followed(): List<FollowedArtist> = personal.now().followed

    override suspend fun follow(artist: FollowedArtist) = personal.follow(artist)

    override suspend fun unfollow(ids: List<String>) = ids.forEach { personal.unfollow(it) }

    override suspend fun bringCover(list: AccountList, playlistId: String): Boolean = withContext(Dispatchers.IO) {
        if (list.cover.isEmpty() || !store.wantsCover(playlistId, list.cover)) return@withContext false
        attempt { store.keepCover(playlistId, list.cover, shared.accountCover(list.cover)) }
            .onFailure { NatkiLog.warn(LogCategory.CORE, "A list's cover", throwable = it) }
            .isSuccess
    }

    override suspend fun playWithAccount(isOn: Boolean) = shared.playWithAccount(isOn, proofWeb)

    /** What the computer knows of accounts, see [app.natki.mobile.core.link.SyncCalls.accounts]. */
    val accountsToShare get() = shared

    override suspend fun takeBack(service: MusicService): BroughtOver? = withContext(Dispatchers.IO) { shared.takeBack(service) }

    override suspend fun likeSongs(tracks: List<Track>, newestAtMs: Long): List<String> = withContext(Dispatchers.IO) { store.likeSongs(tracks, newestAtMs) }

    override suspend fun unlikeSongs(ids: List<String>) = withContext(Dispatchers.IO) { store.unlikeSongs(ids) }

    override suspend fun resolveStream(track: Track, highQuality: Boolean): Result<ResolvedStream> = withContext(Dispatchers.IO) {
        if (isOnPhone(track.id)) return@withContext phone.stream(track.id)
        offline.streamFor(track.id)?.let { return@withContext Result.success(it) }
        val playId = personal.now().playId(track.id)
        val asked = askForStream(playId, highQuality)
        val refusal = asked.exceptionOrNull() ?: return@withContext asked
        if (shared.classifyError(refusal.message.orEmpty()).kind !in TAKEN_DOWN) return@withContext asked
        standIn(track, setOf(track.id, playId), highQuality) ?: asked
    }

    private suspend fun askForStream(videoId: String, highQuality: Boolean): Result<ResolvedStream> {
        val started = System.currentTimeMillis()
        return attempt { shared.stream(videoId, highQuality) }
            .onSuccess { stream ->
                NatkiLog.info(
                    LogCategory.CORE,
                    "resolveStream $videoId (${stream.formatLabel})",
                    "hls=${stream.isHls}, hq=$highQuality, ${System.currentTimeMillis() - started}ms",
                )
            }
            .onFailure { err ->
                NatkiLog.error(
                    LogCategory.CORE,
                    "resolveStream $videoId failed",
                    "hq=$highQuality, ${System.currentTimeMillis() - started}ms, ${shared.takeRefusalDetail().orEmpty()}",
                    err,
                )
            }
    }

    private suspend fun standIn(track: Track, gone: Set<String>, highQuality: Boolean): Result<ResolvedStream>? {
        val others = asked("stand-ins for ${track.id}", { it.size }) { shared.standIns(personal.now().shown(track), gone) }.getOrDefault(emptyList())
        for (other in others.take(MOST_STAND_INS)) {
            val stream = askForStream(other.id, highQuality).getOrNull() ?: continue
            val edit = personal.now().edits[track.id] ?: SongEdit()
            personal.edit(track.id, edit.copy(playId = other.id))
            return Result.success(stream.copy(isStandIn = true))
        }
        return null
    }

    override suspend fun versions(track: Track): Result<List<Track>> = asked("versions of ${track.id}", { it.size }) { shared.versions(personal.now().shown(track)) }

    override suspend fun songVideo(track: Track, sharp: Boolean): Result<SongVideo?> = withContext(Dispatchers.IO) {
        // What plays is the file, and a video of the same song hardly ever goes along with it
        if (isOnPhone(track.id)) return@withContext Result.success(null)
        val started = System.currentTimeMillis()
        attempt { shared.video(track, sharp) }
            .onSuccess { video ->
                val found = video?.let { "${it.id}, ${it.width}x${it.height}, hls=${it.isHls}" } ?: "none"
                NatkiLog.info(LogCategory.CORE, "video of ${track.id}", "$found, ${System.currentTimeMillis() - started}ms")
            }
            .onFailure { err -> NatkiLog.warn(LogCategory.CORE, "video of ${track.id} failed", throwable = err) }
    }

    override suspend fun movingCover(track: Track, sharp: Boolean): Result<SongVideo?> =
        asked("moving cover of ${track.id}", { if (it == null) 0 else 1 }) { shared.movingCover(track, sharp) }

    override suspend fun forgetVideo(videoId: String) = shared.forgetVideo(videoId)

    override suspend fun radio(videoId: String): Result<List<Track>> = asked("radio of $videoId", { it.size }) { onYouTube(videoId)?.let { shared.radio(personal.now().playId(it.id)) }.orEmpty() }

    override suspend fun artist(id: String): Result<ArtistDetail> = asked("artist $id", { it.shelves.size }) { shared.artist(id) }

    override suspend fun mix(mix: Mix): Result<List<Track>> = asked("mix ${mix.playlistId}", { it.size }) { shared.mix(mix) }

    override suspend fun songCredits(songId: String): Result<SongCredits> = asked("credits of $songId", { it.artists.size }) { shared.songCredits(onYouTube(songId)?.id ?: error("Not on YouTube")) }

    override fun songInfo(track: Track): Flow<SongInfo> =
        if (isOnPhone(track.id)) flow { onYouTube(track.id)?.let { emitAll(shared.songInfo(it)) } } else shared.songInfo(track)

    override fun looksAiMade(title: String, by: String): Boolean = shared.looksAiMade(title, by)

    override suspend fun forgetStream(videoId: String) = if (isOnPhone(videoId)) Unit else shared.forgetStream(personal.now().playId(videoId))

    override suspend fun getLyrics(track: Track, preferredProvider: String?): Result<LyricsData?> =
        withContext(Dispatchers.IO) {
            attempt { lyricsLoader.load(personal.now().shown(track), preferredProvider) }
                .onFailure { err ->
                    NatkiLog.warn(LogCategory.CORE, "getLyrics failed for ${track.id}", throwable = err)
                }
        }

    override fun lyricsSources(): List<String> = shared.lyricsSources + LyricsLoader.SOURCE_CUSTOM

    override suspend fun setLyricsSources(sources: LyricSources) = withContext(Dispatchers.IO) { useSources(sources) }

    private suspend fun useSources(sources: LyricSources) {
        lyricsLoader.sources = sources
        attempt { shared.setLyricsSources(sources) }
            .onFailure { err -> NatkiLog.warn(LogCategory.CORE, "Lyrics sources not set", throwable = err) }
    }

    override suspend fun importLyricsFromUrl(songId: String, url: String): Result<Unit> =
        withContext(Dispatchers.IO) {
            attempt { store.saveCustomLyrics(songId, lyricsLoader.download(url)) }
        }

    override suspend fun saveCustomLyrics(songId: String, rawText: String) = withContext(Dispatchers.IO) {
        store.saveCustomLyrics(songId, rawText)
    }

    override suspend fun updateLyricsOffset(songId: String, offsetMs: Long) = withContext(Dispatchers.IO) {
        store.updateLyricsOffset(songId, offsetMs)
    }

    override suspend fun clearCustomLyrics(songId: String) = withContext(Dispatchers.IO) {
        store.deleteCustomLyrics(songId)
    }

    override suspend fun toggleLike(track: Track): Boolean = withContext(Dispatchers.IO) {
        store.toggleLike(track)
    }

    override suspend fun isLiked(songId: String): Boolean = withContext(Dispatchers.IO) {
        store.isLiked(songId)
    }

    override fun likes(songId: String): Flow<Boolean> = store.edits.map { store.isLiked(songId) }.distinctUntilChanged().flowOn(Dispatchers.IO)

    /** Goes up with everything that changes in the library. */
    val libraryEdits: Flow<Int> get() = store.edits

    override suspend fun likedSongs(): List<Track> = withContext(Dispatchers.IO) {
        store.likedSongs()
    }

    override suspend fun recordPlay(track: Track): Long = withContext(Dispatchers.IO) {
        store.recordPlay(track)
    }

    override suspend fun recordListen(track: Track, startedAtMs: Long, listenedMs: Long, reachedEnd: Boolean) =
        withContext(Dispatchers.IO) {
            store.recordListen(track, startedAtMs, listenedMs, reachedEnd)
        }

    override suspend fun listens() = withContext(Dispatchers.IO) { store.listens() }

    suspend fun listeningSnapshot(): ListeningSnapshot = withContext(Dispatchers.IO) {
        store.listeningSnapshot()
    }

    /** Finds lyrics for a song that was just downloaded, so they are there without a network too. */
    suspend fun keepLyrics(track: Track) = withContext(Dispatchers.IO) {
        attempt { lyricsLoader.load(personal.now().shown(track), source = null) }
            .onFailure { err -> NatkiLog.warn(LogCategory.CORE, "No lyrics kept for ${track.id}", throwable = err) }
    }

    /** Puts a cover into Coil's disk cache so a downloaded song still shows it without a network. */
    suspend fun warmCover(url: String) {
        if (url.isBlank()) return
        appContext.imageLoader.execute(ImageRequest.Builder(appContext).data(url).build())
    }

    override suspend fun history(limit: Int): List<PlayRecord> = withContext(Dispatchers.IO) { store.history(limit) }

    override suspend fun recentSongs(limit: Int): List<Track> = withContext(Dispatchers.IO) {
        store.recentSongs(limit)
    }

    override suspend fun playlists(): List<UserPlaylist> = withContext(Dispatchers.IO) {
        store.playlists()
    }

    override suspend fun createPlaylist(name: String): UserPlaylist = withContext(Dispatchers.IO) {
        store.createPlaylist(name)
    }

    override suspend fun renamePlaylist(playlistId: String, newName: String) = withContext(Dispatchers.IO) {
        store.renamePlaylist(playlistId, newName)
    }

    override suspend fun playlistPlayed(playlistId: String) = withContext(Dispatchers.IO) { store.playlistPlayed(playlistId) }

    override suspend fun togglePinPlaylist(playlistId: String): Boolean = withContext(Dispatchers.IO) {
        store.togglePinPlaylist(playlistId)
    }

    override suspend fun addSongToPlaylist(playlistId: String, track: Track): Boolean =
        withContext(Dispatchers.IO) {
            store.addSongToPlaylist(playlistId, track)
        }

    override suspend fun addSongsToPlaylist(playlistId: String, tracks: List<Track>): Int =
        withContext(Dispatchers.IO) {
            store.addSongsToPlaylist(playlistId, tracks)
        }

    override suspend fun removeSongFromPlaylist(playlistId: String, songId: String) = withContext(Dispatchers.IO) {
        store.removeSongFromPlaylist(playlistId, songId)
    }

    override suspend fun moveSongInPlaylist(playlistId: String, fromIndex: Int, toIndex: Int) =
        withContext(Dispatchers.IO) {
            store.moveSongInPlaylist(playlistId, fromIndex, toIndex)
        }

    override suspend fun deletePlaylist(playlistId: String, everywhere: Boolean) = withContext(Dispatchers.IO) {
        store.deletePlaylist(playlistId, everywhere)
    }

    override suspend fun deletedPlaylists(): List<UserPlaylist> = withContext(Dispatchers.IO) { store.deletedPlaylists() }

    override suspend fun restorePlaylist(playlistId: String) = withContext(Dispatchers.IO) { store.restorePlaylist(playlistId) }

    override suspend fun saveCollection(detail: CollectionDetail) = withContext(Dispatchers.IO) { store.saveCollection(detail) }

    override suspend fun arrangePlaylists(ids: List<String>) = withContext(Dispatchers.IO) { store.arrangePlaylists(ids) }

    override suspend fun recentSearches(limit: Int): List<String> = withContext(Dispatchers.IO) {
        store.recentSearches(limit)
    }

    override suspend fun recordSearch(query: String) = withContext(Dispatchers.IO) {
        store.recordSearch(query)
    }

    override suspend fun removeSearch(query: String) = withContext(Dispatchers.IO) {
        store.removeSearch(query)
    }

    override suspend fun clearSearches() = withContext(Dispatchers.IO) {
        store.clearSearches()
    }

    private companion object {
        const val MOST_STAND_INS = 2
        val TAKEN_DOWN = setOf(StreamErrorKindUi.GEO_OR_UNAVAILABLE, StreamErrorKindUi.PREMIUM_OR_AGE_RESTRICTED)
    }
}
