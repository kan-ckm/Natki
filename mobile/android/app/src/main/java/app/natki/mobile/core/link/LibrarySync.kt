package app.natki.mobile.core.link

import app.natki.mobile.core.Track
import app.natki.mobile.core.attempt
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Who is listening, as the computer is told. The [photo] is in base64, empty without one. */
class Listener(val name: String = "", val photo: String = "")

data class SyncMemory(val syncedAtMs: Long = 0L, val undoUntilMs: Long = 0L)

interface SyncCalls {
    suspend fun sync(computer: Computer, seen: LibrarySnapshot, listener: Listener): LibraryChanges

    /** The computer goes back first, what comes back is for this phone to do the same. */
    suspend fun undoFirstSync(computer: Computer, seen: LibrarySnapshot, listener: Listener): LibraryChanges

    /** Pictures that are others than the ones told by their tags in [have]. */
    suspend fun covers(computer: Computer, have: Map<String, String>): CoverNews

    fun read(memory: String, partnerId: String): SyncMemory
}

/** What the last sync added here: songs that are liked now, and the ids of playlists. */
data class Brought(val likes: List<Track> = emptyList(), val playlists: List<String> = emptyList()) {
    val isEmpty: Boolean get() = likes.isEmpty() && playlists.isEmpty()
}

data class SyncState(
    val isRunning: Boolean = false,
    val memory: SyncMemory = SyncMemory(),
    val brought: Brought? = null,
    val problem: LinkProblem? = null,
    /** Playlists from the computer that weren't opened yet. Not those of the first sync, when everything is new. */
    val unopened: Set<String> = emptySet(),
) {
    /** A playlist that is deleted here is on the computer too. */
    val isShared: Boolean get() = memory.syncedAtMs > 0
}

/** One library on this phone and its computer. One for the whole app, like [ComputerLink]. */
class LibrarySync(
    private val link: ComputerLink,
    private val calls: SyncCalls,
    private val store: SyncStore,
    private val listener: suspend () -> Listener,
    private val scope: CoroutineScope,
    private val disk: CoroutineDispatcher = Dispatchers.IO,
) {
    private val _state = MutableStateFlow(SyncState())
    val state: StateFlow<SyncState> = _state.asStateFlow()

    /** Whatever was changed in the library, for the screens that show it. */
    private val _changes = MutableSharedFlow<LibraryChanges>(extraBufferCapacity = 16)
    val changes: SharedFlow<LibraryChanges> = _changes.asSharedFlow()

    private var job: Job? = null

    init {
        scope.launch {
            link.state.filter { it.isRead }.map { it.computer?.id }.distinctUntilChanged().collect { id ->
                job?.cancelAndJoin()
                val memory = withContext(disk) {
                    // Paired again later, the two libraries meet like strangers
                    if (id == null) store.forget()
                    id?.let { recall(it) }
                }
                _state.value = SyncState(memory = memory ?: SyncMemory())
            }
        }
    }

    fun opened(playlistId: String) = _state.update { if (playlistId in it.unopened) it.copy(unopened = it.unopened - playlistId) else it }

    fun sync() {
        val isFirst = !state.value.isShared
        run("sync", calls::sync) { brought ->
            // The library is right without them, so they can only be late
            attempt { fetchCovers() }.onFailure { NatkiLog.warn(LogCategory.APP, "Playlist covers", throwable = it) }
            _state.update { it.copy(brought = brought, unopened = if (isFirst) emptySet() else it.unopened + brought.playlists) }
        }
    }

    fun undo() = run("undo", calls::undoFirstSync) { _state.update { it.copy(unopened = emptySet()) } }

    private fun run(what: String, ask: suspend (Computer, LibrarySnapshot, Listener) -> LibraryChanges, finish: suspend (Brought) -> Unit) {
        if (job?.isActive == true) return
        _state.update { it.copy(isRunning = true, problem = null, brought = null) }
        job = scope.launch {
            attempt { exchange(ask) }
                .onSuccess { brought ->
                    NatkiLog.info(LogCategory.APP, "Library $what done", "likes=${brought.likes.size}, playlists=${brought.playlists.size}")
                    finish(brought)
                    _state.update { it.copy(isRunning = false) }
                }
                .onFailure { why ->
                    val problem = (why as? LinkFailure)?.problem ?: LinkProblem.REFUSED
                    NatkiLog.warn(LogCategory.APP, "Library $what: ${problem.name}", throwable = why.takeIf { it !is LinkFailure })
                    _state.update { it.copy(isRunning = false, problem = problem) }
                }
        }
    }

    private suspend fun exchange(ask: suspend (Computer, LibrarySnapshot, Listener) -> LibraryChanges): Brought {
        val computer = link.reached()
        val me = listener()
        var brought = Brought()
        repeat(MAX_ROUNDS) {
            val seen = withContext(disk) { store.snapshot(computer.id) }
            val changes = ask(computer, seen, me)
            val memory = withContext(disk) { if (store.apply(seen, changes)) recall(computer.id) else null }
            // Someone went on liking songs meanwhile, which the answer doesn't know of
            if (memory == null) return@repeat
            val here = seen.library.lists.mapTo(HashSet()) { changes.renamed[it.id] ?: it.id }
            val liked = seen.library.likes.mapTo(HashSet()) { it.track.id }
            brought = Brought(
                // One that both had may only take over the other's time
                likes = brought.likes + changes.likes.filter { it.atMs != null && it.track.id !in liked }.map { it.track },
                playlists = brought.playlists + changes.lists.map { it.id }.filter { it !in here },
            )
            _state.update { it.copy(memory = memory) }
            _changes.emit(changes)
            if (!changes.again) return brought
        }
        throw LinkFailure(LinkProblem.REFUSED)
    }

    private suspend fun fetchCovers() {
        val computer = link.state.value.computer ?: return
        repeat(MAX_COVER_CALLS) {
            val news = calls.covers(computer, withContext(disk) { store.coverTags() })
            withContext(disk) { store.putCovers(news.covers) }
            if (news.covers.isNotEmpty()) _changes.emit(LibraryChanges())
            if (!news.more) return
        }
    }

    private fun recall(partnerId: String): SyncMemory = store.memory(partnerId)?.let { calls.read(it, partnerId) } ?: SyncMemory()

    private companion object {
        const val MAX_ROUNDS = 5
        const val MAX_COVER_CALLS = 40
    }
}
