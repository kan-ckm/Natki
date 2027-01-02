package app.natki.mobile.importer

import app.natki.mobile.core.AccountCalls
import app.natki.mobile.core.AccountList
import app.natki.mobile.core.AccountSongs
import app.natki.mobile.core.BroughtOver
import app.natki.mobile.core.FollowedArtist
import app.natki.mobile.core.LinkedTrack
import app.natki.mobile.core.MatchStep
import app.natki.mobile.core.MusicService
import app.natki.mobile.core.NatkiCoreClient
import app.natki.mobile.core.SongToCheck
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.core.artistKey
import app.natki.mobile.core.attempt
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import app.natki.mobile.i18n.ImportStrings
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

enum class ImportPhase {
    IDLE,
    READING,
    MATCHING,
    DONE,
    /** YouTube kept refusing, or the user stopped it; what was found is saved. */
    STOPPED,
    FAILED,
}

/** Where songs are brought from. */
sealed interface ImportSource {
    data class Link(val url: String) : ImportSource

    /** The lists chosen in an account. Nobody asked for one that is [isQuiet] just now, so it only speaks up when it brought something. */
    data class Account(val service: MusicService, val isQuiet: Boolean = false) : ImportSource

    /** For Android to start the same again after it ended the app. */
    fun written(): String = when (this) {
        is Link -> url
        is Account -> ACCOUNT + service.name
    }

    companion object {
        private const val ACCOUNT = "account:"

        fun read(text: String): ImportSource = MusicService.entries.firstOrNull { text == ACCOUNT + it.name }?.let { Account(it) } ?: Link(text)
    }
}

data class ImportState(
    val phase: ImportPhase = ImportPhase.IDLE,
    val source: ImportSource? = null,
    val key: String? = null,
    /** Where the songs of a link go. */
    val playlistId: String? = null,
    val title: String = "",
    val total: Int = 0,
    val done: Int = 0,
    val found: Int = 0,
    /** Found, but maybe as another version than the one that was asked for. */
    val doubtful: Int = 0,
    val missing: Int = 0,
    val waitingSecs: Long? = null,
    val cutShort: Boolean = false,
    val oneSong: Boolean = false,
    /** Of an account: which of its [lists] is on now, and how much of them is new here. [total] and [done] are of that list. */
    val list: Int = 0,
    val lists: Int = 0,
    val added: Int = 0,
    /** Artists followed because of it. */
    val followed: Int = 0,
    val unread: Int = 0,
    /** The phone froze the app while it was hidden, so nothing moved until it was opened again. */
    val heldBack: Boolean = false,
    /** Goes up every time songs reach the library, so screens know when to read it again. */
    val saves: Int = 0,
) {
    val isRunning: Boolean get() = phase == ImportPhase.READING || phase == ImportPhase.MATCHING
    val account: ImportSource.Account? get() = source as? ImportSource.Account
    /** Nobody asked for it and it changed nothing. */
    val isNotWorthTelling: Boolean get() = account?.isQuiet == true && added == 0 && followed == 0

    fun progressText(text: ImportStrings): String = when {
        phase == ImportPhase.READING || total == 0 -> text.reading
        waitingSecs != null -> text.waiting(waitingSecs)
        else -> text.progress(done, total)
    }

    fun resultText(text: ImportStrings): String = when {
        account != null -> when (phase) {
            ImportPhase.FAILED -> text.accountFailed
            ImportPhase.STOPPED -> text.accountStopped(added)
            else -> listOfNotNull(text.added(added).takeIf { added > 0 }, text.followed(followed).takeIf { followed > 0 }).joinToString(" ").ifEmpty { text.nothingNew }
        }
        phase == ImportPhase.FAILED -> text.failed
        phase == ImportPhase.STOPPED -> text.stopped(found)
        found == 0 -> text.nothingFound
        oneSong -> text.oneSongDone
        else -> text.done(found, total, title)
    }
}

