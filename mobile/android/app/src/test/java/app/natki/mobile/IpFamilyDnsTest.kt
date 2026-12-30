package app.natki.mobile

import app.natki.mobile.core.IpFamilyMode
import app.natki.mobile.core.net.IpFamilyDns
import java.net.InetAddress
import okhttp3.Dns
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class IpFamilyDnsTest {
    private val v4 = InetAddress.getByAddress(byteArrayOf(1, 2, 3, 4))
    private val v6 = InetAddress.getByAddress(ByteArray(16) { it.toByte() })
    private val dns = IpFamilyDns(object : Dns {
        override fun lookup(hostname: String) = listOf(v6, v4)
    })

    @Test
    fun audioHostsKeepTheFamilyTheirLinkWasGivenTo() {
        assertTrue(dns.bind("rr1.googlevideo.com", IpFamilyMode.V4))
        assertFalse(dns.bind("rr1.googlevideo.com", IpFamilyMode.V4))
        assertEquals(listOf(v4), dns.lookup("rr1.googlevideo.com"))
        // HLS segments live on hosts nobody announced
        assertEquals(listOf(v4), dns.lookup("rr7.googlevideo.com"))
        assertEquals(listOf(v6, v4), dns.lookup("lrclib.net"))

        dns.bind("rr2.googlevideo.com", IpFamilyMode.V6)
        assertEquals(listOf(v6), dns.lookup("rr2.googlevideo.com"))
        assertEquals(listOf(v4), dns.lookup("rr1.googlevideo.com"))
    }

    @Test
    fun theFamilyChosenInSettingsWins() {
        dns.bind("rr1.googlevideo.com", IpFamilyMode.V6)
        dns.mode = IpFamilyMode.V4
        assertEquals(listOf(v4), dns.lookup("rr1.googlevideo.com"))
        assertEquals(listOf(v4), dns.lookup("lrclib.net"))
    }
}
