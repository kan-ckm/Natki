package app.natki.mobile.core.net

import app.natki.mobile.core.IpFamilyMode
import java.net.Inet4Address
import java.net.Inet6Address
import java.net.InetAddress
import java.net.UnknownHostException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import okhttp3.ConnectionPool
import okhttp3.Dns
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody

/**
 * YouTube signs the listener's address into every audio link and refuses the other kind. The shared
 * core finds the link over its own connection, so the player has to be told which kind it used.
 */
class IpFamilyDns(private val system: Dns = Dns.SYSTEM) : Dns {
    @Volatile
    var mode: IpFamilyMode = IpFamilyMode.AUTO

    private val boundHosts = ConcurrentHashMap<String, IpFamilyMode>()

    /** HLS segments come from other hosts than their playlist, those follow the latest link. */
    @Volatile
    private var latestBound = IpFamilyMode.AUTO

    /** Returns true when a socket to this host may now be of the wrong kind. */
    fun bind(host: String, family: IpFamilyMode): Boolean {
        if (family == IpFamilyMode.AUTO) return false
        if (boundHosts.size >= MAX_HOSTS) boundHosts.clear()
        val changed = boundHosts.put(host, family) != family || latestBound != family
        latestBound = family
        return changed
    }

    fun familyFor(hostname: String): IpFamilyMode = when {
        mode != IpFamilyMode.AUTO -> mode
        hostname.endsWith(".googlevideo.com") -> boundHosts[hostname] ?: latestBound
        else -> IpFamilyMode.AUTO
    }

    override fun lookup(hostname: String): List<InetAddress> {
        val all = system.lookup(hostname)
        return when (familyFor(hostname)) {
            IpFamilyMode.AUTO -> all
            IpFamilyMode.V4 -> all.filterIsInstance<Inet4Address>().ifEmpty { all }
            IpFamilyMode.V6 -> all.filterIsInstance<Inet6Address>().ifEmpty { all }
        }
    }

    private companion object {
        const val MAX_HOSTS = 64
    }
}

/** Always one kind of address. Equal ones share their sockets, OkHttp compares the Dns when it reuses them. */
private data class FixedFamilyDns(val family: IpFamilyMode) : Dns {
    override fun lookup(hostname: String): List<InetAddress> = Dns.SYSTEM.lookup(hostname).filter {
        if (family == IpFamilyMode.V6) it is Inet6Address else it is Inet4Address
    }.ifEmpty { throw UnknownHostException("$hostname has no ${family.name} address") }
}

/** Every connection the app makes: playback, downloads, lyrics files, and the shared core's questions to YouTube. */
object NatkiHttp {
    private val ipFamilyDns = IpFamilyDns()

    val client: OkHttpClient = OkHttpClient.Builder()
        .dns(ipFamilyDns)
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(25, TimeUnit.SECONDS)
        .writeTimeout(15, TimeUnit.SECONDS)
        .followRedirects(true)
        .followSslRedirects(true)
        .build()

    /**
     * YouTube refuses nearly every song asked for over a second connection opened seconds after the first. So the core keeps
     * its connections apart from playback, which closes all of its own as the first song starts.
     */
    private val coreClient = client.newBuilder()
        .dns(Dns.SYSTEM)
        .connectionPool(ConnectionPool(5, 15, TimeUnit.MINUTES))
        .addNetworkInterceptor { chain ->
            chain.request().tag(UsedFamily::class.java)?.address = chain.connection()?.route()?.socketAddress?.address
            chain.proceed(chain.request())
        }
        .build()

    /**
     * Apart from the song's: a video can come over the other kind of address, and being told so closes every connection
     * that is idle, which would be the song's too.
     */
    private val videoDns = IpFamilyDns()
    val videoClient: OkHttpClient = client.newBuilder().dns(videoDns).connectionPool(ConnectionPool(2, 1, TimeUnit.MINUTES)).build()

    private class UsedFamily(@Volatile var address: InetAddress? = null)

    fun setIpFamily(mode: IpFamilyMode) {
        ipFamilyDns.mode = mode
        videoDns.mode = mode
        // Idle sockets would keep serving the old family
        client.connectionPool.evictAll()
        videoClient.connectionPool.evictAll()
    }

    fun bindStream(host: String, family: IpFamilyMode) {
        if (ipFamilyDns.bind(host, family)) client.connectionPool.evictAll()
    }

    fun bindVideo(host: String, family: IpFamilyMode) {
        if (videoDns.bind(host, family)) videoClient.connectionPool.evictAll()
    }

    class Answer(val status: Int, val retryAfter: String?, val body: ByteArray, val family: IpFamilyMode)

    /** One request of the shared core, which leaves them to the app so that they all share its connection. */
    fun send(
        method: String,
        url: String,
        headers: Map<String, String>,
        body: ByteArray,
        family: IpFamilyMode,
        timeoutMs: Long,
    ): Answer {
        val used = UsedFamily()
        val request = Request.Builder().url(url).tag(UsedFamily::class.java, used).apply {
            headers.forEach { (name, value) -> header(name, value) }
            // The type is already among the headers, a second one here would replace it
            method(method, if (method == "GET") null else body.toRequestBody())
        }.build()
        val sender = coreClient.newBuilder().callTimeout(timeoutMs, TimeUnit.MILLISECONDS).apply {
            if (family != IpFamilyMode.AUTO) dns(FixedFamilyDns(family))
        }.build()
        return sender.newCall(request).execute().use { response ->
            Answer(
                status = response.code,
                retryAfter = response.header("Retry-After"),
                body = response.body?.bytes() ?: ByteArray(0),
                family = when (used.address) {
                    is Inet4Address -> IpFamilyMode.V4
                    is Inet6Address -> IpFamilyMode.V6
                    else -> IpFamilyMode.AUTO
                },
            )
        }
    }
}
