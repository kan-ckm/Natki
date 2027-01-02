package app.natki.mobile.core.link

import app.natki.mobile.core.MusicService
import app.natki.mobile.core.Track
import app.natki.mobile.core.attempt
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Who is listening, as the computer is told. The [photo] is in base64, empty without one. */
class Listener(val name: String = "", val photo: String = "")

data class SyncMemory(val syncedAtMs: Long = 0L, val undoUntilMs: Long = 0L)

interface SyncCalls {
    /** Throws [HeldBack] when much would go and [removals] says to ask. */
    suspend fun sync(computer: Computer, seen: LibrarySnapshot, listener: Listener, removals: Removals): LibraryChanges

    /** The computer goes back first, what comes back is for this phone to do the same. */
    suspend fun undoFirstSync(computer: Computer, seen: LibrarySnapshot, listener: Listener): LibraryChanges

    /** Pictures that are others than the ones told by their tags in [have]. */
    suspend fun covers(computer: Computer, have: Map<String, String>): CoverNews

    /** What the two know of accounts at other services. [playlists] are all there are here, and a sign-in only goes along when both sides share them. */
    suspend fun accounts(computer: Computer, playlists: List<String>, sharesSignIns: Boolean): AccountsNews

    fun read(memory: String, partnerId: String): SyncMemory
}

/** [isAllowed]: the computer lets sign-ins go both ways. This phone is [signedIn] to those now because the computer is. */
data class AccountsNews(val isAllowed: Boolean = false, val signedIn: List<MusicService> = emptyList())

enum class AccountSharing { UNKNOWN, ALLOWED, WAITING, TOO_OLD }

/** What the last sync added here: songs that are liked now, and the ids of playlists. */
data class Brought(val likes: List<Track> = emptyList(), val playlists: List<String> = emptyList()) {
    val isEmpty: Boolean get() = likes.isEmpty() && playlists.isEmpty()
}

data class SyncState(
    /** Whether the two below are known yet. */
    val isRead: Boolean = false,
    val isRunning: Boolean = false,
    /** Nobody asked for this one, so it only speaks up when it has something to say. */
    val isQuiet: Boolean = false,
    val memory: SyncMemory = SyncMemory(),
    val brought: Brought? = null,
    val problem: LinkProblem? = null,
    /** What it would take away, until somebody says what to do about it. */
    val hold: Hold? = null,
    /** What the computer says to sharing sign-ins with it. */
    val accounts: AccountSharing = AccountSharing.UNKNOWN,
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
    private val sharesAccounts: suspend () -> Boolean = { false },
) {
    private val _state = MutableStateFlow(SyncState())
    val state: StateFlow<SyncState> = _state.asStateFlow()

    /** Whatever was changed in the library, for the screens that show it. */
    private val _changes = MutableSharedFlow<LibraryChanges>(extraBufferCapacity = 16)
    val changes: SharedFlow<LibraryChanges> = _changes.asSharedFlow()

    private var job: Deferred<Boolean>? = null

    init {
        scope.launch {
            link.state.filter { it.isRead }.map { it.computer?.id }.distinctUntilChanged().collect { id ->
                job?.cancelAndJoin()
                val memory = withContext(disk) {
                    // Paired again later, the two libraries meet like strangers
                    if (id == null) store.forget()
                    id?.let { recall(it) }
                }
                _state.value = SyncState(isRead = true, memory = memory ?: SyncMemory())
            }
        }
    }

    fun opened(playlistId: String) = _state.update { if (playlistId in it.unopened) it.copy(unopened = it.unopened - playlistId) else it }

    fun sync() {
        start(Removals.ASK, isQuiet = false)
    }

    /** Without anyone having asked for it. False when it may work later. */
    suspend fun syncQuietly(): Boolean {
        if (!state.first { it.isRead }.isShared) return true
        // One that is on already may not know of what this is for
        job?.join()
        return start(Removals.ASK, isQuiet = true).await()
    }

    /** What to do about the [Hold]. Without an answer the next sync asks again. */
    fun answer(removals: Removals) {
        _state.update { it.copy(hold = null) }
        if (removals != Removals.ASK) start(removals, isQuiet = false)
    }

    fun undo() {
        run("undo", isQuiet = false, calls::undoFirstSync) { _state.update { it.copy(unopened = emptySet()) } }
    }

    private fun start(removals: Removals, isQuiet: Boolean): Deferred<Boolean> {
        val isFirst = !state.value.isShared
        return run("sync", isQuiet, { computer, seen, me -> calls.sync(computer, seen, me, removals) }) { brought ->
            // The library is right without these, so they can only be late
            if (removals == Removals.KEEP) attempt { exchange { computer, seen, me -> calls.sync(computer, seen, me, Removals.ASK) } }
            attempt { shareAccounts() }.onFailure { why ->
                // One from before accounts could be shared
                if ((why as? LinkFailure)?.problem == LinkProblem.TOO_OLD) _state.update { it.copy(accounts = AccountSharing.TOO_OLD) }
                else NatkiLog.warn(LogCategory.APP, "Sharing accounts", throwable = why)
            }
            attempt { fetchCovers() }.onFailure { NatkiLog.warn(LogCategory.APP, "Playlist covers", throwable = it) }
            _state.update {
                it.copy(
                    brought = if (isQuiet && brought.isEmpty) it.brought else brought,
                    unopened = if (isFirst) emptySet() else it.unopened + brought.playlists,
                )
            }
        }
    }

    @Synchronized
    private fun run(
        what: String,
        isQuiet: Boolean,
        ask: suspend (Computer, LibrarySnapshot, Listener) -> LibraryChanges,
        finish: suspend (Brought) -> Unit,
    ): Deferred<Boolean> {
        job?.takeIf { it.isActive }?.let { return it }
        _state.update { it.copy(isRunning = true, isQuiet = isQuiet, problem = null, brought = it.brought.takeIf { isQuiet }) }
        return scope.async {
            attempt { exchange(ask) }
                .onSuccess { brought ->
                    NatkiLog.info(LogCategory.APP, "Library $what done", "likes=${brought.likes.size}, playlists=${brought.playlists.size}")
                    finish(brought)
                    // Whatever there was to ask about has gone by now
                    _state.update { it.copy(isRunning = false, hold = null) }
                }
                .onFailure { why -> _state.update { failed(it, what, why) } }
                .isSuccess || state.value.hold != null
        }.also { job = it }
    }

    private fun failed(now: SyncState, what: String, why: Throwable): SyncState {
        if (why is HeldBack) {
            NatkiLog.info(LogCategory.APP, "Library $what waits for an answer", "${why.hold}")
            return now.copy(isRunning = false, hold = why.hold)
        }
        val problem = (why as? LinkFailure)?.problem ?: LinkProblem.REFUSED
        NatkiLog.warn(LogCategory.APP, "Library $what: ${problem.name}", throwable = why.takeIf { it !is LinkFailure })
        return now.copy(isRunning = false, problem = problem.takeIf { !now.isQuiet })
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

    /** After the library, so that both have the playlists this is about. */
    private suspend fun shareAccounts() {
        val computer = link.state.value.computer ?: return
        val news = calls.accounts(computer, withContext(disk) { store.coverTags() }.keys.toList(), sharesAccounts())
        _state.update { it.copy(accounts = if (news.isAllowed) AccountSharing.ALLOWED else AccountSharing.WAITING) }
        if (news.signedIn.isEmpty()) return
        NatkiLog.info(LogCategory.APP, "Signed in by the computer", news.signedIn.joinToString { it.label })
        _changes.emit(LibraryChanges(signedIn = news.signedIn))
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
