package app.natki.mobile.update

import android.content.Context
import android.os.Build
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import java.io.File
import java.io.FileOutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

interface AppUpdater {
    suspend fun checkForUpdate(currentVersion: String, includeBeta: Boolean): Result<AvailableUpdate?>
    suspend fun downloadAndVerify(update: AvailableUpdate, onProgress: (Float) -> Unit): Result<File>
}

class GitHubAppUpdater(
    private val context: Context,
    private val repo: String = "kan-ckm/Natki",
) : AppUpdater {

    override suspend fun checkForUpdate(
        currentVersion: String,
        includeBeta: Boolean,
    ): Result<AvailableUpdate?> = withContext(Dispatchers.IO) {
        runCatching {
            val apiUrl = "https://api.github.com/repos/$repo/releases?per_page=100"
            val conn = openConnection(apiUrl, currentVersion)
            try {
                val code = conn.responseCode
                if (code !in 200..299) {
                    error("GitHub answered HTTP $code")
                }
                val body = conn.inputStream.bufferedReader().use { it.readText() }
                val releases = parseReleases(body)
                val abis = Build.SUPPORTED_ABIS?.toList().orEmpty()
                findUpdate(
                    releases = releases,
                    currentVersion = currentVersion,
                    includeBeta = includeBeta,
                    supportedAbis = abis,
                ).also { found ->
                    NatkiLog.info(
                        LogCategory.UPDATE,
                        if (found != null) "Update found: ${found.tagName}" else "Already up to date",
                        "current=$currentVersion, beta=$includeBeta",
                    )
                }
            } finally {
                conn.disconnect()
            }
        }.onFailure { err ->
            NatkiLog.error(LogCategory.UPDATE, "Update check failed", throwable = err)
        }
    }

    override suspend fun downloadAndVerify(
        update: AvailableUpdate,
        onProgress: (Float) -> Unit,
    ): Result<File> = withContext(Dispatchers.IO) {
        runCatching {
            val updatesDir = File(context.cacheDir, "updates").apply { mkdirs() }
            updatesDir.listFiles()?.forEach { old ->
                if (old.isFile) old.delete()
            }

            val target = File(updatesDir, update.apkName)
            val conn = openConnection(update.apkUrl, update.tagName)
            try {
                val code = conn.responseCode
                if (code !in 200..299) {
                    error("Download failed (HTTP $code)")
                }
                val totalBytes = conn.contentLengthLong.takeIf { it > 0L } ?: update.apkSizeBytes
                var downloaded = 0L
                conn.inputStream.use { input ->
                    FileOutputStream(target).use { output ->
                        val buffer = ByteArray(16 * 1024)
                        while (true) {
                            val read = input.read(buffer)
                            if (read <= 0) break
                            output.write(buffer, 0, read)
                            downloaded += read
                            if (totalBytes > 0L) {
                                onProgress((downloaded.toFloat() / totalBytes.toFloat()).coerceIn(0f, 1f))
                            }
                        }
                    }
                }
            } finally {
                conn.disconnect()
            }

            if (update.sha256Url != null) {
                val sums = fetchText(update.sha256Url, update.tagName)
                val expected = parseSha256Sums(sums)[update.apkName]
                if (expected != null) {
                    val actual = sha256Hex(target)
                    if (!actual.equals(expected, ignoreCase = true)) {
                        target.delete()
                        error("Downloaded APK failed SHA-256 checksum verification.")
                    }
                    NatkiLog.info(LogCategory.UPDATE, "SHA-256 verified for ${update.apkName}")
                }
            }

            NatkiLog.info(LogCategory.UPDATE, "Downloaded update ${update.tagName}", update.apkName)
            onProgress(1f)
            target
        }.onFailure { err ->
            NatkiLog.error(LogCategory.UPDATE, "Update download failed for ${update.tagName}", throwable = err)
        }
    }

    private fun openConnection(url: String, version: String): HttpURLConnection {
        return (URL(url).openConnection() as HttpURLConnection).apply {
            instanceFollowRedirects = true
            connectTimeout = 15_000
            readTimeout = 30_000
            setRequestProperty("Accept", "application/vnd.github+json")
            setRequestProperty("User-Agent", "Natki-Mobile/$version")
        }
    }

    private fun fetchText(url: String, version: String): String {
        val conn = openConnection(url, version)
        return try {
            val code = conn.responseCode
            if (code !in 200..299) {
                error("Could not fetch checksums (HTTP $code)")
            }
            conn.inputStream.bufferedReader().use { it.readText() }
        } finally {
            conn.disconnect()
        }
    }

    private fun parseReleases(rawJson: String): List<GitHubRelease> {
        val array = JSONArray(rawJson)
        val out = mutableListOf<GitHubRelease>()
        for (i in 0 until array.length()) {
            val obj = array.getJSONObject(i)
            val assetsJson = obj.optJSONArray("assets") ?: JSONArray()
            val assets = mutableListOf<ReleaseAsset>()
            for (j in 0 until assetsJson.length()) {
                val a = assetsJson.getJSONObject(j)
                assets.add(
                    ReleaseAsset(
                        name = a.optString("name"),
                        downloadUrl = a.optString("browser_download_url"),
                        sizeBytes = a.optLong("size", 0L),
                    ),
                )
            }
            out.add(
                GitHubRelease(
                    tagName = obj.optString("tag_name"),
                    name = obj.optString("name"),
                    body = obj.optString("body"),
                    isPrerelease = obj.optBoolean("prerelease", false),
                    isDraft = obj.optBoolean("draft", false),
                    assets = assets,
                ),
            )
        }
        return out
    }

    private fun sha256Hex(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buffer = ByteArray(16 * 1024)
            while (true) {
                val read = input.read(buffer)
                if (read <= 0) break
                digest.update(buffer, 0, read)
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }
}
