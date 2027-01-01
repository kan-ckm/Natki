package app.natki.mobile.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import app.natki.mobile.core.AppPreferences
import app.natki.mobile.core.AvatarStore
import app.natki.mobile.core.CollectionDetail
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.CoverPalette
import app.natki.mobile.core.HomeSection
import app.natki.mobile.core.IpFamilyMode
import app.natki.mobile.core.LyricsData
import app.natki.mobile.core.LyricsPrefs
import app.natki.mobile.core.NatkiCoreClient
import app.natki.mobile.core.NatkiPrefsStore
import app.natki.mobile.core.PlaybackPrefs
import app.natki.mobile.core.PlayerLook
import app.natki.mobile.core.PlaylistSort
import app.natki.mobile.core.Profile
import app.natki.mobile.core.SuggestionFilter
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.core.link.LibraryChanges
import app.natki.mobile.core.offline.OfflineManager
import app.natki.mobile.core.offline.OfflineSong
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.core.offline.PlayRecord
import app.natki.mobile.core.offline.SmartConfig
import app.natki.mobile.i18n.AppLanguage
import app.natki.mobile.i18n.stringsFor
import app.natki.mobile.importer.ImportPhase
import app.natki.mobile.importer.ImportState
import app.natki.mobile.importer.LinkImporter
import app.natki.mobile.ui.components.ToastEvent
import app.natki.mobile.ui.components.ToastTone
import app.natki.mobile.ui.guide.Guide
import app.natki.mobile.ui.guide.GuideProgress
import app.natki.mobile.ui.guide.Lesson
import app.natki.mobile.update.AppUpdater
import app.natki.mobile.update.AvailableUpdate
import java.io.File
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

enum class AppTab {
    HOME,
    SEARCH,
    LIBRARY,
    SETTINGS,
}

data class UpdateUiState(
    val includeBeta: Boolean = true,
    val isChecking: Boolean = false,
    val availableUpdate: AvailableUpdate? = null,
    val dismissedTag: String? = null,
    val isDownloading: Boolean = false,
    val downloadProgress: Float = 0f,
    val downloadedApk: File? = null,
    val statusText: String? = null,
    val error: String? = null,
)

data class NatkiUiState(
    val version: String = "beta-0.8",
    val coreVersion: String = "natki-core",
    val selectedTab: AppTab = AppTab.HOME,
    val homeZenMode: Boolean = false,
    val isLoadingHome: Boolean = false,
    val homeSections: List<HomeSection> = emptyList(),
    val homeError: String? = null,
    val likedSongs: List<Track> = emptyList(),
    val likedIds: Set<String> = emptySet(),
    val recentSongs: List<Track> = emptyList(),
    val playlists: List<UserPlaylist> = emptyList(),
    val deletedPlaylists: List<UserPlaylist> = emptyList(),
    val history: List<PlayRecord> = emptyList(),
    val libraryAsGrid: Boolean = true,
    val playlistSort: PlaylistSort = PlaylistSort.RECENT,
    val openCollection: CollectionDetail? = null,
    val isLoadingCollection: Boolean = false,
    val collectionError: String? = null,
    val isLoadingMoreSongs: Boolean = false,
    val lyricsTrackId: String? = null,
    val lyricsPreferredProvider: String? = null,
    val isLoadingLyrics: Boolean = false,
    val lyrics: LyricsData? = null,
    val highQualityAudio: Boolean = true,
    val language: AppLanguage = AppLanguage.EN,
    val coverAccentEnabled: Boolean = false,
    val reduceMotion: Boolean = false,
    val playbackPrefs: PlaybackPrefs = PlaybackPrefs(),
    val lyricsPrefs: LyricsPrefs = LyricsPrefs(),
    val knowsLyricsTap: Boolean = true,
    val knowsQueueSwipe: Boolean = true,
    val suggestions: SuggestionFilter = SuggestionFilter(),
    val glass: Boolean = true,
    val bannerTurns: Boolean = true,
    val ipFamily: IpFamilyMode = IpFamilyMode.AUTO,
    val currentCoverPalette: CoverPalette? = null,
    val offlineSongs: List<OfflineSong> = emptyList(),
    val downloadsPaused: Boolean = false,
    val downloadWifiOnly: Boolean = true,
    val autoSync: Boolean = true,
    val smartDownloads: SmartConfig = SmartConfig(),
    val importLink: ImportLinkUi = ImportLinkUi(),
    val update: UpdateUiState = UpdateUiState(),
    val profile: Profile = Profile(),
    val toast: ToastEvent? = null,
    /** Lies over the app while it is there. */
    val guide: Guide? = null,
    /** Whether someone needs the first run is only known once the library has been read. */
    val isGuideDecided: Boolean = false,
    val lessonsDone: Set<String> = emptySet(),
) {
    /** One at a time: the swipe is only shown to someone who has found the lyrics. */
    val playerHint: PlayerHint?
        get() = if (!knowsLyricsTap) PlayerHint.LYRICS else PlayerHint.QUEUE.takeIf { !knowsQueueSwipe }
}

/** Far beyond any real playlist, so an answer that keeps pointing at itself can't load forever. */
private const val MAX_COLLECTION_PAGES = 100

/** As long as the desktop lets it be. */
private const val MAX_NAME = 32

