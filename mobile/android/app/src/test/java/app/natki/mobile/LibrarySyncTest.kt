package app.natki.mobile

import app.natki.mobile.core.Track
import app.natki.mobile.core.link.CodeNews
import app.natki.mobile.core.link.Computer
import app.natki.mobile.core.link.ComputerFinder
import app.natki.mobile.core.link.ComputerLink
import app.natki.mobile.core.link.Brought
import app.natki.mobile.core.link.Door
import app.natki.mobile.core.link.Invite
import app.natki.mobile.core.link.LibraryChanges
import app.natki.mobile.core.link.LibrarySnapshot
import app.natki.mobile.core.link.LibrarySync
import app.natki.mobile.core.link.LinkCalls
import app.natki.mobile.core.link.LinkFailure
import app.natki.mobile.core.link.LinkProblem
import app.natki.mobile.core.link.LinkStore
import app.natki.mobile.core.link.Listener
import app.natki.mobile.core.link.Nearby
import app.natki.mobile.core.link.SharedLibrary
import app.natki.mobile.core.link.SharedLike
import app.natki.mobile.core.link.SharedPlaylist
import app.natki.mobile.core.link.SyncCalls
import app.natki.mobile.core.link.SyncMemory
import app.natki.mobile.core.link.SyncStore
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class LibrarySyncTest {
    private val computer = Computer("desk", "Desk", "desktop", "192.168.1.5", 47801, "secret")

    private class Kept(var computer: Computer?) : LinkStore {
        override suspend fun load() = computer
        override suspend fun save(computer: Computer?): Boolean {
            this.computer = computer
            return true
        }
    }

    private object NoFinder : ComputerFinder {
        override fun pairing(): Flow<List<Nearby>> = emptyFlow()
        override suspend fun whereIs(id: String) = emptyList<String>()
        override suspend fun announce(port: Int) = Unit
        override fun myAddress(): String? = null
    }

    private class Desk : LinkCalls, SyncCalls {
        var away = false
        var hold: CompletableDeferred<Unit>? = null
        val answers = ArrayDeque<LibraryChanges>()
        var asked = 0

        override suspend fun knock(address: String): Door = error("not paired here")
        override suspend fun pair(door: Door, code: String): Computer = error("not paired here")
        override suspend fun hello(computer: Computer): String = if (away) throw LinkFailure(LinkProblem.AWAY) else "Desk"
        override suspend fun unlink(computer: Computer) = Unit
        override fun readInvite(text: String): Invite? = null
        override fun showCode(): Flow<CodeNews> = emptyFlow()

        override suspend fun sync(computer: Computer, seen: LibrarySnapshot, listener: Listener): LibraryChanges {
            asked++
            hold?.await()
            return answers.removeFirstOrNull() ?: throw LinkFailure(LinkProblem.OFF)
        }

        override suspend fun undoFirstSync(computer: Computer, seen: LibrarySnapshot, listener: Listener) = LibraryChanges()
        override fun read(memory: String, partnerId: String) = SyncMemory(memory.toLong(), memory.toLong() + 10)
    }

    private class Shelf(val lists: List<SharedPlaylist> = emptyList(), val likes: List<SharedLike> = emptyList()) : SyncStore {
        var memory: String? = null
        var busy = 0
        var forgotten = 0
        override fun snapshot(partnerId: String) = LibrarySnapshot(partnerId, SharedLibrary(likes, lists, emptyMap(), emptyList(), emptyList(), emptyList()), memory, 0, emptyList())
        override fun apply(seen: LibrarySnapshot, changes: LibraryChanges): Boolean {
            if (busy-- > 0) return false
            memory = changes.memory
            return true
        }
        override fun memory(partnerId: String) = memory
        override fun forget() {
            memory = null
            forgotten++
        }
    }

    private val desk = Desk()
    private val link = { scope: TestScope -> ComputerLink(Kept(computer), desk, NoFinder, scope.backgroundScope) }

    private fun TestScope.settle() {
        testScheduler.advanceTimeBy(20_000)
        testScheduler.runCurrent()
    }

    private fun TestScope.sync(shelf: Shelf, link: ComputerLink) =
        LibrarySync(link, desk, shelf, { Listener() }, backgroundScope, StandardTestDispatcher(testScheduler)).also { settle() }

    private fun song(id: String) = Track(id = id, title = id, artist = "A")

    @Test
    fun tellsWhatItBroughtAndKeepsAPlaylistThatOnlyGotAnotherIdOutOfIt() = runTest {
        val shelf = Shelf(listOf(SharedPlaylist("old", "Rain", 1, emptyList())), listOf(SharedLike(song("both"), 9)))
        val sync = sync(shelf, link(this))
        assertFalse(sync.state.value.isShared)
        val told = mutableListOf<LibraryChanges>()
        backgroundScope.launch { sync.changes.collect { told += it } }
        desk.answers += LibraryChanges(
            renamed = mapOf("old" to "new"),
            likes = listOf(SharedLike(song("a"), 5), SharedLike(song("b"), null), SharedLike(song("both"), 3)),
            lists = listOf(SharedPlaylist("new", "Rain", 1, listOf(song("a"))), SharedPlaylist("other", "Sun", 1, emptyList())),
            memory = "50",
        )
        sync.sync()
        settle()
        assertEquals(Brought(likes = 1, playlists = 1), sync.state.value.brought)
        assertEquals(SyncMemory(50, 60), sync.state.value.memory)
        assertTrue(sync.state.value.isShared && !sync.state.value.isRunning)
        assertEquals(1, told.size)

        sync.undo()
        settle()
        assertFalse(sync.state.value.isShared)
        assertNull(sync.state.value.brought)
    }

    @Test
    fun asksAgainWhenSomethingWasDoneMeanwhileOrTheComputerStartedOver() = runTest {
        val shelf = Shelf().apply { busy = 1 }
        val sync = sync(shelf, link(this))
        desk.answers += listOf(LibraryChanges(memory = "1"), LibraryChanges(memory = "2", again = true), LibraryChanges(memory = "3"))
        sync.sync()
        sync.sync()
        settle()
        assertEquals(3, desk.asked)
        assertEquals("3", shelf.memory)
        assertNull(sync.state.value.problem)

        // Never for good
        shelf.busy = 100
        repeat(20) { desk.answers += LibraryChanges(memory = "9") }
        sync.sync()
        settle()
        assertEquals(LinkProblem.REFUSED, sync.state.value.problem)
        assertEquals("3", shelf.memory)
    }

    @Test
    fun saysWhyItDidNotWork() = runTest {
        val sync = sync(Shelf(), link(this))
        sync.sync()
        settle()
        assertEquals(LinkProblem.OFF, sync.state.value.problem)
        desk.away = true
        val apart = sync(Shelf(), link(this))
        apart.sync()
        settle()
        assertEquals(LinkProblem.AWAY, apart.state.value.problem)
        assertEquals(1, desk.asked)
    }

    @Test
    fun unpairingStopsItAndForgetsWhatWasShared() = runTest {
        val shelf = Shelf().apply { memory = "7" }
        val link = link(this)
        val sync = sync(shelf, link)
        assertTrue(sync.state.value.isShared)
        desk.hold = CompletableDeferred()
        desk.answers += LibraryChanges(memory = "8")
        sync.sync()
        settle()
        assertTrue(sync.state.value.isRunning)
        link.unpair()
        settle()
        desk.hold?.complete(Unit)
        settle()
        assertEquals(1, shelf.forgotten)
        assertNull(shelf.memory)
        assertFalse(sync.state.value.isRunning || sync.state.value.isShared)
    }
}
