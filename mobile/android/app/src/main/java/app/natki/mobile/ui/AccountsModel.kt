package app.natki.mobile.ui

import app.natki.mobile.core.AccountCalls
import app.natki.mobile.core.AccountList
import app.natki.mobile.core.AccountSong
import app.natki.mobile.core.MusicAccount
import app.natki.mobile.core.MusicService
import app.natki.mobile.core.NatkiCoreClient
import app.natki.mobile.core.SignInSession
import app.natki.mobile.core.SongToCheck
import app.natki.mobile.core.Track
import app.natki.mobile.importer.ImportSource
import app.natki.mobile.importer.LinkImporter
import app.natki.mobile.importer.takeOut
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class AccountsUi(
    val all: Map<MusicService, MusicAccount> = emptyMap(),
    /** Every way to bring music, to choose one of. */
    val areSourcesOpen: Boolean = false,
    /** Whose page is open. */
    val open: MusicService? = null,
    /** The service's own page is on screen. */
    val signingIn: SignInSession? = null,
    /** That page is done, and the service is asked who it was. */
    val isChecking: Boolean = false,
    val signInFailed: Boolean = false,
    val isReading: Boolean = false,
    val readFailed: Boolean = false,
    /** The lists picked on the open page, which only count once they are imported. */
    val chosen: Set<String> = emptySet(),
    /** Said on the page until something else is imported or it is closed. */
    val wasUndone: Boolean = false,
    /** The list whose songs are open to choose from, and nothing in [songs] until they are there. */
    val openList: AccountList? = null,
    val songs: List<AccountSong>? = null,
    val songsFailed: Boolean = false,
    /** Of the open list, as it is on screen. */
    val leftOut: Set<String> = emptySet(),
    /** What imports weren't sure of. */
    val toCheck: List<SongToCheck> = emptyList(),
    val isCheckOpen: Boolean = false,
) {
    fun account(service: MusicService): MusicAccount = all[service] ?: MusicAccount(service)
}

