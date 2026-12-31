package app.natki.mobile.ui.theme

private val COVER_SIZE = Regex("=w\\d+-h\\d+")

/** YouTube Music draws covers at whatever size the link asks for; other links come back unchanged. */
fun largeCover(url: String): String = url.replace(COVER_SIZE, "=w1000-h1000")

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
