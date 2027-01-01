package app.natki.mobile.core

/** What of one's own music matches some words, the ones that begin with them first. */
data class LibraryMatches(val playlists: List<UserPlaylist> = emptyList(), val songs: List<Track> = emptyList()) {
    val isEmpty get() = playlists.isEmpty() && songs.isEmpty()
}

/** Everything folded once, so that each letter typed only compares. */
class LibrarySearch(playlists: List<UserPlaylist>, songs: List<Track>) {
    private val playlists = playlists.map { TextFold.normalizeVi("${it.name} ${it.saved?.artist.orEmpty()}") to it }
    private val songs = (songs + playlists.flatMap { it.songs }).distinctBy { it.id }.map { TextFold.normalizeVi("${it.title} ${it.artist} ${it.album}") to it }

    fun find(query: String): LibraryMatches {
        val whole = TextFold.normalizeVi(query)
        if (whole.isEmpty()) return LibraryMatches()
        val words = whole.split(' ').filter { it.isNotEmpty() }
        fun <T> List<Pair<String, T>>.matching() = filter { (text, _) -> words.all { it in text } }.sortedBy { (text, _) -> !text.startsWith(whole) }.map { it.second }
        return LibraryMatches(playlists.matching(), songs.matching().take(MOST_SONGS))
    }

    private companion object {
        const val MOST_SONGS = 100
    }
}