/** Accounts at other services: signing in, what is in them, and bringing some of it here. */
class AccountsModel(
    private val core: NatkiCoreClient,
    private val calls: AccountCalls?,
    private val importer: LinkImporter?,
    private val work: CoroutineScope,
    private val libraryChanged: () -> Unit,
) {
    private val _state = MutableStateFlow(AccountsUi())
    val state: StateFlow<AccountsUi> = _state.asStateFlow()
    private var reading: Job? = null
    private var readingSongs: Job? = null

    init {
        look()
        // What was brought and when, once one has ended
        if (importer != null) {
            work.launch {
                importer.state.map { it.isRunning }.distinctUntilChanged().collect { isRunning ->
                    if (isRunning) return@collect
                    importer.state.value.account?.let { ended -> calls?.account(ended.service)?.let(::show) }
                    lookWhatToCheck()
                }
            }
        } else {
            work.launch { lookWhatToCheck() }
        }
    }

    /** Who is signed in now, for when that was done elsewhere. */
    fun look() {
        val calls = calls ?: return
        work.launch { MusicService.entries.forEach { show(calls.account(it)) } }
    }

    private fun show(account: MusicAccount) = _state.update { it.copy(all = it.all + (account.service to account)) }

    fun isShowing(service: MusicService): Boolean = _state.value.open == service

    private suspend fun lookWhatToCheck() {
        val left = core.songsToCheck()
        _state.update { it.copy(toCheck = left, isCheckOpen = it.isCheckOpen && left.isNotEmpty()) }
    }

    fun openCheck() {
        work.launch {
            lookWhatToCheck()
            _state.update { it.copy(isCheckOpen = it.toCheck.isNotEmpty(), areSourcesOpen = false) }
        }
    }

    fun closeCheck() = _state.update { it.copy(isCheckOpen = false) }

    /** Null when there is no answer. */
    suspend fun candidates(check: SongToCheck): List<Track>? = core.candidates(check.wanted).getOrNull()

    fun chooseMatch(check: SongToCheck, song: Track) {
        // Gone from the page at once, writing it down takes a moment
        _state.update { now -> now.copy(toCheck = now.toCheck.filter { it.key != check.key }) }
        work.launch {
            core.chooseMatch(check, song)
            lookWhatToCheck()
            libraryChanged()
        }
    }

    fun forgetWhatToCheck() {
        work.launch {
            core.forgetSongsToCheck()
            lookWhatToCheck()
        }
    }

    fun openSources() = _state.update { it.copy(areSourcesOpen = true) }

    fun closeSources() = _state.update { it.copy(areSourcesOpen = false) }

    /** Its page, or signing in when there is nothing to show on it yet. */
    fun open(service: MusicService) {
        val account = _state.value.account(service)
        if (!account.isConnected) return signIn(service)
        _state.update { it.copy(open = service, areSourcesOpen = false, signInFailed = false, chosen = account.chosen()) }
        read(service, isFirst = false)
    }

    fun close() {
        reading?.cancel()
        closeList()
        _state.update { it.copy(open = null, isReading = false, readFailed = false, wasUndone = false) }
    }

    fun signIn(service: MusicService) {
        val session = calls?.beginSignIn(service) ?: return
        _state.update { it.copy(signingIn = session, areSourcesOpen = false) }
    }

    fun stopSignIn() = _state.update { it.copy(signingIn = null) }

    /** The page has given a session away and is closed. */
    fun signedIn(session: SignInSession) {
        val calls = calls ?: return
        val service = session.service
        _state.update { it.copy(signingIn = null, open = service, isChecking = true, signInFailed = false, readFailed = false) }
        work.launch {
            val account = calls.signIn(session)
            show(account.getOrNull() ?: calls.account(service))
            _state.update { it.copy(isChecking = false, signInFailed = account.isFailure) }
            if (account.isSuccess) read(service, isFirst = true)
        }
    }

    fun readAgain() {
        _state.value.open?.let { read(it, isFirst = false) }
    }

    /** What was picked stays picked, and after signing in it starts with what was picked the last time. */
    private fun read(service: MusicService, isFirst: Boolean) {
        val calls = calls ?: return
        reading?.cancel()
        _state.update { it.copy(isReading = true, readFailed = false) }
        reading = work.launch {
            val before = _state.value.account(service)
            val account = calls.refreshAccount(service)
            show(account.getOrNull() ?: calls.account(service))
            _state.update { now ->
                val known = before.lists.mapTo(HashSet()) { it.id }
                val fresh = account.getOrNull()?.lists.orEmpty().filter { it.isChosen && (isFirst || it.id !in known) }.map { it.id }
                now.copy(isReading = false, readFailed = account.isFailure, chosen = if (isFirst) fresh.toSet() else now.chosen + fresh)
            }
        }
    }

    fun choose(list: String) = _state.update { it.copy(chosen = if (list in it.chosen) it.chosen - list else it.chosen + list) }

    fun chooseAll(isOn: Boolean) = _state.update { now ->
        now.copy(chosen = if (isOn) now.open?.let { now.account(it).lists.mapTo(HashSet()) { list -> list.id } }.orEmpty() else emptySet())
    }

    fun openList(list: AccountList) {
        _state.update { it.copy(openList = list, songs = null, leftOut = emptySet()) }
        readSongs()
    }

    fun readSongs() {
        val now = _state.value
        val (calls, service, list) = Triple(calls ?: return, now.open ?: return, now.openList ?: return)
        readingSongs?.cancel()
        _state.update { it.copy(songsFailed = false) }
        readingSongs = work.launch {
            val songs = calls.listSongs(service, list.id)
            _state.update { it.copy(songs = songs.getOrNull(), songsFailed = songs.isFailure, leftOut = songs.getOrDefault(emptyList()).filter { song -> song.isLeftOut }.mapTo(HashSet()) { song -> song.id }) }
        }
    }

    fun chooseSong(id: String) = _state.update { it.copy(leftOut = if (id in it.leftOut) it.leftOut - id else it.leftOut + id) }

    fun chooseAllSongs(isOn: Boolean) = _state.update { it.copy(leftOut = if (isOn) emptySet() else it.songs.orEmpty().mapTo(HashSet()) { song -> song.id }) }

    /** What was chosen counts from here on. */
    fun closeList() {
        readingSongs?.cancel()
        val now = _state.value
        _state.update { it.copy(openList = null, songs = null, songsFailed = false) }
        val (calls, service, list) = Triple(calls ?: return, now.open ?: return, now.openList ?: return)
        val before = now.songs.orEmpty().filter { it.isLeftOut }.mapTo(HashSet()) { it.id }
        if (before == now.leftOut) return
        work.launch {
            calls.leaveOut(service, list.id, out = now.leftOut - before, back = before - now.leftOut)
            show(calls.account(service))
        }
    }

    fun bring() {
        val (calls, importer) = (calls ?: return) to (importer ?: return)
        val service = _state.value.open ?: return
        if (_state.value.chosen.isEmpty() || importer.state.value.isRunning) return
        _state.update { it.copy(wasUndone = false) }
        work.launch {
            calls.chooseLists(service, _state.value.chosen)
            importer.start(ImportSource.Account(service))
        }
    }

    fun stop() {
        importer?.stop()
    }

    fun setAutoImport(isOn: Boolean) {
        val (service, calls) = (_state.value.open ?: return) to (calls ?: return)
        // Shown at once, writing it down takes a moment
        show(_state.value.account(service).copy(autoImport = isOn))
        work.launch {
            // It follows what is picked now, not what was the last time
            if (isOn) calls.chooseLists(service, _state.value.chosen)
            calls.setAutoImport(service, isOn)
        }
    }

    fun undo() {
        val (service, calls) = (_state.value.open ?: return) to (calls ?: return)
        work.launch {
            val brought = calls.takeBack(service) ?: return@launch
            core.takeOut(brought)
            calls.unfollow(brought.followed)
            show(calls.account(service))
            importer?.clear()
            libraryChanged()
            lookWhatToCheck()
            _state.update { it.copy(wasUndone = true) }
        }
    }

    fun signOut() {
        val (service, calls) = (_state.value.open ?: return) to (calls ?: return)
        if (importer?.state?.value?.account?.service == service) importer.stop()
        close()
        work.launch {
            calls.signOut(service)
            show(calls.account(service))
        }
    }
}

private fun MusicAccount.chosen(): Set<String> = lists.filter { it.isChosen }.mapTo(HashSet()) { it.id }
