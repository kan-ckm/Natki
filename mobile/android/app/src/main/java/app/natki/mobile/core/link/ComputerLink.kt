package app.natki.mobile.core.link

import app.natki.mobile.core.attempt
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** The computer this phone is paired with. */
data class Computer(val id: String, val name: String, val kind: String, val host: String, val port: Int, val key: String) {
    /** Without the key: whatever is printed can end up in a log. */
    override fun toString() = "Computer($name)"
}

/** A computer that shows a code. */
data class Door(val id: String, val name: String, val kind: String, val host: String, val port: Int)

/** One that was heard on the Wi‑Fi, and every address it gave. Only some of them may lead to it from here. */
data class Nearby(val id: String, val name: String, val addresses: List<String>)

/** What a computer's QR code says: who it is, the code it shows, and every address it may be reached at. */
data class Invite(val id: String, val code: String, val addresses: List<String>) {
    override fun toString() = "Invite"
}

/** What happens while this phone shows a code. */
sealed interface CodeNews {
    class Shown(val code: String, val port: Int) : CodeNews
    class Paired(val computer: Computer) : CodeNews
}

/** This phone's own code, and where a computer that doesn't hear it can call. */
data class ShownCode(val digits: String, val address: String?)

enum class LinkProblem { AWAY, BLOCKED, BAD_ADDRESS, NOT_AN_INVITE, WRONG_CODE, NOT_PAIRING, FULL, TOO_OLD, NOT_PAIRED, OFF, REFUSED }

class LinkFailure(val problem: LinkProblem) : Exception(problem.name)

/** What can be asked of a computer. Everything that goes wrong is a [LinkFailure]. */
interface LinkCalls {
    suspend fun knock(address: String): Door
    suspend fun pair(door: Door, code: String): Computer
    suspend fun hello(computer: Computer): String
    suspend fun unlink(computer: Computer)

    /** Null for a code that is about something else. */
    fun readInvite(text: String): Invite?

    /** Computers can call this phone for as long as this is collected, and only to pair. */
    fun showCode(): Flow<CodeNews>
}

interface ComputerFinder {
    /** The computers that show a code right now, for as long as this is collected. */
    fun pairing(): Flow<List<Nearby>>

    /** Where a paired one is now, nothing when it isn't heard for a few seconds. */
    suspend fun whereIs(id: String): List<String>

    /** Lets computers hear of this phone until it is cancelled. */
    suspend fun announce(port: Int)

    /** This phone's own on the Wi‑Fi. */
    fun myAddress(): String?
}

interface LinkStore {
    suspend fun load(): Computer?

    /** False when it couldn't be kept. */
    suspend fun save(computer: Computer?): Boolean
}

enum class Presence { UNKNOWN, LOOKING, NEAR, AWAY, BLOCKED, FORGOTTEN }

data class Pairing(
    val found: List<Nearby> = emptyList(),
    val picked: String? = null,
    val isBusy: Boolean = false,
    val problem: LinkProblem? = null,
    /** What is wrong with the [target], found by calling it ahead. Only matters to someone who types a code for it. */
    val targetProblem: LinkProblem? = null,
    /** How many codes were refused, the boxes empty themselves each time. */
    val misses: Int = 0,
    val shown: ShownCode? = null,
) {
    /**
     * Who gets the code. The only one there is needs no picking, but among several it has to be told: a code sent to all of them
     * could be used by any of them to pair with the right one.
     */
    val target: Nearby? get() = found.firstOrNull { it.id == picked } ?: found.singleOrNull()
}

data class LinkState(
    /** Not before this is it known whether there is a computer. */
    val isRead: Boolean = false,
    val computer: Computer? = null,
    val presence: Presence = Presence.UNKNOWN,
    val pairing: Pairing? = null,
)

