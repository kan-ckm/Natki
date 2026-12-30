package app.natki.mobile.update

data class ReleaseAsset(
    val name: String,
    val downloadUrl: String,
    val sizeBytes: Long,
)

data class GitHubRelease(
    val tagName: String,
    val name: String,
    val body: String,
    val isPrerelease: Boolean,
    val isDraft: Boolean,
    val assets: List<ReleaseAsset>,
)

data class AvailableUpdate(
    val tagName: String,
    val title: String,
    val notes: String,
    val apkName: String,
    val apkUrl: String,
    val apkSizeBytes: Long,
    val sha256Url: String?,
)

private data class ParsedVersion(
    val major: Int,
    val minor: Int,
    val patch: Int,
    val isBeta: Boolean,
    val betaNumber: Int,
)

private val BETA_PREFIX_REGEX = Regex("""^beta[-.]?(\d+)(?:\.(\d+))?(?:\.(\d+))?$""", RegexOption.IGNORE_CASE)
private val SEMVER_REGEX = Regex("""^v?(\d+)(?:\.(\d+))?(?:\.(\d+))?(?:[-.]?(?:beta|alpha|rc)[-.]?(\d+)?)?$""", RegexOption.IGNORE_CASE)
private val SHA256_LINE_REGEX = Regex("""^([0-9a-fA-F]{64})\s+\*?(.+)$""")

private fun parseVersion(raw: String): ParsedVersion? {
    val clean = raw.trim()
    BETA_PREFIX_REGEX.matchEntire(clean)?.let { m ->
        val major = m.groupValues[1].toIntOrNull() ?: 0
        val minor = m.groupValues[2].toIntOrNull() ?: 0
        val patch = m.groupValues[3].toIntOrNull() ?: 0
        return ParsedVersion(
            major = major,
            minor = minor,
            patch = patch,
            isBeta = true,
            betaNumber = 0,
        )
    }

    val match = SEMVER_REGEX.matchEntire(clean) ?: return null
    val major = match.groupValues[1].toIntOrNull() ?: return null
    val minor = match.groupValues[2].toIntOrNull() ?: 0
    val patch = match.groupValues[3].toIntOrNull() ?: 0
    val lower = clean.lowercase()
    val isBeta = lower.contains("beta") || lower.contains("alpha") || lower.contains("rc")
    val betaNum = if (isBeta) match.groupValues[4].toIntOrNull() ?: 0 else 0
    return ParsedVersion(
        major = major,
        minor = minor,
        patch = patch,
        isBeta = isBeta,
        betaNumber = betaNum,
    )
}

fun isNewerVersion(candidate: String, current: String): Boolean {
    val cand = parseVersion(candidate) ?: return false
    val curr = parseVersion(current) ?: return false

    // Compare major.minor.patch numerically first
    val coreCmp = compareValuesBy(cand, curr, { it.major }, { it.minor }, { it.patch })
    if (coreCmp != 0) return coreCmp > 0

    // Same major.minor.patch: stable outranks beta/prerelease
    if (cand.isBeta != curr.isBeta) return !cand.isBeta

    // Both prerelease: compare trailing prerelease number (e.g. 0.2.0-beta.2 > 0.2.0-beta.1)
    return cand.betaNumber > curr.betaNumber
}

fun selectBestApkAsset(
    assets: List<ReleaseAsset>,
    supportedAbis: List<String>,
): ReleaseAsset? {
    val apks = assets.filter { it.name.endsWith(".apk", ignoreCase = true) }
    if (apks.isEmpty()) return null

    for (abi in supportedAbis) {
        val exact = apks.firstOrNull { it.name.contains(abi, ignoreCase = true) }
        if (exact != null) return exact
    }

    return apks.firstOrNull { it.name.contains("universal", ignoreCase = true) }
        ?: apks.firstOrNull()
}

/** The desktop app publishes in the same repository, under tags like v2.10.0. */
private const val MOBILE_TAG_PREFIX = "mobile-"

fun findUpdate(
    releases: List<GitHubRelease>,
    currentVersion: String,
    includeBeta: Boolean,
    supportedAbis: List<String>,
): AvailableUpdate? {
    val eligible = releases
        .filter { !it.isDraft && it.tagName.startsWith(MOBILE_TAG_PREFIX) }
        .map { it.copy(tagName = it.tagName.removePrefix(MOBILE_TAG_PREFIX)) }
        .filter { includeBeta || (!it.isPrerelease && !it.tagName.startsWith("beta-", ignoreCase = true)) }
        .filter { isNewerVersion(it.tagName, currentVersion) }

    var bestRelease: GitHubRelease? = null
    for (release in eligible) {
        if (bestRelease == null || isNewerVersion(release.tagName, bestRelease.tagName)) {
            bestRelease = release
        }
    }

    val chosen = bestRelease ?: return null
    val apk = selectBestApkAsset(chosen.assets, supportedAbis) ?: return null
    val sha256 = chosen.assets.firstOrNull {
        it.name.equals("SHA256SUMS.txt", ignoreCase = true)
    }?.downloadUrl

    return AvailableUpdate(
        tagName = chosen.tagName,
        title = chosen.name.ifBlank { chosen.tagName },
        notes = chosen.body.trim(),
        apkName = apk.name,
        apkUrl = apk.downloadUrl,
        apkSizeBytes = apk.sizeBytes,
        sha256Url = sha256,
    )
}

fun parseSha256Sums(content: String): Map<String, String> {
    val result = mutableMapOf<String, String>()
    content.lineSequence().forEach { rawLine ->
        val line = rawLine.trim()
        val match = SHA256_LINE_REGEX.matchEntire(line) ?: return@forEach
        val hash = match.groupValues[1].lowercase()
        val filename = match.groupValues[2].trim().substringAfterLast('/')
        if (filename.isNotEmpty()) {
            result[filename] = hash
        }
    }
    return result
}

fun formatBytesMb(bytes: Long): String {
    if (bytes <= 0L) return ""
    val mb = bytes / (1024.0 * 1024.0)
    return "%.1f MB".format(mb)
}
