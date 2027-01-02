package app.natki.mobile

import app.natki.mobile.core.FollowedArtist
import app.natki.mobile.core.Personal
import app.natki.mobile.core.PersonalStore
import app.natki.mobile.core.SongEdit
import app.natki.mobile.core.SongTuning
import app.natki.mobile.core.Track
import app.natki.mobile.core.artistKey
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update

/** The same as the real one, without a database under it. */
class FakePersonalStore(start: Personal = Personal()) : PersonalStore {
    override val state = MutableStateFlow(start)

    override suspend fun now(): Personal = state.value

    override suspend fun follow(artist: FollowedArtist) = state.update { it.copy(followed = listOf(artist) + it.followed.filter { old -> old.id != artist.id }) }

    override suspend fun unfollow(artistId: String) = state.update { it.copy(followed = it.followed.filter { old -> old.id != artistId }) }

    override suspend fun edit(songId: String, edit: SongEdit) = state.update { it.copy(edits = if (edit.isEmpty) it.edits - songId else it.edits + (songId to edit)) }

    override suspend fun tune(songId: String, tuning: SongTuning) =
        state.update { it.copy(tunings = if (tuning.isPlain) it.tunings - songId else it.tunings + (songId to tuning.clamped())) }

    override suspend fun setUnwanted(track: Track, isUnwanted: Boolean) = state.update { now ->
        val others = now.unwanted.songs.filter { it.id != track.id }
        now.copy(unwanted = now.unwanted.copy(songs = if (isUnwanted) listOf(track) + others else others))
    }

    override suspend fun setBlocked(artist: String, isBlocked: Boolean) = state.update { now ->
        val others = now.unwanted.artists.filter { artistKey(it) != artistKey(artist) }
        now.copy(unwanted = now.unwanted.copy(artists = if (isBlocked) listOf(artist) + others else others))
    }
}