/** Turns links and the lists of an account into playlists. Outlives the screen, a long list takes minutes. */
class LinkImporter(
    private val core: NatkiCoreClient,
    private val scope: CoroutineScope,
    private val accounts: AccountCalls? = null,
    /** Asks the system to leave the app running until this is done. */
    private val keepRunning: (String) -> Unit = {},
) {
    private val _state = MutableStateFlow(ImportState())
    val state: StateFlow<ImportState> = _state.asStateFlow()
    private var job: Job? = null

    fun start(source: ImportSource) {
        if (_state.value.isRunning) return
        _state.value = ImportState(phase = ImportPhase.READING, source = source, saves = _state.value.saves)
        // The next time the app opens does as well for one nobody waits for
        if (_state.value.account?.isQuiet != true) keepRunning(source.written())
        job = scope.launch {
            when (source) {
                is ImportSource.Link -> bringLink(source.url)
                is ImportSource.Account -> if (accounts != null) bringAccount(accounts, source) else end(ImportPhase.FAILED)
            }
        }
    }

    private suspend fun bringLink(url: String) {
        val list = core.openLink(url).getOrElse { return end(ImportPhase.FAILED) }
        _state.update {
            it.copy(
                phase = ImportPhase.MATCHING,
                key = list.key,
                title = list.title,
                total = list.tracks.size,
                cutShort = list.cutShort,
                oneSong = list.oneSong,
            )
        }
        val alike = core.playlists().alike(list.title, list.tracks.map { it.title })?.id
        var complete = false
        try {
            complete = find(list.tracks, listId = { if (list.oneSong) LIKED else _state.value.playlistId }) { songs ->
                if (list.oneSong) {
                    songs.forEach { if (!core.isLiked(it.id)) core.toggleLike(it) }
                } else {
                    val id = core.importedPlaylist(list.key, list.title, alike).id
                    _state.update { it.copy(playlistId = id) }
                    core.addSongsToPlaylist(id, songs)
                }
            }
        } finally {
            end(if (complete) ImportPhase.DONE else ImportPhase.STOPPED)
        }
    }

    private suspend fun bringAccount(calls: AccountCalls, source: ImportSource.Account) {
        val service = source.service
        val account = calls.refreshAccount(service).getOrElse { return end(ImportPhase.FAILED) }
        val haul = Haul(core)
        val here = core.playlists().mapTo(HashSet()) { it.id }
        val chosen = account.lists.filter { it.isChosen }
        // Those that nothing is new in may still be without their picture
        chosen.forEach { list -> if (list.playlistId in here && !list.isNew) bringCover(calls, list, list.playlistId) }
        // Looking for artists is what YouTube tires of first
        val lists = chosen.filter { isWanted(it, here, source.isQuiet) }.sortedBy { it.isArtists }
        _state.update { it.copy(phase = ImportPhase.MATCHING, lists = lists.size) }
        var complete = false
        try {
            complete = lists.withIndex().all { (at, list) ->
                _state.update { it.copy(key = list.id, title = list.title, list = at + 1, total = 0, done = 0) }
                if (list.isArtists) bringArtists(calls, service, haul) else bringList(calls, service, list, haul)
            }
        } finally {
            withContext(NonCancellable) { calls.importEnded(service, haul.brought()) }
            val nothingOpened = lists.isNotEmpty() && _state.value.unread == lists.size
            end(if (nothingOpened) ImportPhase.FAILED else if (complete) ImportPhase.DONE else ImportPhase.STOPPED)
        }
    }

    /** One that was thrown away here only comes back when it is asked for. */
    private fun isWanted(list: AccountList, here: Set<String>, isQuiet: Boolean): Boolean = when {
        // Opening the app is for new songs, and looking up every artist again each time would be a lot to ask
        list.isArtists -> !isQuiet
        list.playlistId == null -> true
        list.playlistId in here -> list.isNew
        else -> !isQuiet
    }

    /** False when there is no use in going on with the next one. */
    private suspend fun bringList(calls: AccountCalls, service: MusicService, list: AccountList, haul: Haul): Boolean {
        val songs = calls.accountSongs(service, list.id).getOrElse {
            _state.update { it.copy(unread = it.unread + 1) }
            return !calls.account(service).hasExpired
        }
        val save: suspend (List<Track>) -> Unit = { some ->
            val added = haul.put(list, some)
            _state.update { it.copy(added = it.added + added) }
        }
        haul.expect(list, if (songs is AccountSongs.ToFind) songs.tracks.map { it.title } else (songs as AccountSongs.Found).songs.map { it.title })
        when (songs) {
            is AccountSongs.ToFind -> {
                _state.update { it.copy(total = songs.tracks.size) }
                if (!find(songs.tracks, listId = { if (list.isLiked) LIKED else haul.playlistOf(list) }, save)) return false
            }
            is AccountSongs.Found -> {
                save(songs.songs)
                _state.update { it.copy(total = songs.songs.size, done = songs.songs.size, found = it.found + songs.songs.size, saves = it.saves + 1) }
            }
        }
        haul.playlistOf(list)?.let {
            calls.listBrought(service, list.id, it)
            bringCover(calls, list, it)
        }
        return true
    }

    private suspend fun bringCover(calls: AccountCalls, list: AccountList, playlistId: String?) {
        if (playlistId != null && calls.bringCover(list, playlistId)) _state.update { it.copy(saves = it.saves + 1) }
    }

    /** False when YouTube wants to be left alone. */
    private suspend fun bringArtists(calls: AccountCalls, service: MusicService, haul: Haul): Boolean {
        val artists = calls.accountArtists(service).getOrElse {
            _state.update { it.copy(unread = it.unread + 1) }
            return !calls.account(service).hasExpired
        }
        val before = calls.followed()
        val ids = before.mapTo(HashSet()) { it.id }
        val names = before.mapTo(HashSet()) { artistKey(it.name) }
        _state.update { it.copy(total = artists.size) }
        var step = 0
        artists.forEach { artist ->
            val found = when {
                artist.id != null -> artist
                artistKey(artist.name) in names -> null
                else -> calls.findArtist(artist, step++).getOrElse { return false }
            }
            val id = found?.id
            if (id != null && ids.add(id)) {
                calls.follow(FollowedArtist(id, found.name, found.photo))
                haul.followed += id
                _state.update { it.copy(followed = it.followed + 1) }
            }
            _state.update { it.copy(done = it.done + 1) }
        }
        return true
    }

    /**
     * Looks for the songs one after another and hands them to [save] a few at a time, the last ones also when it is stopped.
     * What isn't sure is noted for the playlist [listId] tells of once there is one. False when it didn't get to all of them.
     */
    private suspend fun find(tracks: List<LinkedTrack>, listId: () -> String?, save: suspend (List<Track>) -> Unit): Boolean {
        val unsaved = mutableListOf<Track>()
        val unsure = mutableListOf<SongToCheck>()
        var asked = 0
        val flush: suspend () -> Unit = {
            if (unsaved.isNotEmpty()) {
                save(unsaved.toList())
                unsaved.clear()
                _state.update { it.copy(saves = it.saves + 1) }
            }
        }
        var complete = false
        try {
            attempt {
                core.findLinkedSongs(tracks).collect { step ->
                    apply(step)
                    when (step) {
                        is MatchStep.Found -> {
                            val wanted = tracks[asked++]
                            if (!step.sure) unsure += SongToCheck(wanted, step.song)
                            unsaved += step.song
                            if (unsaved.size >= SAVE_EVERY) flush()
                        }
                        is MatchStep.Missing -> {
                            asked++
                            unsure += SongToCheck(step.track)
                        }
                        is MatchStep.Finished -> complete = step.complete
                        is MatchStep.Waiting -> Unit
                    }
                }
            }.onFailure { NatkiLog.warn(LogCategory.CORE, "Import stopped", throwable = it) }
        } finally {
            withContext(NonCancellable) {
                attempt {
                    flush()
                    listId()?.let { core.noteUnsure(it, tracks.take(asked), unsure) }
                }.onFailure { NatkiLog.error(LogCategory.CORE, "Imported songs could not be saved", throwable = it) }
            }
        }
        return complete
    }

    private fun end(phase: ImportPhase) {
        _state.update { it.copy(phase = phase, waitingSecs = null) }
        val end = _state.value
        NatkiLog.info(
            LogCategory.CORE,
            "Import ${end.phase}",
            "lists=${end.lists}, unread=${end.unread}, total=${end.total}, found=${end.found}, added=${end.added}, followed=${end.followed}, doubtful=${end.doubtful}, missing=${end.missing}",
        )
    }

    private fun apply(step: MatchStep) = _state.update { s ->
        when (step) {
            is MatchStep.Found -> s.copy(
                done = s.done + 1,
                found = s.found + 1,
                waitingSecs = null,
                doubtful = if (step.sure) s.doubtful else s.doubtful + 1,
            )
            is MatchStep.Missing -> s.copy(done = s.done + 1, waitingSecs = null, missing = s.missing + 1)
            is MatchStep.Waiting -> s.copy(waitingSecs = step.secs)
            is MatchStep.Finished -> s
        }
    }

    fun heldBack() = _state.update { if (it.isRunning) it.copy(heldBack = true) else it }

    /** What was found so far stays; the same link goes on from there next time. */
    fun stop() {
        job?.cancel()
    }

    fun clear() {
        if (!_state.value.isRunning) _state.value = ImportState(saves = _state.value.saves)
    }

    private companion object {
        const val SAVE_EVERY = 10

        /** Where a list goes that isn't a playlist here. */
        const val LIKED = ""
    }
}

