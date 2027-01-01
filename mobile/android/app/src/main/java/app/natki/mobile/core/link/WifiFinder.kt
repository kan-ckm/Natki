package app.natki.mobile.core.link

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import app.natki.mobile.core.attempt
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.withTimeoutOrNull

/** Computers that make themselves known on the Wi‑Fi. Listens, and keeps the Wi‑Fi awake for it, only while someone collects. */
class WifiFinder(context: Context, private val phoneId: () -> String, private val phoneName: () -> String) : ComputerFinder {
    private val app = context.applicationContext

    override fun pairing(): Flow<List<Nearby>> = heard(PAIR_SERVICE)

    override suspend fun whereIs(id: String): List<String> =
        withTimeoutOrNull(SEARCH_MS) { heard(LINK_SERVICE).map { all -> all.firstOrNull { it.id == id } }.first { it != null } }?.addresses.orEmpty()

    override suspend fun announce(port: Int) {
        val nsd = app.getSystemService(NsdManager::class.java)
        val info = NsdServiceInfo().apply {
            serviceName = "Natki ${phoneName()}".take(MAX_NAME)
            serviceType = PAIR_SERVICE
            setPort(port)
            setAttribute("id", phoneId())
            setAttribute("n", phoneName())
            setAttribute("k", "phone")
        }
        val listener = object : NsdManager.RegistrationListener {
            override fun onRegistrationFailed(info: NsdServiceInfo, error: Int) = NatkiLog.warn(LogCategory.APP, "Computers can't hear this phone", "error $error")
            override fun onUnregistrationFailed(info: NsdServiceInfo, error: Int) = Unit
            override fun onServiceRegistered(info: NsdServiceInfo) = Unit
            override fun onServiceUnregistered(info: NsdServiceInfo) = Unit
        }
        attempt { nsd.registerService(info, NsdManager.PROTOCOL_DNS_SD, listener) }
            .onFailure { NatkiLog.warn(LogCategory.APP, "Computers can't hear this phone", it.javaClass.simpleName) }
        try {
            awaitCancellation()
        } finally {
            // Throws when it never started
            attempt { nsd.unregisterService(listener) }
        }
    }

    /** Asked of the phone itself: with its own hotspot on it is on a network that Android doesn't call the active one. */
    override fun myAddress(): String? = attempt {
        NetworkInterface.getNetworkInterfaces().asSequence()
            .filter { card -> card.isUp && LOCAL_CARDS.any { card.name.startsWith(it) } }
            .flatMap { it.inetAddresses.asSequence() }
            .firstOrNull { it is Inet4Address && it.isSiteLocalAddress }
            ?.hostAddress
    }.getOrNull()

    private fun heard(service: String): Flow<List<Nearby>> = callbackFlow {
        val nsd = app.getSystemService(NsdManager::class.java)
        val awake = app.getSystemService(WifiManager::class.java).createMulticastLock("natki-link").apply { setReferenceCounted(false) }
        val found = linkedMapOf<String, Nearby>()
        fun put(name: String, nearby: Nearby?) {
            synchronized(found) {
                if (nearby == null) found.remove(name) else found[name] = nearby
                // One computer can be announced twice, as when it was started again
                trySend(found.values.distinctBy { it.id })
            }
        }

        val reader = Reader(nsd, ::put)
        val listener = object : NsdManager.DiscoveryListener {
            override fun onServiceFound(info: NsdServiceInfo) = reader.read(info)

            override fun onServiceLost(info: NsdServiceInfo) = put(info.serviceName, null)

            override fun onStartDiscoveryFailed(type: String, error: Int) = NatkiLog.warn(LogCategory.APP, "Can't look for computers", "error $error")
            override fun onStopDiscoveryFailed(type: String, error: Int) = Unit
            override fun onDiscoveryStarted(type: String) = Unit
            override fun onDiscoveryStopped(type: String) = Unit
        }
        attempt { awake.acquire() }
        attempt { nsd.discoverServices(service, NsdManager.PROTOCOL_DNS_SD, listener) }
            .onFailure { NatkiLog.warn(LogCategory.APP, "Can't look for computers", it.javaClass.simpleName) }
        awaitClose {
            // Throws when it never started
            attempt { nsd.stopServiceDiscovery(listener) }
            reader.close()
            attempt { awake.release() }
        }
    }.distinctUntilChanged()

    private companion object {
        const val PAIR_SERVICE = "_natkipair._tcp"
        const val LINK_SERVICE = "_natkilink._tcp"
        const val SEARCH_MS = 4_000L

        /** mDNS has no room for more than 63 bytes. */
        const val MAX_NAME = 20
        val LOCAL_CARDS = listOf("wlan", "swlan", "ap", "softap", "eth")
    }
}

/** A service is first heard by name only, what it says about itself has to be asked for. Android answers one question at a time and fails the others. */
@Suppress("DEPRECATION")
private class Reader(private val nsd: NsdManager, private val put: (String, Nearby?) -> Unit) {
    private val waiting = ArrayDeque<NsdServiceInfo>()
    private var isAsking = false

    fun read(info: NsdServiceInfo) {
        synchronized(waiting) { waiting += info }
        next()
    }

    fun close() = synchronized(waiting) { waiting.clear() }

    private fun next() {
        val info = synchronized(waiting) { if (isAsking) null else waiting.removeFirstOrNull()?.also { isAsking = true } } ?: return
        val name = info.serviceName
        val done = {
            synchronized(waiting) { isAsking = false }
            next()
        }
        val listener = object : NsdManager.ResolveListener {
            override fun onServiceResolved(info: NsdServiceInfo) {
                put(name, nearby(info, if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) info.hostAddresses else listOfNotNull(info.host)))
                done()
            }

            override fun onResolveFailed(info: NsdServiceInfo, error: Int) = done()
        }
        attempt { nsd.resolveService(info, listener) }.onFailure { done() }
    }
}

/** Null for one that doesn't say who it is, and for a television, which can't be paired with. */
private fun nearby(info: NsdServiceInfo, hosts: List<InetAddress>): Nearby? {
    fun said(key: String) = info.attributes[key]?.let { String(it) }?.takeIf { it.isNotBlank() }
    val id = said("id") ?: return null
    if (said("k") != "desktop") return null
    val addresses = hosts.filterIsInstance<Inet4Address>().map { "${it.hostAddress}:${info.port}" }
    return if (addresses.isEmpty()) null else Nearby(id, said("n") ?: info.serviceName, addresses)
}
