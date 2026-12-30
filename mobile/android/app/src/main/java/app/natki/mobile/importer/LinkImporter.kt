package app.natki.mobile.importer

import app.natki.mobile.core.LinkedTrack
import app.natki.mobile.core.MatchStep
import app.natki.mobile.core.NatkiCoreClient
import app.natki.mobile.core.Track
import app.natki.mobile.core.attempt
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import app.natki.mobile.i18n.ImportStrings
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

enum class ImportPhase {
    IDLE,
    READING,
    MATCHING,
    DONE,
    /** YouTube kept refusing, or the user stopped it; what was found is saved. */
    STOPPED,
    FAILED,
}

/** A song that was found, but may be another version of the one in the link. */
data class DoubtfulMatch(val wanted: LinkedTrack, val found: Track)

data class ImportState(
    val phase: ImportPhase = ImportPhase.IDLE,
    val key: String? = null,
    val title: String = "",
    val total: Int = 0,
    val done: Int = 0,
    val found: Int = 0,
    val doubtful: List<DoubtfulMatch> = emptyList(),
    val missing: List<LinkedTrack> = emptyList(),
    val waitingSecs: Long? = null,
    val cutShort: Boolean = false,
    val oneSong: Boolean = false,
    /** The phone froze the app while it was hidden, so nothing moved until it was opened again. */
    val heldBack: Boolean = false,
    /** Goes up every time songs reach the library, so screens know when to read it again. */
    val saves: Int = 0,
) {
    val isRunning: Boolean get() = phase == ImportPhase.READING || phase == ImportPhase.MATCHING

    fun progressText(text: ImportStrings): String = when {
        phase == ImportPhase.READING -> text.reading
        waitingSecs != null -> text.waiting(waitingSecs)
        else -> text.progress(done, total)
    }

    fun resultText(text: ImportStrings): String = when {
        phase == ImportPhase.FAILED -> text.failed
        phase == ImportPhase.STOPPED -> text.stopped(found)
        found == 0 -> text.nothingFound
        oneSong -> text.oneSongDone
        else -> text.done(found, total, title)
    }
}

/** Turns a Spotify or Apple Music link into a playlist. Outlives the screen, a long list takes minutes. */
class LinkImporter(
    private val core: NatkiCoreClient,
    private val scope: CoroutineScope,
    /** Asks the system to leave the app running until this link is done. */
    private val keepRunning: (String) -> Unit = {},
) {
    private val _state = MutableStateFlow(ImportState())
    val state: StateFlow<ImportState> = _state.asStateFlow()
    private var job: Job? = null

    fun start(url: String) {
        if (_state.value.isRunning) return
        _state.value = ImportState(phase = ImportPhase.READING, saves = _state.value.saves)
        keepRunning(url)
        job = scope.launch {
            val list = core.openLink(url).getOrElse {
                _state.update { it.copy(phase = ImportPhase.FAILED) }
                return@launch
            }
            _state.update {
                it.copy(
                    phase = ImportPhase.MATCHING,
                    key = list.key,
                    title = list.title,
                    total = list.tracks.size,
                    cutShort = list.cutShort,
                    oneSong = list.oneSong,
                )
            }
            val unsaved = mutableListOf<Track>()
            val save: suspend () -> Unit = {
                if (unsaved.isNotEmpty()) {
                    if (list.oneSong) {
                        unsaved.forEach { if (!core.isLiked(it.id)) core.toggleLike(it) }
                    } else {
                        core.addSongsToPlaylist(core.importedPlaylist(list.key, list.title).id, unsaved.toList())
                    }
                    unsaved.clear()
                    _state.update { it.copy(saves = it.saves + 1) }
                }
            }
            var complete = false
            try {
                attempt {
                    core.findLinkedSongs(list.tracks).collect { step ->
                        apply(step, list.tracks)
                        when (step) {
                            is MatchStep.Found -> {
                                unsaved += step.song
                                if (unsaved.size >= SAVE_EVERY) save()
                            }
                            is MatchStep.Finished -> complete = step.complete
                            else -> Unit
                        }
                    }
                }.onFailure { NatkiLog.warn(LogCategory.CORE, "Import stopped", throwable = it) }
            } finally {
                withContext(NonCancellable) {
                    attempt { save() }
                        .onFailure { NatkiLog.error(LogCategory.CORE, "Imported songs could not be saved", throwable = it) }
                    _state.update {
                        it.copy(
                            phase = if (complete) ImportPhase.DONE else ImportPhase.STOPPED,
                            waitingSecs = null,
                        )
                    }
                    val end = _state.value
                    NatkiLog.info(
                        LogCategory.CORE,
                        "Import ${end.phase}",
                        "total=${end.total}, found=${end.found}, doubtful=${end.doubtful.size}, missing=${end.missing.size}",
                    )
                }
            }
        }
    }

    private fun apply(step: MatchStep, tracks: List<LinkedTrack>) = _state.update { s ->
        when (step) {
            is MatchStep.Found -> s.copy(
                done = s.done + 1,
                found = s.found + 1,
                waitingSecs = null,
                doubtful = if (step.sure) s.doubtful else s.doubtful + DoubtfulMatch(tracks[s.done], step.song),
            )
            is MatchStep.Missing -> s.copy(done = s.done + 1, waitingSecs = null, missing = s.missing + step.track)
            is MatchStep.Waiting -> s.copy(waitingSecs = step.secs)
            is MatchStep.Finished -> s
        }
    }

    fun heldBack() = _state.update { if (it.isRunning) it.copy(heldBack = true) else it }

    /** What was found so far stays; the same link goes on from there next time. */
    fun stop() {
        job?.cancel()
    }

    fun clear() {
        if (!_state.value.isRunning) _state.value = ImportState(saves = _state.value.saves)
    }

    private companion object {
        const val SAVE_EVERY = 10
    }
}