/** Takes what an import brought out of the library again. Playlists that were there before only lose the new songs. */
suspend fun NatkiCoreClient.takeOut(brought: BroughtOver) {
    unlikeSongs(brought.liked)
    brought.created.forEach { deletePlaylist(it) }
    brought.added.forEach { (playlist, songs) -> songs.forEach { removeSongFromPlaylist(playlist, it) } }
}

/** The playlist that already is what [name] with these songs would become: called the same, and most of the smaller one is in the other. */
internal fun List<UserPlaylist>.alike(name: String, titles: List<String>): UserPlaylist? {
    val wanted = titles.mapTo(HashSet(), ::titleKey)
    return firstOrNull { playlist ->
        if (playlist.saved != null || !playlist.name.trim().equals(name.trim(), ignoreCase = true)) return@firstOrNull false
        val here = playlist.songs.mapTo(HashSet()) { titleKey(it.title) }
        here.count { it in wanted } * 2 > minOf(here.size, wanted.size)
    }
}

/** Services write what comes after the title each in their own way, as in "Song (feat. Someone)" and "Song - Remastered". */
private fun titleKey(title: String): String {
    val whole = title.lowercase()
    val short = whole.substringBefore(" (").substringBefore(" [").substringBefore(" - ")
    return short.filter { it.isLetterOrDigit() }.ifEmpty { whole }
}

