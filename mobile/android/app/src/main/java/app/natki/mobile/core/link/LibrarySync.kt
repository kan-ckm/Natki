package app.natki.mobile.core.link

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

    fun read(memory: String, partnerId: String): SyncMemory
}

/** What the last sync added here, for a line that says so. */
data class Brought(val likes: Int = 0, val playlists: Int = 0)

data class SyncState(
    val isRunning: Boolean = false,
    val memory: SyncMemory = SyncMemory(),
    val brought: Brought? = null,
    val problem: LinkProblem? = null,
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

    fun sync() = run("sync") { computer, seen, me -> calls.sync(computer, seen, me) }

    fun undo() = run("undo") { computer, seen, me -> calls.undoFirstSync(computer, seen, me) }

    private fun run(what: String, ask: suspend (Computer, LibrarySnapshot, Listener) -> LibraryChanges) {
        if (job?.isActive == true) return
        _state.update { it.copy(isRunning = true, problem = null, brought = null) }
        job = scope.launch {
            attempt { exchange(ask) }
                .onSuccess { brought ->
                    NatkiLog.info(LogCategory.APP, "Library $what done", "likes=${brought.likes}, playlists=${brought.playlists}")
                    _state.update { it.copy(isRunning = false, brought = brought.takeIf { what == "sync" }) }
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
                likes = brought.likes + changes.likes.count { it.atMs != null && it.track.id !in liked },
                playlists = brought.playlists + changes.lists.count { it.id !in here },
            )
            _state.update { it.copy(memory = memory) }
            _changes.emit(changes)
            if (!changes.again) return brought
        }
        throw LinkFailure(LinkProblem.REFUSED)
    }

    private fun recall(partnerId: String): SyncMemory = store.memory(partnerId)?.let { calls.read(it, partnerId) } ?: SyncMemory()

    private companion object {
        const val MAX_ROUNDS = 5
    }
}
