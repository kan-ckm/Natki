package app.natki.mobile.ui

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import app.natki.mobile.core.CollectionDetail
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.Track
import app.natki.mobile.core.phone.PhoneSong

private const val YOUTUBE_MUSIC = "https://music.youtube.com"

/** Links that open for everyone, whether they have Natki or not. */
object ShareLinks {
    fun of(track: Track) = "${track.title} · ${track.artist}\n$YOUTUBE_MUSIC/watch?v=${track.id}"

    fun of(collection: CollectionDetail) =
        "${collection.title}\n" + if (collection.kind == CollectionKind.YT_ALBUM) "$YOUTUBE_MUSIC/browse/${collection.id}" else "$YOUTUBE_MUSIC/playlist?list=${collection.id}"

    fun ofArtist(id: String, name: String) = "$name\n$YOUTUBE_MUSIC/channel/$id"
}

fun Context.shareText(text: String) {
    val intent = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    startActivity(Intent.createChooser(intent, null))
}

/** The music file itself. */
fun Context.shareFile(song: PhoneSong) {
    val intent = Intent(Intent.ACTION_SEND).setType("audio/*").putExtra(Intent.EXTRA_STREAM, Uri.parse(song.uri)).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    startActivity(Intent.createChooser(intent, null))
}

/** False when nothing on the phone opens links. */
fun Context.openLink(url: String): Boolean = try {
    startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
    true
} catch (_: ActivityNotFoundException) {
    false
}