/** Puts an account's songs into the library and remembers what was not there before, so that it can be taken out again. */
private class Haul(private val core: NatkiCoreClient) {
    private val liked = mutableListOf<String>()
    private val created = mutableListOf<String>()
    private val added = linkedMapOf<String, List<String>>()
    val followed = mutableListOf<String>()
    private val playlists = HashMap<String, String>()
    private val alike = HashMap<String, String>()
    private val inThem = HashMap<String, MutableSet<String>>()
    /** Liked songs keep the order they have there, the newest on top. */
    private var nextLikeAtMs = System.currentTimeMillis()

    fun brought() = BroughtOver(liked.toList(), created.toList(), added.toMap(), followed.toList())

    fun playlistOf(list: AccountList): String? = playlists[list.id]

    /** All the songs of a list, before the first of them is put in. */
    suspend fun expect(list: AccountList, titles: List<String>) {
        if (list.isLiked) return
        core.playlists().alike(list.title, titles)?.let { alike[list.id] = it.id }
    }

    /** Returns how many of them are new here. */
    suspend fun put(list: AccountList, songs: List<Track>): Int {
        if (songs.isEmpty()) return 0
        if (list.isLiked) {
            val fresh = core.likeSongs(songs, nextLikeAtMs)
            nextLikeAtMs -= songs.size
            liked += fresh
            return fresh.size
        }
        val id = playlists[list.id] ?: open(list)
        val before = inThem.getValue(id)
        val fresh = songs.map { it.id }.filter { before.add(it) }
        val count = core.addSongsToPlaylist(id, songs)
        if (id !in created && fresh.isNotEmpty()) added[id] = added[id].orEmpty() + fresh
        return count
    }

    private suspend fun open(list: AccountList): String {
        val before = core.playlists().associateBy { it.id }
        // Where it was brought to before, maybe on the computer
        val playlist = before[list.playlistId] ?: core.importedPlaylist(list.key, list.title, alike[list.id])
        if (playlist.id !in before) created += playlist.id
        playlists[list.id] = playlist.id
        inThem[playlist.id] = playlist.songs.mapTo(HashSet()) { it.id }
        return playlist.id
    }
}
