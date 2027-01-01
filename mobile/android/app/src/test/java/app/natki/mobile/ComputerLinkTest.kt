package app.natki.mobile

import app.natki.mobile.core.link.CodeNews
import app.natki.mobile.core.link.Computer
import app.natki.mobile.core.link.ComputerFinder
import app.natki.mobile.core.link.ComputerLink
import app.natki.mobile.core.link.Door
import app.natki.mobile.core.link.Invite
import app.natki.mobile.core.link.LinkCalls
import app.natki.mobile.core.link.LinkFailure
import app.natki.mobile.core.link.LinkProblem
import app.natki.mobile.core.link.LinkStore
import app.natki.mobile.core.link.Nearby
import app.natki.mobile.core.link.Presence
import app.natki.mobile.core.link.ShownCode
import app.natki.mobile.ui.codeDigits
import app.natki.mobile.ui.readQr
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeReader
import com.google.zxing.qrcode.QRCodeWriter
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ComputerLinkTest {
    private val desk = Nearby("desk", "Desk", listOf("10.0.0.9:47802", "192.168.1.5:47802"))
    private val paired = Computer("desk", "Desk", "desktop", "192.168.1.5", 47801, "secret")

    private class FakeStore(var kept: Computer? = null) : LinkStore {
        override suspend fun load() = kept
        override suspend fun save(computer: Computer?): Boolean {
            kept = computer
            return true
        }
    }

    private class FakeFinder(var now: List<String> = emptyList()) : ComputerFinder {
        val heard = MutableStateFlow<List<Nearby>>(emptyList())
        override fun pairing() = heard
        override suspend fun whereIs(id: String) = now
        var announced = 0
        override suspend fun announce(port: Int) {
            announced++
            try {
                awaitCancellation()
            } finally {
                announced--
            }
        }
        override fun myAddress() = "192.168.1.7"
    }

    /** A computer that answers at [at] and shows the code 123456. Any other address stays silent for a while. */
    private class FakeDesk(var at: String = "192.168.1.5") : LinkCalls {
        var id = "desk"
        var knows = true
        var unlinked = 0
        var codes = 0
        var hold: CompletableDeferred<Unit>? = null

        private suspend fun reach(host: String) {
            if (host == at) return
            delay(4_000)
            throw LinkFailure(LinkProblem.AWAY)
        }

        override suspend fun knock(address: String): Door {
            if (address.isBlank()) throw LinkFailure(LinkProblem.BAD_ADDRESS)
            val host = address.substringBefore(':')
            reach(host)
            hold?.await()
            return Door(id, "Desk", "desktop", host, 47802)
        }

        override suspend fun pair(door: Door, code: String): Computer {
            codes++
            if (code != "123456") throw LinkFailure(LinkProblem.WRONG_CODE)
            return Computer(door.id, door.name, door.kind, door.host, 47801, "secret")
        }

        override suspend fun hello(computer: Computer): String {
            reach(computer.host)
            if (!knows) throw LinkFailure(LinkProblem.NOT_PAIRED)
            return "Desk"
        }

        val news = Channel<CodeNews>(Channel.UNLIMITED)
        override fun readInvite(text: String) = if (text.startsWith("natki ")) Invite("desk", text.substringAfter(' '), listOf("10.0.0.9:47802", "192.168.1.5:47802")) else null
        override fun showCode() = news.receiveAsFlow()

        override suspend fun unlink(computer: Computer) {
            reach(computer.host)
            unlinked++
        }
    }

    private val store = FakeStore()
    private val finder = FakeFinder()
    private val calls = FakeDesk()

    private fun TestScope.link() = ComputerLink(store, calls, finder, backgroundScope).also { testScheduler.runCurrent() }

    /** Work in the background scope isn't waited for by advanceUntilIdle alone. */
    private fun TestScope.settle() {
        testScheduler.advanceTimeBy(20_000)
        testScheduler.runCurrent()
    }

    @Test
    fun pairsWithTheAddressThatAnswersAndKeepsTheComputer() = runTest {
        val link = link()
        link.startPairing()
        finder.heard.value = listOf(desk)
        settle()
        assertEquals(desk, link.state.value.pairing?.target)
        link.submit("123456")
        settle()
        assertEquals(paired, store.kept)
        assertEquals(paired, link.state.value.computer)
        assertEquals(Presence.NEAR, link.state.value.presence)
        assertNull(link.state.value.pairing)
    }

    @Test
    fun aWrongCodeIsCountedAndCanBeTypedAgain() = runTest {
        val link = link()
        link.startPairing()
        finder.heard.value = listOf(desk)
        settle()
        link.submit("000000")
        settle()
        assertEquals(LinkProblem.WRONG_CODE, link.state.value.pairing?.problem)
        assertEquals(1, link.state.value.pairing?.misses)
        assertFalse(link.state.value.pairing!!.isBusy)
        link.submit("123456")
        settle()
        assertEquals(paired, link.state.value.computer)
    }

    @Test
    fun aComputerBehindAFirewallSaysSoBeforeTheCodeIsTyped() = runTest {
        calls.at = "nowhere"
        val link = link()
        link.startPairing()
        finder.heard.value = listOf(desk)
        settle()
        settle()
        assertEquals(LinkProblem.AWAY, link.state.value.pairing?.targetProblem)
        // Nothing to do with the computer whose picture is scanned
        assertNull(link.state.value.pairing?.problem)
        // The firewall was opened meanwhile, nothing has to be closed and opened again
        calls.at = "192.168.1.5"
        link.submit("123456")
        settle()
        assertEquals(paired, store.kept)
    }

    @Test
    fun anotherDeviceAtTheAddressIsNotTheOneThatWasPicked() = runTest {
        calls.id = "someone"
        val link = link()
        link.startPairing()
        finder.heard.value = listOf(desk)
        settle()
        link.submit("123456")
        settle()
        assertEquals(LinkProblem.AWAY, link.state.value.pairing?.problem)
        assertNull(store.kept)
    }

    @Test
    fun aTypedAddressLeadsToTheCodeOrToItsTrouble() = runTest {
        val link = link()
        link.startPairing()
        link.pickAddress(" ")
        settle()
        assertEquals(LinkProblem.BAD_ADDRESS, link.state.value.pairing?.problem)
        link.pickAddress("192.168.1.5")
        settle()
        // It is heard on the Wi‑Fi too, at addresses that don't work from here
        finder.heard.value = listOf(desk.copy(addresses = listOf("10.0.0.9:47802")))
        settle()
        assertEquals("Desk", link.state.value.pairing?.target?.name)
        link.submit("123456")
        settle()
        assertEquals(paired, store.kept)
    }

    @Test
    fun amongSeveralTheCodeGoesToNobodyUntilOneIsPicked() = runTest {
        val link = link()
        link.startPairing()
        finder.heard.value = listOf(Nearby("neighbour", "Neighbour", listOf("10.0.0.7:47802")), desk)
        settle()
        assertNull(link.state.value.pairing?.target)
        link.submit("123456")
        settle()
        assertEquals(0, calls.codes)
        link.pick(desk)
        link.submit("123456")
        settle()
        assertEquals(1, calls.codes)
        assertEquals(paired, store.kept)
    }

    @Test
    fun aListThatWasClosedStaysClosed() = runTest {
        calls.hold = CompletableDeferred()
        val link = link()
        link.startPairing()
        finder.heard.value = listOf(desk)
        settle()
        link.stopPairing()
        calls.hold?.complete(Unit)
        finder.heard.value = listOf(desk)
        settle()
        assertNull(link.state.value.pairing)
    }

    @Test
    fun aComputerThatMovedIsFoundAndItsNewAddressKept() = runTest {
        store.kept = paired
        calls.at = "192.168.1.77"
        finder.now = listOf("192.168.1.77:47801")
        val link = link()
        link.look()
        settle()
        assertEquals(Presence.NEAR, link.state.value.presence)
        assertEquals("192.168.1.77", store.kept?.host)
    }

    @Test
    fun aComputerThatIsGoneOrHasForgottenThePhoneIsNotThrownAway() = runTest {
        store.kept = paired
        calls.at = "nowhere"
        val link = link()
        link.look()
        settle()
        assertEquals(Presence.AWAY, link.state.value.presence)
        calls.at = paired.host
        calls.knows = false
        link.look()
        settle()
        assertEquals(Presence.FORGOTTEN, link.state.value.presence)
        assertEquals(paired, store.kept)
    }

    @Test
    fun unpairingHoldsEvenWhenTheComputerIsAway() = runTest {
        store.kept = paired
        calls.at = "nowhere"
        val link = link()
        link.look()
        link.unpair()
        settle()
        assertNull(link.state.value.computer)
        assertNull(store.kept)
        assertEquals(0, calls.unlinked)
    }

    @Test
    fun unpairingTellsTheComputer() = runTest {
        store.kept = paired
        val link = link()
        link.unpair()
        settle()
        assertEquals(1, calls.unlinked)
    }

    @Test
    fun theKeyIsNeverPrinted() {
        assertFalse(paired.toString().contains("secret"))
    }

    @Test
    fun aCodeIsReadWithTheSpacesPeoplePutInIt() {
        assertEquals("123456", codeDigits(" 123 456 "))
        assertEquals("123456", codeDigits("1234567"))
        assertTrue(codeDigits("abc").isEmpty())
    }

    @Test
    fun aScannedCodePairsAndAnythingElseIsToldOnce() = runTest {
        val link = link()
        link.startPairing()
        link.scanned("https://example.com")
        assertEquals(LinkProblem.NOT_AN_INVITE, link.state.value.pairing?.problem)
        // The screen shows a new code by now, and the camera still sees the old one
        repeat(3) {
            link.scanned("natki 000000")
            settle()
        }
        assertEquals(1, calls.codes)
        assertEquals(LinkProblem.WRONG_CODE, link.state.value.pairing?.problem)
        link.scanned("natki 123456")
        settle()
        assertEquals(paired, link.state.value.computer)
        assertEquals(paired, store.kept)
    }

    @Test
    fun aScanIsTriedAgainOnceTheFirewallIsOpen() = runTest {
        calls.at = "nowhere"
        val link = link()
        link.startPairing()
        link.scanned("natki 123456")
        settle()
        assertEquals(LinkProblem.AWAY, link.state.value.pairing?.problem)
        calls.at = "192.168.1.5"
        link.scanned("natki 123456")
        settle()
        assertEquals(paired, link.state.value.computer)
    }

    @Test
    fun thisPhoneShowsACodeOnlyWhileAskedTo() = runTest {
        val link = link()
        link.startPairing()
        link.showCode()
        calls.news.send(CodeNews.Shown("654321", 47802))
        settle()
        assertEquals(ShownCode("654321", "192.168.1.7"), link.state.value.pairing?.shown)
        assertEquals(1, finder.announced)
        link.hideCode()
        settle()
        assertNull(link.state.value.pairing?.shown)
        assertEquals(0, finder.announced)
        link.showCode()
        calls.news.send(CodeNews.Shown("111111", 5000))
        settle()
        assertEquals("192.168.1.7:5000", link.state.value.pairing?.shown?.address)
        calls.news.send(CodeNews.Paired(paired))
        settle()
        assertEquals(paired, store.kept)
        assertEquals(Presence.NEAR, link.state.value.presence)
        assertNull(link.state.value.pairing)
        assertEquals(0, finder.announced)
    }

    /** It could call this phone, so it is there. Only the way back is closed. */
    @Test
    fun aComputerThatCalledButCantBeCalledIsBlocked() = runTest {
        calls.at = "nowhere"
        val link = link()
        link.startPairing()
        link.showCode()
        calls.news.send(CodeNews.Paired(paired))
        settle()
        assertEquals(paired, link.state.value.computer)
        assertEquals(Presence.BLOCKED, link.state.value.presence)
    }

    @Test
    fun readsAComputersPicture() {
        val text = "natki://pair?id=3f0c2a51-7d1e-4b6a-9c55-0a1b2c3d4e5f&c=123456&a=192.168.1.20:47802"
        val squares = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, 300, 300)
        val stride = 320
        val light = ByteArray(stride * 300) { at -> if (at % stride < 300 && squares.get(at % stride, at / stride)) 0 else -1 }
        assertEquals(text, readQr(QRCodeReader(), light, stride, 300, 300))
        assertNull(readQr(QRCodeReader(), ByteArray(stride * 300), stride, 300, 300))
    }
}
