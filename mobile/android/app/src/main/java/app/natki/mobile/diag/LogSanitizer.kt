package app.natki.mobile.diag

/**
 * Scrubs credentials, cookies, auth headers, and signed stream query parameters
 * before logs or crash reports hit disk, clipboard, or share sheets.
 */
object LogSanitizer {
    private val authHeaderPattern = Regex(
        """(?i)(Authorization|Proxy-Authorization|X-Natki-Auth|X-Natki-Key)\s*[:=]\s*([^\r\n,]+)""",
    )
    private val bearerOrBasicPattern = Regex(
        """(?i)\b(Bearer|Basic|Token|SAPISIDHASH|DeepL-Auth-Key)\s+[A-Za-z0-9._~+/=-]{6,}""",
    )
    private val cookieHeaderPattern = Regex(
        """(?i)\b(Cookie|Set-Cookie)\s*[:=]\s*([^\r\n]+)""",
    )
    private val sensitiveParamPattern = Regex(
        """(?i)\b(SAPISID|PAPISID|HSID|SSID|APISID|LOGIN_INFO|__Secure-[13]P(?:API)?SID(?:CC)?|sp_dc|access_token|refresh_token|client_secret|code_verifier|api[_-]?key|password|passwd|session_?token|media-user-token)\s*[:=]\s*([^\s;&"',}\r\n]+)""",
    )
    private val urlCredsPattern = Regex("""(https?://)([^:@/\s]+):([^@/\s]+)@""")
    private val signedQueryPattern = Regex("""([?&](?:sig|signature|lsig|s|token)=)([^&\s]{8,})""", RegexOption.IGNORE_CASE)

    fun sanitize(raw: String): String {
        if (raw.isEmpty()) return raw
        var out = raw
        out = authHeaderPattern.replace(out) { "${it.groupValues[1]}: [REDACTED]" }
        out = bearerOrBasicPattern.replace(out) { "${it.groupValues[1]} [REDACTED]" }
        out = cookieHeaderPattern.replace(out) { "${it.groupValues[1]}: [REDACTED]" }
        out = sensitiveParamPattern.replace(out) { "${it.groupValues[1]}=[REDACTED]" }
        out = urlCredsPattern.replace(out) { "${it.groupValues[1]}[REDACTED]@" }
        out = signedQueryPattern.replace(out) { "${it.groupValues[1]}[REDACTED]" }
        return out
    }
}
