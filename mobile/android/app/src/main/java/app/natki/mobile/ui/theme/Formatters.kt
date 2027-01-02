package app.natki.mobile.ui.theme

import app.natki.mobile.core.phone.embeddedCover

private val COVER_SIZE = Regex("=w\\d+-h\\d+")

private val VIDEO_STILL = Regex("""^(https://i\.ytimg\.com/vi)(?:_webp)?/([^/]+)/.*""")

/** Few sizes, so that a cover seen in one place is already here for the next. */
private val COVER_PIXELS = listOf(1000, 1400, 1800)

/**
 * The same cover for a place that is [pixels] wide. YouTube Music draws covers at whatever size the link asks for. A video
 * has one large still, or none, and then there is nothing at this link. Other links come back unchanged.
 */
fun largeCover(url: String, pixels: Int = 1000): String {
    embeddedCover(url)?.let { return it }
    VIDEO_STILL.find(url)?.destructured?.let { (site, video) -> return "$site/$video/maxresdefault.jpg" }
    val side = COVER_PIXELS.firstOrNull { it >= pixels } ?: COVER_PIXELS.last()
    return url.replace(COVER_SIZE, "=w$side-h$side")
}

fun formatDurationMs(durationMs: Long): String {
    if (durationMs <= 0L) return "0:00"
    val totalSeconds = durationMs / 1000L
    val hours = totalSeconds / 3600L
    val minutes = (totalSeconds % 3600L) / 60L
    val seconds = totalSeconds % 60L
    return if (hours > 0L) {
        "%d:%02d:%02d".format(hours, minutes, seconds)
    } else {
        "%d:%02d".format(minutes, seconds)
    }
}
