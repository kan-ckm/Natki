package app.natki.mobile

import app.natki.mobile.update.GitHubRelease
import app.natki.mobile.update.ReleaseAsset
import app.natki.mobile.update.findUpdate
import app.natki.mobile.update.isNewerVersion
import app.natki.mobile.update.parseSha256Sums
import app.natki.mobile.update.selectBestApkAsset
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UpdateLogicTest {
    @Test
    fun comparesBetaAndStableVersionsCorrectly() {
        assertTrue(isNewerVersion("beta-0.2", "beta-0.1"))
        assertTrue(isNewerVersion("beta-0.10", "beta-0.2"))
        assertTrue(isNewerVersion("v0.1.0", "beta-0.1"))
        assertTrue(isNewerVersion("v1.0.0", "v0.9.9"))
        assertTrue(isNewerVersion("0.2.0-beta.2", "0.2.0-beta.1"))
        assertTrue(isNewerVersion("v0.2.0", "0.2.0-beta.2"))

        assertFalse(isNewerVersion("beta-0.1", "beta-0.1"))
        assertFalse(isNewerVersion("beta-0.1", "beta-0.2"))
        assertFalse(isNewerVersion("beta-0.2", "v0.2.0"))
    }

    @Test
    fun selectsBestApkByAbiWithUniversalFallback() {
        val arm64 = ReleaseAsset("Natki-Mobile-beta-0.2-arm64-v8a.apk", "https://example/arm64", 100)
        val x86 = ReleaseAsset("Natki-Mobile-beta-0.2-x86_64.apk", "https://example/x86", 100)
        val universal = ReleaseAsset("Natki-Mobile-beta-0.2-universal.apk", "https://example/uni", 200)
        val sums = ReleaseAsset("SHA256SUMS.txt", "https://example/sums", 10)
        val assets = listOf(arm64, x86, universal, sums)

        assertEquals(arm64, selectBestApkAsset(assets, listOf("arm64-v8a", "armeabi-v7a")))
        assertEquals(x86, selectBestApkAsset(assets, listOf("x86_64")))
        assertEquals(universal, selectBestApkAsset(assets, listOf("armeabi-v7a")))
    }

    @Test
    fun findsNewestEligibleReleaseAndRespectsBetaToggle() {
        val beta02 = GitHubRelease(
            tagName = "mobile-beta-0.2",
            name = "Natki Mobile beta-0.2",
            body = "Auto-update support",
            isPrerelease = true,
            isDraft = false,
            assets = listOf(
                ReleaseAsset("Natki-Mobile-beta-0.2-arm64-v8a.apk", "https://example/b02.apk", 1234),
                ReleaseAsset("SHA256SUMS.txt", "https://example/sums.txt", 32),
            ),
        )
        val draft03 = beta02.copy(tagName = "mobile-beta-0.3", isDraft = true)

        val foundBeta = findUpdate(
            releases = listOf(draft03, beta02),
            currentVersion = "beta-0.1",
            includeBeta = true,
            supportedAbis = listOf("arm64-v8a"),
        )
        assertNotNull(foundBeta)
        assertEquals("beta-0.2", foundBeta!!.tagName)
        assertEquals("https://example/sums.txt", foundBeta.sha256Url)

        val stableOnly = findUpdate(
            releases = listOf(draft03, beta02),
            currentVersion = "beta-0.1",
            includeBeta = false,
            supportedAbis = listOf("arm64-v8a"),
        )
        assertNull(stableOnly)
    }

    @Test
    fun ignoresDesktopReleasesInTheSharedRepository() {
        val apk = listOf(ReleaseAsset("Natki-Mobile-beta-0.9-universal.apk", "https://example/b09.apk", 1234))
        val mobile = GitHubRelease("mobile-beta-0.9", "", "", isPrerelease = true, isDraft = false, assets = apk)
        val desktop = GitHubRelease("v2.11.0", "", "", isPrerelease = false, isDraft = false, assets = emptyList())
        val abis = listOf("arm64-v8a")

        assertEquals("beta-0.9", findUpdate(listOf(desktop, mobile), "beta-0.8", true, abis)?.tagName)
        assertNull(findUpdate(listOf(desktop), "beta-0.8", true, abis))
        assertNull(findUpdate(listOf(desktop, mobile), "beta-0.9", true, abis))
    }

    @Test
    fun parsesSha256SumsFile() {
        val hashA = "a".repeat(64)
        val hashB = "B".repeat(64)
        val text = """
            $hashA  Natki-Mobile-beta-0.2-arm64-v8a.apk
            $hashB *dist/Natki-Mobile-beta-0.2-universal.apk
            malformed line
        """.trimIndent()
        val parsed = parseSha256Sums(text)
        assertEquals(hashA, parsed["Natki-Mobile-beta-0.2-arm64-v8a.apk"])
        assertEquals(hashB.lowercase(), parsed["Natki-Mobile-beta-0.2-universal.apk"])
        assertEquals(2, parsed.size)
    }
}