private const val SOURCES_SETTLE_MS = 600L

private const val HISTORY_PLAYS = 400

class NatkiViewModel(
    private val core: NatkiCoreClient,
    private val updater: AppUpdater? = null,
    private val installedVersion: String = "beta-0.8",
    private val prefsStore: NatkiPrefsStore? = null,
    private val offline: OfflineManager? = null,
    private val importer: LinkImporter? = null,
    private val avatars: AvatarStore? = null,
    private val synced: Flow<LibraryChanges> = emptyFlow(),
    private val background: CoroutineDispatcher = Dispatchers.Default,
) : ViewModel() {

    private val initialPrefs = prefsStore?.load() ?: AppPreferences()

    private val _state = MutableStateFlow(
        NatkiUiState(
            version = installedVersion,
            homeZenMode = initialPrefs.homeZenMode,
            highQualityAudio = initialPrefs.highQualityAudio,
            language = initialPrefs.language,
            coverAccentEnabled = initialPrefs.coverAccentEnabled,
            reduceMotion = initialPrefs.reduceMotion,
            ipFamily = initialPrefs.ipFamily,
            downloadWifiOnly = initialPrefs.downloadWifiOnly,
            autoSync = initialPrefs.autoSync,
            smartDownloads = initialPrefs.smartDownloads,
            update = UpdateUiState(includeBeta = initialPrefs.includeBetaUpdates),
            profile = initialPrefs.profile,
            libraryAsGrid = initialPrefs.libraryAsGrid,
            playlistSort = initialPrefs.playlistSort,
            playbackPrefs = initialPrefs.playback,
            lyricsPrefs = initialPrefs.lyrics,
            knowsLyricsTap = initialPrefs.knowsLyricsTap,
            knowsQueueSwipe = initialPrefs.knowsQueueSwipe,
            suggestions = initialPrefs.suggestions,
            glass = initialPrefs.glass,
            bannerTurns = initialPrefs.bannerTurns,
            lessonsDone = initialPrefs.lessonsDone,
        ),
    )
    val state: StateFlow<NatkiUiState> = _state.asStateFlow()

    /** On its own: it moves many times a song and would take every page along. */
    val downloadProgress: StateFlow<Map<String, Float>> = offline?.progress ?: MutableStateFlow(emptyMap())

    val search = SearchModel(core, viewModelScope, importer?.let { ::importFound })

    private var collectionJob: Job? = null
    private var lyricsJob: Job? = null
    private var lyricsTrack: Track? = null
    private var sourcesJob: Job? = null
    private var updateJob: Job? = null
    private var paletteJob: Job? = null
    private var filterJob: Job? = null
    /** Everything YouTube suggested, so a filter that is turned off again needs no connection. */
    private var allSections: List<HomeSection> = emptyList()
    private var lastToastId = 0L
    private var guideAt = initialPrefs.guideAt

    init {
        viewModelScope.launch {
            val coreVer = runCatching { core.coreVersion() }.getOrDefault("natki-core")
            _state.update { it.copy(coreVersion = coreVer) }
        }
        if (offline != null) {
            viewModelScope.launch {
                offline.songs.collect { songs -> _state.update { it.copy(offlineSongs = songs) } }
            }
            viewModelScope.launch {
                offline.isPaused.collect { paused -> _state.update { it.copy(downloadsPaused = paused) } }
            }
        }
        if (importer != null) viewModelScope.launch { importer.state.collect(::onImportState) }
        viewModelScope.launch { synced.collect(::onSynced) }
        refreshAll()
        if (updater != null) {
            checkForUpdates(userInitiated = false)
        }
    }

    /** Whatever came from the computer shows at once, wherever someone is. */
    private suspend fun onSynced(changes: LibraryChanges) {
        _state.update { now ->
            val open = now.openCollection
            now.copy(openCollection = changes.renamed[open?.id]?.let { open?.copy(id = it) } ?: open)
        }
        refreshLibrary()
        val song = lyricsTrack
        if (song != null && (song.id in changes.offsets || changes.lyrics.any { it.songId == song.id })) reloadLyrics(song)
        val profile = _state.value.profile
        if (profile.name.isEmpty() && changes.name.isNotBlank()) setProfileName(changes.name)
        if (profile.photo.isEmpty() && changes.photo.isNotEmpty()) avatars?.keepPacked(changes.photo)?.let { useProfilePhoto(it) }
    }

    private fun currentStrings() = stringsFor(_state.value.language)

    private fun persistPrefs() {
        val s = _state.value
        prefsStore?.save(
            AppPreferences(
                highQualityAudio = s.highQualityAudio,
                includeBetaUpdates = s.update.includeBeta,
                language = s.language,
                coverAccentEnabled = s.coverAccentEnabled,
                reduceMotion = s.reduceMotion,
                homeZenMode = s.homeZenMode,
                ipFamily = s.ipFamily,
                downloadWifiOnly = s.downloadWifiOnly,
                autoSync = s.autoSync,
                smartDownloads = s.smartDownloads,
                profile = s.profile,
                libraryAsGrid = s.libraryAsGrid,
                playlistSort = s.playlistSort,
                playback = s.playbackPrefs,
                lyrics = s.lyricsPrefs,
                knowsLyricsTap = s.knowsLyricsTap,
                knowsQueueSwipe = s.knowsQueueSwipe,
                suggestions = s.suggestions,
                glass = s.glass,
                bannerTurns = s.bannerTurns,
                guideAt = guideAt,
                lessonsDone = s.lessonsDone,
            ),
        )
    }

    fun downloadTracks(tracks: List<Track>) {
        val manager = offline ?: return
        viewModelScope.launch {
            val added = manager.download(tracks)
            val s = currentStrings()
            postToast(if (added > 0) s.downloads.downloadsQueued(added) else s.downloads.downloadsNothingNew)
        }
    }

    fun removeDownloads(songIds: Set<String>) {
        val manager = offline ?: return
        if (songIds.isEmpty()) return
        viewModelScope.launch {
            val onTheWay = manager.songs.value.any { it.track.id in songIds && it.status != OfflineStatus.READY }
            manager.remove(songIds)
            val s = currentStrings().downloads
            postToast(if (onTheWay) s.downloadsCancelled(songIds.size) else s.downloadsRemoved(songIds.size))
        }
    }

    fun setDownloadsPaused(paused: Boolean) {
        if (paused) offline?.pause() else offline?.resume()
    }

    fun keepDownload(songId: String) {
        val manager = offline ?: return
        viewModelScope.launch {
            manager.keepPermanently(songId)
            postToast(currentStrings().downloads.downloadKept)
        }
    }

    fun clearSmartDownloads() {
        val manager = offline ?: return
        viewModelScope.launch { postToast(currentStrings().downloads.smartCleared(manager.clearSmart())) }
    }

    fun protectQueueFromEviction(songIds: Set<String>) {
        offline?.protectQueue(songIds)
    }

    fun setDownloadWifiOnly(enabled: Boolean) {
        _state.update { it.copy(downloadWifiOnly = enabled) }
        applyDownloadSettings()
    }

    fun setAutoSync(enabled: Boolean) {
        _state.update { it.copy(autoSync = enabled) }
        persistPrefs()
    }

    fun setSmartDownloads(config: SmartConfig) {
        if (config == _state.value.smartDownloads) return
        _state.update { it.copy(smartDownloads = config) }
        applyDownloadSettings()
    }

    private fun applyDownloadSettings() {
        // Workers read the saved settings, so they must be written before anything is scheduled
        persistPrefs()
        val s = _state.value
        offline?.applySettings(s.smartDownloads, s.downloadWifiOnly)
    }

    fun selectTab(tab: AppTab) {
        _state.update { it.copy(selectedTab = tab) }
    }

    fun setHomeZenMode(enabled: Boolean) {
        _state.update { it.copy(homeZenMode = enabled) }
        persistPrefs()
        if (!enabled && _state.value.homeSections.isEmpty()) {
            loadHome()
        }
    }

    fun setLibraryAsGrid(asGrid: Boolean) {
        _state.update { it.copy(libraryAsGrid = asGrid) }
        persistPrefs()
    }

    fun setPlaylistSort(sort: PlaylistSort) {
        _state.update { it.copy(playlistSort = sort) }
        persistPrefs()
    }

    fun refreshAll() {
        viewModelScope.launch {
            _state.update { it.copy(version = installedVersion) }
            refreshLibrary()
            if (!_state.value.homeZenMode) {
                loadHome()
            }
        }
    }

    fun loadHome() {
        viewModelScope.launch {
            _state.update { it.copy(isLoadingHome = true, homeError = null) }
            core.homeFeed()
                .onSuccess { sections ->
                    allSections = sections
                    val shown = filtered(sections)
                    _state.update { it.copy(isLoadingHome = false, homeSections = shown) }
                }
                .onFailure {
                    val words = currentStrings()
                    // What YouTube said is in the log, here it would only be a code
                    _state.update { it.copy(isLoadingHome = false, homeError = words.homeLoadErrorFallback) }
                    // With the old suggestions still there the page has no place of its own to say so
                    if (_state.value.homeSections.isNotEmpty()) postToast(words.homeLoadErrorTitle, tone = ToastTone.WARN)
                }
        }
    }

    private suspend fun filtered(sections: List<HomeSection>): List<HomeSection> =
        withContext(background) { _state.value.suggestions.apply(sections, core::looksAiMade) }

    fun setSuggestions(filter: SuggestionFilter) {
        _state.update { it.copy(suggestions = filter) }
        persistPrefs()
        filterJob?.cancel()
        filterJob = viewModelScope.launch {
            val shown = filtered(allSections)
            _state.update { it.copy(homeSections = shown) }
        }
    }

    /** The list that is already on the screen when nothing in it changed. */
    private fun <T> List<T>.orSame(shown: List<T>): List<T> = if (this == shown) shown else this

    fun refreshLibrary() {
        viewModelScope.launch {
            val liked = core.likedSongs()
            val recent = core.recentSongs(30)
            val history = core.history(HISTORY_PLAYS)
            val playlists = core.playlists()
            val deleted = core.deletedPlaylists()
            _state.update { prev ->
                // Keep any open local collection synced immediately (Cross-View State Sync)
                val refreshedCollection = when (val col = prev.openCollection) {
                    null -> null
                    else -> when (col.kind) {
                        CollectionKind.LIKED_SONGS -> col.copy(
                            title = stringsFor(prev.language).filterLiked,
                            songs = liked,
                        )
                        CollectionKind.USER_PLAYLIST -> playlists.firstOrNull { it.id == col.id }?.toDetail()
                        CollectionKind.YT_PLAYLIST, CollectionKind.YT_ALBUM -> col
                    }
                }
                prev.copy(
                    likedSongs = liked.orSame(prev.likedSongs),
                    likedIds = liked.map { s -> s.id }.toSet(),
                    recentSongs = recent.orSame(prev.recentSongs),
                    history = history.orSame(prev.history),
                    playlists = playlists.orSame(prev.playlists),
                    deletedPlaylists = deleted.orSame(prev.deletedPlaylists),
                    openCollection = refreshedCollection,
                )
            }
            if (!_state.value.isGuideDecided) decideGuide(hasMusic = liked.isNotEmpty() || playlists.isNotEmpty() || history.isNotEmpty())
        }
    }

    private fun decideGuide(hasMusic: Boolean) {
        val step = GuideProgress.resume(guideAt, hasMusic)
        _state.update { it.copy(guide = step?.let(Guide::Tour), isGuideDecided = true) }
        if (step == null && guideAt != GuideProgress.DONE) keepGuideAt(GuideProgress.DONE)
    }

    private fun keepGuideAt(place: String) {
        guideAt = place
        persistPrefs()
    }

    fun goInGuide(to: Guide) {
        _state.update { it.copy(guide = to) }
        // Seen again later on it starts over every time
        if (to is Guide.Tour && guideAt != GuideProgress.DONE) keepGuideAt(to.step.name)
    }

    /** Whoever leaves early is told where to find it again. */
    fun closeGuide(isOver: Boolean) {
        val wasFirst = guideAt != GuideProgress.DONE
        _state.update { it.copy(guide = null) }
        if (wasFirst) keepGuideAt(GuideProgress.DONE)
        if (wasFirst && !isOver) postToast(currentStrings().guide.skipped)
    }

    fun lessonDone(lesson: Lesson) {
        _state.update { it.copy(lessonsDone = it.lessonsDone + lesson.name) }
        persistPrefs()
    }

    fun openCollection(id: String, kind: CollectionKind, seedTitle: String = "", seedThumb: String = "") {
        collectionJob?.cancel()
        val kept = savedCollection(id)
        collectionJob = viewModelScope.launch {
            _state.update {
                it.copy(
                    isLoadingCollection = kept == null,
                    isLoadingMoreSongs = false,
                    collectionError = null,
                    openCollection = CollectionDetail(
                        id = id,
                        title = seedTitle.ifBlank {
                            if (kind == CollectionKind.LIKED_SONGS) currentStrings().filterLiked else ""
                        },
                        subtitle = kept?.saved?.artist.orEmpty(),
                        thumbnail = seedThumb,
                        kind = kind,
                        songs = kept?.songs.orEmpty(),
                    ),
                )
            }
            core.fetchCollection(id, kind)
                .onSuccess { detail ->
                    val displayDetail = if (kind == CollectionKind.LIKED_SONGS) {
                        detail.copy(title = currentStrings().filterLiked)
                    } else {
                        detail
                    }
                    _state.update {
                        it.copy(
                            isLoadingCollection = false,
                            openCollection = displayDetail,
                            collectionError = null,
                        )
                    }
                    loadRemainingSongs()
                    bringUpToDate(id)
                }
                .onFailure {
                    // Saved songs are still there without a network
                    if (kept != null) return@onFailure
                    _state.update {
                        it.copy(
                            isLoadingCollection = false,
                            collectionError = currentStrings().collectionLoadError,
                        )
                    }
                }
        }
    }

    private fun savedCollection(id: String): UserPlaylist? = _state.value.playlists.firstOrNull { it.id == id && it.saved != null }

    /** A saved playlist of someone else goes on changing, what is kept of it follows whenever it is opened. */
    private suspend fun bringUpToDate(id: String) {
        val kept = savedCollection(id) ?: return
        val now = _state.value.openCollection?.takeIf { it.id == id && it.more == null && it.songs.isNotEmpty() } ?: return
        if (now.songs.distinctBy { it.id } == kept.songs && now.title == kept.name) return
        core.saveCollection(now)
        refreshLibrary()
    }

    fun toggleSaved(detail: CollectionDetail) {
        viewModelScope.launch {
            val words = currentStrings().screens
            if (savedCollection(detail.id) != null) {
                core.deletePlaylist(detail.id)
                postToast(words.goneFromLibrary(1))
            } else {
                core.saveCollection(detail)
                postToast(words.savedToLibrary)
            }
            refreshLibrary()
        }
    }

    /** YouTube hands out a long playlist a hundred songs at a time; the first ones show while the rest arrive. */
    private suspend fun loadRemainingSongs() {
        repeat(MAX_COLLECTION_PAGES) {
            val token = _state.value.openCollection?.more ?: return
            _state.update { it.copy(isLoadingMoreSongs = true) }
            val page = core.moreSongs(token).getOrNull()
            _state.update { prev ->
                val open = prev.openCollection
                if (page == null || open?.more != token) {
                    prev.copy(isLoadingMoreSongs = false)
                } else {
                    // YouTube's second page can start over from the first song
                    val have = open.songs.mapTo(HashSet()) { it.id }
                    prev.copy(
                        isLoadingMoreSongs = page.more != null,
                        openCollection = open.copy(
                            songs = open.songs + page.songs.filter { have.add(it.id) },
                            more = page.more,
                        ),
                    )
                }
            }
            if (page == null) return
        }
        _state.update { it.copy(isLoadingMoreSongs = false) }
    }

    fun retryRemainingSongs() {
        if (_state.value.isLoadingMoreSongs) return
        collectionJob?.cancel()
        collectionJob = viewModelScope.launch { loadRemainingSongs() }
    }

    fun openLikedCollection() {
        openCollection("liked", CollectionKind.LIKED_SONGS, seedTitle = currentStrings().filterLiked)
    }

    fun openUserPlaylist(playlist: UserPlaylist) {
        playlist.saved?.let { return openCollection(playlist.id, it.kind, playlist.name, it.cover) }
        collectionJob?.cancel()
        _state.update {
            it.copy(
                isLoadingMoreSongs = false,
                isLoadingCollection = false,
                collectionError = null,
                openCollection = playlist.toDetail(),
            )
        }
    }

    fun closeCollection() {
        collectionJob?.cancel()
        _state.update {
            it.copy(
                openCollection = null,
                isLoadingCollection = false,
                isLoadingMoreSongs = false,
                collectionError = null,
            )
        }
    }

    fun toggleLike(track: Track) {
        viewModelScope.launch {
            val likedNow = core.toggleLike(track)
            refreshLibrary()
            val s = currentStrings()
            postToast(if (likedNow) s.addedToLiked else s.removedFromLiked)
        }
    }

    private fun importFound(link: String) {
        showImportLink(link)
        startImport()
    }

    fun showImportLink(link: String = "") {
        val running = importer?.state?.value?.isRunning == true
        if (!running) importer?.clear()
        _state.update { it.copy(importLink = it.importLink.copy(visible = true, link = link, notALink = false)) }
    }

    fun setImportLink(link: String) =
        _state.update { it.copy(importLink = it.importLink.copy(link = link, notALink = false)) }

    fun startImport() {
        val link = _state.value.importLink.link.trim()
        if (link.isEmpty()) return
        if (core.isOtherServiceLink(link)) {
            importer?.start(link)
        } else {
            _state.update { it.copy(importLink = it.importLink.copy(notALink = true)) }
        }
    }

    fun stopImport() {
        importer?.stop()
    }

    /** Hides it only; a running import goes on and says when it is done. */
    fun closeImportLink() = _state.update { it.copy(importLink = it.importLink.copy(visible = false)) }

    fun openImportedPlaylist() {
        val key = importer?.state?.value?.key ?: return
        closeImportLink()
        viewModelScope.launch {
            openUserPlaylist(core.importedPlaylist(key, importer.state.value.title))
        }
    }

    private fun reopenImportLink() = _state.update { it.copy(importLink = it.importLink.copy(visible = true)) }

    private fun onImportState(next: ImportState) {
        val before = _state.value.importLink
        _state.update { it.copy(importLink = it.importLink.copy(state = next)) }
        if (next.saves != before.state.saves) refreshLibrary()
        if (next.heldBack && !before.state.heldBack && !before.visible) {
            val text = currentStrings().importLink
            postToast(text.heldBack, tone = ToastTone.WARN, actionLabel = text.view, onAction = ::reopenImportLink)
        }
        if (before.state.isRunning && !next.isRunning && !before.visible) {
            val text = currentStrings().importLink
            postToast(
                next.resultText(text),
                tone = if (next.phase == ImportPhase.DONE) ToastTone.INFO else ToastTone.WARN,
                actionLabel = text.view,
                onAction = ::reopenImportLink,
            )
        }
    }

    fun createPlaylist(name: String, firstSong: Track? = null) {
        val trimmed = name.trim()
        if (trimmed.isEmpty()) return
        viewModelScope.launch {
            val playlist = core.createPlaylist(trimmed)
            if (firstSong != null) core.addSongToPlaylist(playlist.id, firstSong)
            refreshLibrary()
            postToast(currentStrings().playlistCreated(trimmed))
        }
    }

    fun renamePlaylist(playlistId: String, newName: String) {
        val trimmed = newName.trim()
        if (trimmed.isEmpty()) return
        viewModelScope.launch {
            core.renamePlaylist(playlistId, trimmed)
            refreshLibrary()
            postToast(currentStrings().playlistRenamed)
        }
    }

    fun togglePinPlaylist(playlistId: String) {
        viewModelScope.launch {
            val pinned = core.togglePinPlaylist(playlistId)
            refreshLibrary()
            val s = currentStrings()
            postToast(if (pinned) s.playlistPinned else s.playlistUnpinned)
        }
    }

    fun setPinned(playlists: List<UserPlaylist>, pinned: Boolean) {
        viewModelScope.launch {
            playlists.filter { it.isPinned != pinned }.forEach { core.togglePinPlaylist(it.id) }
            refreshLibrary()
            postToast(currentStrings().run { if (pinned) playlistPinned else playlistUnpinned })
        }
    }

    /** [ids] are all of them. The page shows the new order at once, it is written down after. */
    fun arrangePlaylists(ids: List<String>) {
        val places = ids.withIndex().associate { (at, id) -> id to at }
        _state.update { now -> now.copy(playlists = now.playlists.map { it.copy(position = places[it.id] ?: it.position) }) }
        setPlaylistSort(PlaylistSort.OWN)
        viewModelScope.launch {
            core.arrangePlaylists(ids)
            refreshLibrary()
        }
    }

    fun playlistPlayed(playlistId: String) {
        viewModelScope.launch {
            core.playlistPlayed(playlistId)
            refreshLibrary()
        }
    }

    fun addTrackToPlaylist(playlistId: String, track: Track) {
        viewModelScope.launch {
            val added = core.addSongToPlaylist(playlistId, track)
            refreshLibrary()
            val s = currentStrings()
            postToast(if (added) s.addedToPlaylist else s.alreadyInPlaylist)
        }
    }

    fun saveQueueAsPlaylist(name: String, tracks: List<Track>) {
        val trimmed = name.trim()
        if (trimmed.isEmpty() || tracks.isEmpty()) return
        viewModelScope.launch {
            val playlist = core.createPlaylist(trimmed)
            val addedCount = core.addSongsToPlaylist(playlist.id, tracks)
            refreshLibrary()
            postToast(currentStrings().queueSavedPlaylist(playlist.name, addedCount))
        }
    }

    fun removeTrackFromPlaylist(playlistId: String, songId: String) = removeTracksFromPlaylist(playlistId, listOf(songId))

    fun removeTracksFromPlaylist(playlistId: String, songIds: List<String>) {
        viewModelScope.launch {
            songIds.forEach { core.removeSongFromPlaylist(playlistId, it) }
            refreshLibrary()
            postToast(currentStrings().removedFromPlaylist)
        }
    }

    fun moveTrackInPlaylist(playlistId: String, fromIndex: Int, toIndex: Int) {
        viewModelScope.launch {
            core.moveSongInPlaylist(playlistId, fromIndex, toIndex)
            refreshLibrary()
        }
    }

    fun deletePlaylists(ids: Set<String>, everywhere: Boolean) {
        viewModelScope.launch {
            ids.forEach { core.deletePlaylist(it, everywhere) }
            refreshLibrary()
            postToast(currentStrings().screens.goneFromLibrary(ids.size))
        }
    }

    fun deletePlaylist(playlistId: String, everywhere: Boolean) {
        viewModelScope.launch {
            core.deletePlaylist(playlistId, everywhere)
            refreshLibrary()
            val strings = currentStrings()
            postToast(strings.playlistDeleted, actionLabel = strings.devices.undo, onAction = { restorePlaylist(playlistId) })
        }
    }

    fun restorePlaylist(playlistId: String) {
        viewModelScope.launch {
            core.restorePlaylist(playlistId)
            refreshLibrary()
        }
    }

    fun loadLyricsFor(
        track: Track,
        forceReload: Boolean = false,
        preferredProvider: String? = _state.value.lyricsPreferredProvider,
    ) {
        val effectiveProvider = if (_state.value.lyricsTrackId != track.id && !forceReload) {
            null
        } else {
            preferredProvider
        }
        if (!forceReload &&
            _state.value.lyricsTrackId == track.id &&
            _state.value.lyricsPreferredProvider == effectiveProvider &&
            _state.value.lyrics != null
        ) {
            return
        }
        lyricsTrack = track
        lyricsJob?.cancel()
        lyricsJob = viewModelScope.launch {
            _state.update {
                it.copy(
                    lyricsTrackId = track.id,
                    lyricsPreferredProvider = effectiveProvider,
                    isLoadingLyrics = true,
                    lyrics = null,
                )
            }
            core.getLyrics(track, effectiveProvider)
                .onSuccess { data ->
                    _state.update { it.copy(isLoadingLyrics = false, lyrics = data) }
                }
                .onFailure {
                    _state.update { it.copy(isLoadingLyrics = false, lyrics = null) }
                }
        }
    }

    fun lyricsSources(): List<String> = core.lyricsSources()

    /** The song may have moved on while someone was typing, then the one playing now keeps its lyrics on the screen. */
    private fun reloadLyrics(track: Track) {
        if (_state.value.lyricsTrackId == track.id) loadLyricsFor(track, forceReload = true, preferredProvider = null)
    }

    fun selectLyricsProvider(track: Track, provider: String?) {
        loadLyricsFor(track, forceReload = true, preferredProvider = provider)
    }

    fun importLyricsFromUrl(track: Track, url: String) {
        val trimmed = url.trim()
        if (!trimmed.startsWith("http://") && !trimmed.startsWith("https://")) {
            postToast(currentStrings().lyricsUrlInvalid, tone = ToastTone.WARN)
            return
        }
        viewModelScope.launch {
            core.importLyricsFromUrl(track.id, trimmed)
                .onSuccess {
                    reloadLyrics(track)
                    postToast(currentStrings().lyricsSaved)
                }
                .onFailure {
                    postToast(currentStrings().lyricsImportFailed, tone = ToastTone.ERROR)
                }
        }
    }

    fun saveCustomLyrics(track: Track, rawText: String) {
        val trimmed = rawText.trim()
        if (trimmed.isEmpty()) return
        viewModelScope.launch {
            core.saveCustomLyrics(track.id, trimmed)
            reloadLyrics(track)
            postToast(currentStrings().lyricsSaved)
        }
    }

    fun adjustLyricsOffset(track: Track, deltaMs: Long) {
        val currentOffset = _state.value.lyrics?.takeIf { _state.value.lyricsTrackId == track.id }?.offsetMs ?: 0L
        val nextOffset = (currentOffset + deltaMs).coerceIn(-15_000L, 15_000L)
        viewModelScope.launch {
            core.updateLyricsOffset(track.id, nextOffset)
            _state.update { prev ->
                if (prev.lyricsTrackId == track.id && prev.lyrics != null) {
                    prev.copy(lyrics = prev.lyrics.copy(offsetMs = nextOffset))
                } else {
                    prev
                }
            }
        }
    }

    fun clearCustomLyrics(track: Track) {
        viewModelScope.launch {
            core.clearCustomLyrics(track.id)
            reloadLyrics(track)
            postToast(currentStrings().lyricsCleared)
        }
    }

    fun setHighQualityAudio(enabled: Boolean) {
        _state.update { it.copy(highQualityAudio = enabled) }
        persistPrefs()
    }

    fun setPlaybackPrefs(playback: PlaybackPrefs) {
        _state.update { it.copy(playbackPrefs = playback) }
        persistPrefs()
    }

    fun setLyricsPrefs(lyrics: LyricsPrefs) {
        val before = _state.value.lyricsPrefs.sources
        _state.update { it.copy(lyricsPrefs = lyrics) }
        persistPrefs()
        if (lyrics.sources == before) return
        sourcesJob?.cancel()
        sourcesJob = viewModelScope.launch {
            // Several are often changed in a row, every one of them would ask all over again
            delay(SOURCES_SETTLE_MS)
            core.setLyricsSources(lyrics.sources)
            // Lyrics from a source picked by hand stay
            if (_state.value.lyricsPreferredProvider == null) lyricsTrack?.let { loadLyricsFor(it, forceReload = true, preferredProvider = null) }
        }
    }

    /** Done once, so nobody has to be told any more. */
    fun learn(hint: PlayerHint) {
        val before = _state.value
        val after = when (hint) {
            PlayerHint.LYRICS -> before.copy(knowsLyricsTap = true)
            PlayerHint.QUEUE -> before.copy(knowsQueueSwipe = true)
        }
        if (after == before) return
        _state.update { it.copy(knowsLyricsTap = after.knowsLyricsTap, knowsQueueSwipe = after.knowsQueueSwipe) }
        persistPrefs()
    }

    fun setPlayerLook(look: PlayerLook) = setPlaybackPrefs(_state.value.playbackPrefs.copy(look = look))

    fun setGlass(enabled: Boolean) {
        _state.update { it.copy(glass = enabled) }
        persistPrefs()
    }

    fun setBannerTurns(enabled: Boolean) {
        _state.update { it.copy(bannerTurns = enabled) }
        persistPrefs()
    }

    fun setLanguage(language: AppLanguage) {
        if (_state.value.language == language) return
        _state.update { it.copy(language = language) }
        persistPrefs()
    }

    fun setCoverAccentEnabled(enabled: Boolean, currentTrack: Track? = null) {
        _state.update {
            it.copy(
                coverAccentEnabled = enabled,
                currentCoverPalette = if (enabled) it.currentCoverPalette else null,
            )
        }
        persistPrefs()
        if (enabled && currentTrack != null) {
            updateCoverPaletteFor(currentTrack)
        }
    }

    fun setProfileName(name: String) {
        _state.update { it.copy(profile = it.profile.copy(name = name.trim().take(MAX_NAME))) }
        persistPrefs()
    }

    /** Without a [photo] the one that is there goes. */
    fun setProfilePhoto(photo: String?) {
        val store = avatars ?: return
        viewModelScope.launch {
            val kept = photo?.let { store.keep(it) ?: return@launch postToast(currentStrings().screens.profile.photoFailed, tone = ToastTone.ERROR) }
            val before = _state.value.profile.photo
            useProfilePhoto(kept.orEmpty())
            if (before.isNotEmpty()) store.forget(before)
        }
    }

    private fun useProfilePhoto(path: String) {
        _state.update { it.copy(profile = it.profile.copy(photo = path)) }
        persistPrefs()
    }

    suspend fun listens(): List<PlayRecord> = core.listens()

    fun setReduceMotion(enabled: Boolean) {
        _state.update { it.copy(reduceMotion = enabled) }
        persistPrefs()
    }

    fun updateCoverPaletteFor(track: Track?) {
        if (track == null || track.thumbnail.isBlank()) {
            _state.update { it.copy(currentCoverPalette = null) }
            return
        }
        paletteJob?.cancel()
        paletteJob = viewModelScope.launch {
            val palette = core.extractCoverPalette(track.thumbnail)
            _state.update { it.copy(currentCoverPalette = palette) }
        }
    }

    fun setIpFamily(mode: IpFamilyMode, notify: Boolean = true) {
        viewModelScope.launch {
            core.setIpFamily(mode)
                .onSuccess {
                    _state.update { it.copy(ipFamily = mode) }
                    persistPrefs()
                    if (notify) {
                        val s = currentStrings()
                        val label = when (mode) {
                            IpFamilyMode.AUTO -> s.ipAuto
                            IpFamilyMode.V4 -> s.ipV4
                            IpFamilyMode.V6 -> s.ipV6
                        }
                        postToast(s.ipFamilyUpdated(label))
                    }
                }
                .onFailure {
                    if (notify) {
                        postToast(currentStrings().ipFamilyFailed, tone = ToastTone.ERROR)
                    }
                }
        }
    }

    fun resetYouTubeSession() {
        viewModelScope.launch {
            core.resetYouTubeSession()
            postToast(currentStrings().sessionResetDone)
        }
    }

    fun setIncludeBetaUpdates(enabled: Boolean) {
        _state.update {
            it.copy(
                update = it.update.copy(
                    includeBeta = enabled,
                    dismissedTag = null,
                    error = null,
                ),
            )
        }
        persistPrefs()
        checkForUpdates(userInitiated = true)
    }

    fun checkForUpdates(userInitiated: Boolean) {
        val currentUpdater = updater ?: return
        if (_state.value.update.isChecking || _state.value.update.isDownloading) return
        val includeBeta = _state.value.update.includeBeta
        val s = currentStrings()

        updateJob?.cancel()
        updateJob = viewModelScope.launch {
            _state.update {
                it.copy(
                    update = it.update.copy(
                        isChecking = true,
                        error = null,
                        statusText = if (userInitiated) s.checkingUpdates else it.update.statusText,
                    ),
                )
            }
            currentUpdater.checkForUpdate(installedVersion, includeBeta)
                .onSuccess { found ->
                    _state.update { prev ->
                        val nextStatus = when {
                            found != null -> s.updateAvailable(found.tagName)
                            userInitiated -> s.upToDate(installedVersion)
                            else -> prev.update.statusText
                        }
                        prev.copy(
                            update = prev.update.copy(
                                isChecking = false,
                                availableUpdate = found,
                                dismissedTag = if (userInitiated) null else prev.update.dismissedTag,
                                downloadedApk = if (found?.tagName == prev.update.availableUpdate?.tagName) {
                                    prev.update.downloadedApk
                                } else {
                                    null
                                },
                                statusText = nextStatus,
                                error = null,
                            ),
                        )
                    }
                }
                .onFailure { err ->
                    val message = err.message ?: s.updateCheckFailed
                    _state.update {
                        it.copy(
                            update = it.update.copy(
                                isChecking = false,
                                statusText = if (userInitiated) null else it.update.statusText,
                                error = if (userInitiated) message else null,
                            ),
                        )
                    }
                }
        }
    }

    fun downloadUpdate() {
        val currentUpdater = updater ?: return
        val available = _state.value.update.availableUpdate ?: return
        if (_state.value.update.isDownloading) return
        val s = currentStrings()

        updateJob?.cancel()
        updateJob = viewModelScope.launch {
            _state.update {
                it.copy(
                    update = it.update.copy(
                        isDownloading = true,
                        downloadProgress = 0f,
                        downloadedApk = null,
                        error = null,
                        statusText = s.downloadingProgress(0),
                    ),
                )
            }
            currentUpdater.downloadAndVerify(available) { progress ->
                _state.update {
                    it.copy(update = it.update.copy(downloadProgress = progress))
                }
            }.onSuccess { apkFile ->
                _state.update {
                    it.copy(
                        update = it.update.copy(
                            isDownloading = false,
                            downloadProgress = 1f,
                            downloadedApk = apkFile,
                            statusText = s.readyToInstall(available.tagName),
                        ),
                    )
                }
            }.onFailure { err ->
                _state.update {
                    it.copy(
                        update = it.update.copy(
                            isDownloading = false,
                            downloadProgress = 0f,
                            error = err.message ?: s.updateDownloadFailed,
                        ),
                    )
                }
            }
        }
    }

    fun dismissUpdateDialog() {
        val tag = _state.value.update.availableUpdate?.tagName ?: return
        _state.update { it.copy(update = it.update.copy(dismissedTag = tag)) }
    }

    fun reopenUpdateDialog() {
        _state.update { it.copy(update = it.update.copy(dismissedTag = null)) }
    }

    fun postToast(
        message: String,
        tone: ToastTone = ToastTone.INFO,
        actionLabel: String? = null,
        onAction: (() -> Unit)? = null,
    ) {
        val id = ++lastToastId
        _state.update {
            it.copy(
                toast = ToastEvent(
                    id = id,
                    message = message,
                    tone = tone,
                    actionLabel = actionLabel,
                    onAction = onAction,
                ),
            )
        }
    }

    fun dismissToast() {
        _state.update { it.copy(toast = null) }
    }

    fun postStatusMessage(message: String) {
        postToast(message)
    }

    class Factory(
        private val core: NatkiCoreClient,
        private val updater: AppUpdater? = null,
        private val installedVersion: String = "beta-0.8",
        private val prefsStore: NatkiPrefsStore? = null,
        private val offline: OfflineManager? = null,
        private val importer: LinkImporter? = null,
        private val avatars: AvatarStore? = null,
        private val synced: Flow<LibraryChanges> = emptyFlow(),
    ) : ViewModelProvider.Factory {
        @Suppress("UNCHECKED_CAST")
        override fun <T : ViewModel> create(modelClass: Class<T>): T =
            NatkiViewModel(core, updater, installedVersion, prefsStore, offline, importer, avatars, synced) as T
    }
}