/** This phone and its computer. One for the whole app, so that whatever syncs later sees the same as the page does. */
class ComputerLink(
    private val store: LinkStore,
    private val calls: LinkCalls,
    private val finder: ComputerFinder,
    private val scope: CoroutineScope,
) {
    private val _state = MutableStateFlow(LinkState())
    val state: StateFlow<LinkState> = _state.asStateFlow()

    private val read: Job = scope.launch {
        val computer = store.load()
        _state.update { it.copy(isRead = true, computer = computer) }
    }
    private var pairingJob: Job? = null
    private var lookJob: Job? = null

    /** Each computer as it answered when it was called, or the trouble there was with that. */
    private val doors = ConcurrentHashMap<Nearby, Deferred<Result<Door>>>()

    private var codeJob: Job? = null

    /** The picture that was turned down, the camera goes on seeing it. */
    private var refusedScan: String? = null

    /** Reached by an address someone typed, the Wi‑Fi doesn't tell of it. */
    private var typed: Nearby? = null

    fun startPairing() {
        if (_state.value.pairing != null) return
        _state.update { it.copy(pairing = Pairing()) }
        pairingJob = scope.launch {
            finder.pairing().collect { heard ->
                changePairing { it.copy(found = (listOfNotNull(typed) + heard).distinctBy(Nearby::id)) }
                knockAhead()
            }
        }
    }

    fun stopPairing() {
        pairingJob?.cancel()
        codeJob?.cancel()
        doors.values.forEach { it.cancel() }
        doors.clear()
        typed = null
        refusedScan = null
        _state.update { it.copy(pairing = null) }
    }

    fun pick(nearby: Nearby) {
        changePairing { it.copy(picked = nearby.id, problem = null, targetProblem = null) }
        knockAhead()
    }

    fun pickAddress(address: String) {
        if (_state.value.pairing?.isBusy != false) return
        changePairing { it.copy(isBusy = true, problem = null) }
        scope.launch {
            attempt { calls.knock(address) }
                .onSuccess { door ->
                    val nearby = Nearby(door.id, door.name, listOf("${door.host}:${door.port}"))
                    typed = nearby
                    doors[nearby] = CompletableDeferred(Result.success(door))
                    // This way in is known to work, the ones it was heard at may not
                    changePairing { it.copy(found = it.found.filter { known -> known.id != door.id } + nearby, picked = door.id, isBusy = false, targetProblem = null) }
                }
                .onFailure { failed(it) }
        }
    }

    fun submit(code: String) {
        val pairing = _state.value.pairing ?: return
        val target = pairing.target ?: return
        if (pairing.isBusy) return
        changePairing { it.copy(isBusy = true, problem = null, targetProblem = null) }
        scope.launch {
            attempt { calls.pair(door(target).await().getOrThrow(), code) }
                .onSuccess { paired(it, Presence.NEAR) }
                .onFailure { failed(it, missed = (it as? LinkFailure)?.problem == LinkProblem.WRONG_CODE) }
        }
    }

    /** Everything a camera reads, over and over while it sees it. */
    fun scanned(text: String) {
        if (_state.value.pairing?.isBusy != false || text == refusedScan) return
        val invite = calls.readInvite(text)
        if (invite == null) {
            refusedScan = text
            changePairing { it.copy(problem = LinkProblem.NOT_AN_INVITE) }
            return
        }
        changePairing { it.copy(isBusy = true) }
        scope.launch {
            attempt { calls.pair(reach(invite.id, invite.addresses), invite.code) }
                .onSuccess { paired(it, Presence.NEAR) }
                .onFailure {
                    // Silence may be over the next time, anything else stays true of the same picture
                    if ((it as? LinkFailure)?.problem != LinkProblem.AWAY) refusedScan = text
                    failed(it)
                }
        }
    }

    /** The other way round: this phone shows a code and waits for the computer to call. */
    fun showCode() {
        if (_state.value.pairing == null || codeJob?.isActive == true) return
        codeJob = scope.launch {
            var announcing: Job? = null
            attempt {
                calls.showCode().collect { news ->
                    when (news) {
                        is CodeNews.Shown -> {
                            if (announcing == null) announcing = launch { finder.announce(news.port) }
                            changePairing { it.copy(shown = ShownCode(news.code, finder.myAddress()?.let { at -> if (news.port == PAIR_PORT) at else "$at:${news.port}" })) }
                        }
                        // Not from here, this ends together with the pairing
                        is CodeNews.Paired -> scope.launch {
                            paired(news.computer, Presence.LOOKING)
                            look(hasCalled = true)
                        }
                    }
                }
            }.onFailure { failed(it) }
            announcing?.cancel()
        }
    }

    fun hideCode() {
        codeJob?.cancel()
        changePairing { it.copy(shown = null) }
    }

    /** For a fresh start another way. */
    fun clearProblem() = changePairing { it.copy(problem = null) }

    private suspend fun paired(computer: Computer, presence: Presence) {
        if (!store.save(computer)) NatkiLog.warn(LogCategory.APP, "The pairing couldn't be kept, it lasts until the app closes")
        NatkiLog.info(LogCategory.APP, "Paired with a computer")
        lookJob?.cancel()
        stopPairing()
        _state.update { it.copy(computer = computer, presence = presence) }
    }

    private suspend fun reach(id: String, addresses: List<String>): Door =
        firstThat(addresses) { address -> calls.knock(address).takeIf { it.id == id } } ?: throw LinkFailure(LinkProblem.AWAY)

    /** It is called at once, so that a computer that can't be reached says so before a code is typed for nothing. */
    private fun knockAhead() {
        val target = _state.value.pairing?.target ?: return
        scope.launch {
            val problem = door(target).await().exceptionOrNull()?.let(::problemOf)
            // Someone who has typed the code already hears it from there
            changePairing { if (it.isBusy || it.target != target) it else it.copy(targetProblem = problem) }
        }
    }

    /** Asked again only when it didn't work before. */
    private fun door(nearby: Nearby): Deferred<Result<Door>> = synchronized(doors) {
        doors[nearby]?.takeIf { !it.isCompleted || it.getCompletedOrNull()?.isSuccess == true }
            ?: scope.async {
                attempt { reach(nearby.id, nearby.addresses) }
            }.also { doors[nearby] = it }
    }

    /**
     * Whether the computer is there, at its last address first and then wherever it says it is.
     * One that [hasCalled] this phone a moment ago is there for certain.
     */
    fun look(hasCalled: Boolean = false) {
        if (lookJob?.isActive == true) return
        lookJob = scope.launch {
            read.join()
            val computer = _state.value.computer ?: return@launch
            // One that was there a moment ago most likely still is, the page needn't flicker for it
            _state.update { if (it.presence == Presence.NEAR) it else it.copy(presence = Presence.LOOKING) }
            val answer = attempt { greet(computer, hasCalled) }
            val now = answer.getOrNull()
            // Unpaired while it was being looked for
            if (_state.value.computer?.key != computer.key) return@launch
            val problem = (answer.exceptionOrNull() as? LinkFailure)?.problem
            _state.update {
                it.copy(
                    computer = now ?: computer,
                    presence = when {
                        now != null -> Presence.NEAR
                        // Anyone at its address could say so, and nothing is thrown away for it
                        problem == LinkProblem.NOT_PAIRED -> Presence.FORGOTTEN
                        problem == LinkProblem.BLOCKED -> Presence.BLOCKED
                        else -> Presence.AWAY
                    },
                )
            }
            if (now != null && now != computer) store.save(now)
        }
    }

    /** The computer as it answers right now, or the reason why it doesn't. */
    suspend fun reached(): Computer {
        look()
        lookJob?.join()
        val now = _state.value
        throw LinkFailure(
            when (now.presence) {
                Presence.NEAR -> return now.computer ?: throw LinkFailure(LinkProblem.NOT_PAIRED)
                Presence.FORGOTTEN -> LinkProblem.NOT_PAIRED
                Presence.BLOCKED -> LinkProblem.BLOCKED
                else -> LinkProblem.AWAY
            },
        )
    }

    /** Takes effect here even when the computer can't be told. */
    fun unpair() {
        val computer = _state.value.computer ?: return
        lookJob?.cancel()
        _state.update { it.copy(computer = null, presence = Presence.UNKNOWN) }
        scope.launch {
            store.save(null)
            attempt { calls.unlink(computer) }
        }
    }

    private suspend fun greet(computer: Computer, hasCalled: Boolean): Computer = try {
        computer.copy(name = calls.hello(computer))
    } catch (e: LinkFailure) {
        if (e.problem != LinkProblem.AWAY) throw e
        val heard = finder.whereIs(computer.id)
        firstThat(heard - "${computer.host}:${computer.port}") { address ->
            val moved = computer.copy(host = address.substringBeforeLast(':'), port = address.substringAfterLast(':').toInt())
            moved.copy(name = calls.hello(moved))
        } ?: throw if (heard.isNotEmpty() || hasCalled) LinkFailure(LinkProblem.BLOCKED) else e
    }

    /** All at once: one that leads nowhere takes seconds to say so. When none works, a trouble other than silence is the one that counts. */
    private suspend fun <T : Any> firstThat(addresses: List<String>, ask: suspend (String) -> T?): T? = coroutineScope {
        val answers = Channel<Result<T?>>(addresses.size.coerceAtLeast(1))
        val asking = addresses.map { launch { answers.send(attempt { ask(it) }) } }
        var trouble: Throwable? = null
        repeat(addresses.size) {
            val answer = answers.receive()
            answer.getOrNull()?.let { good ->
                asking.forEach { it.cancel() }
                return@coroutineScope good
            }
            answer.exceptionOrNull()?.takeIf { (it as? LinkFailure)?.problem != LinkProblem.AWAY }?.let { trouble = it }
        }
        trouble?.let { throw it }
        null
    }

    private fun problemOf(why: Throwable) = (why as? LinkFailure)?.problem ?: LinkProblem.REFUSED

    private fun failed(why: Throwable, missed: Boolean = false) {
        val problem = problemOf(why)
        NatkiLog.warn(LogCategory.APP, "Pairing: ${problem.name}")
        changePairing { it.copy(isBusy = false, problem = problem, misses = if (missed) it.misses + 1 else it.misses) }
    }

    /** Nothing when the pairing was closed meanwhile. */
    private fun changePairing(change: (Pairing) -> Pairing) = _state.update { state -> state.copy(pairing = state.pairing?.let(change)) }

    private companion object {
        /** What the computer assumes when an address is typed without one. */
        const val PAIR_PORT = 47802
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
private fun <T> Deferred<T>.getCompletedOrNull(): T? = if (isCompleted && !isCancelled) getCompleted() else null
