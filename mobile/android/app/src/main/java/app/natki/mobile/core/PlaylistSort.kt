package app.natki.mobile.core

enum class PlaylistSort { RECENT, NAME, NEWEST, OWN }

/** Pinned ones come first, except where every place was chosen by hand. */
fun List<UserPlaylist>.arranged(sort: PlaylistSort): List<UserPlaylist> {
    val newest = compareByDescending<UserPlaylist> { it.createdAtMs }
    val order = when (sort) {
        // A new one hasn't been played yet and still belongs near the top
        PlaylistSort.RECENT -> compareByDescending<UserPlaylist> { maxOf(it.playedAtMs, it.createdAtMs) }
        PlaylistSort.NAME -> compareBy { TextFold.normalizeVi(it.name) }
        PlaylistSort.NEWEST -> newest
        // What came after the arranging has no place yet and waits at the top
        PlaylistSort.OWN -> return sortedWith(compareBy<UserPlaylist> { it.position }.then(newest))
    }
    return sortedWith(compareByDescending<UserPlaylist> { it.isPinned }.then(order))
}

/** The whole order after [some] of it were put into another one, each of the others staying where it was. */
fun orderWith(all: List<String>, some: List<String>): List<String> {
    val moved = some.toHashSet()
    val next = some.iterator()
    return all.map { if (it in moved) next.next() else it }
}
