package app.natki.mobile.ui

import app.natki.mobile.core.AvatarStore
import app.natki.mobile.core.FollowedArtist
import app.natki.mobile.core.NatkiCoreClient
import app.natki.mobile.core.Personal
import app.natki.mobile.core.PersonalStore
import app.natki.mobile.core.SongEdit
import app.natki.mobile.core.SongTuning
import app.natki.mobile.core.Track
import app.natki.mobile.core.offline.OfflineManager
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.i18n.NatkiStrings
import app.natki.mobile.ui.components.ToastTone
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** Says something at the bottom of the screen, with a way to take it back when there is one. */
typealias Say = (message: String, tone: ToastTone, actionLabel: String?, onAction: (() -> Unit)?) -> Unit

/** Everything a listener changes about music for themselves: see [Personal]. */
class TasteModel(
    private val core: NatkiCoreClient,
    private val store: PersonalStore?,
    private val covers: AvatarStore?,
    private val offline: OfflineManager?,
    private val work: CoroutineScope,
    private val strings: () -> NatkiStrings,
    private val say: Say,
) {
    private fun change(work: suspend (PersonalStore) -> Unit) {
        val store = store ?: return
        this.work.launch { work(store) }
    }

    private fun tell(message: String, undo: (() -> Unit)? = null) = say(message, ToastTone.INFO, strings().devices.undo.takeIf { undo != null }, undo)

    fun setFollowing(artist: FollowedArtist, isFollowed: Boolean): Unit = change {
        if (isFollowed) it.follow(artist) else it.unfollow(artist.id)
        val words = strings().own
        if (isFollowed) tell(words.followed(artist.name)) else tell(words.unfollowed(artist.name)) { setFollowing(artist, true) }
    }

    fun setUnwanted(track: Track, isUnwanted: Boolean): Unit = change {
        it.setUnwanted(track, isUnwanted)
        if (isUnwanted) tell(strings().own.hiddenNow(it.now().shown(track).title)) { setUnwanted(track, false) }
    }

    fun setBlocked(artist: String, isBlocked: Boolean): Unit = change {
        it.setBlocked(artist, isBlocked)
        if (isBlocked) tell(strings().own.hiddenNow(artist)) { setBlocked(artist, false) }
    }

    /** What is left empty or as it was goes by what YouTube says. [picture] is one just chosen, null keeps the one there is. */
    fun rename(track: Track, title: String, artist: String, picture: String?): Unit = change {
        val before = it.now().edits[track.id] ?: SongEdit()
        val cover = picture?.let { chosen -> covers?.keep(chosen) ?: return@change say(strings().own.coverFailed, ToastTone.ERROR, null, null) }
        it.edit(track.id, before.copy(title = title.ownOr(track.title), artist = artist.ownOr(track.artist), cover = cover ?: before.cover))
        if (cover != null) before.cover?.let { old -> covers?.forget(old) }
    }

    fun resetNames(track: Track): Unit = change {
        val before = it.now().edits[track.id] ?: return@change
        it.edit(track.id, SongEdit(playId = before.playId))
        before.cover?.let { old -> covers?.forget(old) }
    }

    private fun String.ownOr(given: String): String? = trim().takeIf { it.isNotEmpty() && it != given }

    fun tune(track: Track, tuning: SongTuning): Unit = change { it.tune(track.id, tuning) }

    /** Other recordings and uploads of a song, null when there was no answer. */
    suspend fun versions(track: Track): List<Track>? = core.versions(track).getOrNull()

    /** [videoId] is heard from now on whenever [track] plays; [changed] is called once that is so. */
    fun useVersion(track: Track, videoId: String, changed: () -> Unit): Unit = change { store ->
        val before = store.now()
        if (before.playId(track.id) == videoId) return@change
        store.edit(track.id, (before.edits[track.id] ?: SongEdit()).copy(playId = videoId.takeIf { it != track.id }))
        // What is on the phone is the version from before
        offline?.takeIf { it.songs.value.any { song -> song.track.id == track.id && song.status == OfflineStatus.READY } }?.run {
            remove(setOf(track.id))
            download(listOf(track))
        }
        changed()
        tell(strings().own.versionChosen)
    }
}
