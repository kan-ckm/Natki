package app.natki.mobile.ui

import app.natki.mobile.core.FoundItems
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.Mood
import app.natki.mobile.core.MoodGroup
import app.natki.mobile.core.NatkiCoreClient
import app.natki.mobile.core.SearchHints
import app.natki.mobile.core.SearchScope
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit

enum class SearchPage { IDLE, TYPING, LOADING, FAILED, NOTHING, RESULTS }

/** A mood lying over the search page; no [items] yet while it loads. */
data class OpenMood(val mood: Mood, val items: List<HomeItem>? = null, val failed: Boolean = false)

data class SearchUiState(
    val query: String = "",
    val scope: SearchScope = SearchScope.SONGS,
    /** What [results] are for. Once something else is typed the hints for that come first. */
    val searched: String? = null,
    /** Kept for each scope, going back to one is no reason to ask again. */
    val results: Map<SearchScope, FoundItems> = emptyMap(),
    val failed: Boolean = false,
    val moreFailed: Boolean = false,
    val hints: SearchHints? = null,
    val recent: List<String> = emptyList(),
    /** Null until YouTube answered. */
    val moods: List<MoodGroup>? = null,
    val openMood: OpenMood? = null,
) {
    val shown: FoundItems? get() = results[scope]

    val page: SearchPage
        get() = when {
            query.isBlank() -> SearchPage.IDLE
            query.trim() != searched -> SearchPage.TYPING
            shown != null -> if (shown?.items.isNullOrEmpty()) SearchPage.NOTHING else SearchPage.RESULTS
            failed -> SearchPage.FAILED
            else -> SearchPage.LOADING
        }
}

private const val TYPING_PAUSE_MS = 250L

/** Everything behind the search tab. [importLink] takes the links of other services. */
class SearchModel(
    private val core: NatkiCoreClient,
    private val work: CoroutineScope,
    private val importLink: ((String) -> Unit)?,
) {
    private val _state = MutableStateFlow(SearchUiState())
    val state: StateFlow<SearchUiState> = _state.asStateFlow()

    private var hintJob: Job? = null
    private var searchJob: Job? = null
    private var moreJob: Job? = null
    private var moodsJob: Job? = null
    private var moodJob: Job? = null
    private val moodItems = HashMap<Mood, List<HomeItem>>()
    private val covers = HashMap<Mood, String>()
    private val gate = Semaphore(3)

    init {
        work.launch { showRecent() }
    }

    fun type(text: String) {
        hintJob?.cancel()
        if (text.isBlank()) return clear(text)
        _state.update { it.copy(query = text) }
        val typed = text.trim()
        if (typed == _state.value.searched) return
        if (core.isOtherServiceLink(typed)) return _state.update { it.copy(hints = null) }
        hintJob = work.launch {
            delay(TYPING_PAUSE_MS)
            // The old ones stay until then, a list that empties at every letter only flickers
            val hints = core.searchHints(typed).getOrNull()
            _state.update { it.copy(hints = hints) }
        }
    }

    fun submit(text: String = _state.value.query) {
        val query = text.trim()
        hintJob?.cancel()
        if (query.isEmpty()) return clear()
        if (importLink != null && core.isOtherServiceLink(query)) {
            clear()
            return importLink.invoke(query)
        }
        _state.update { it.copy(query = query, searched = query, results = emptyMap(), hints = null) }
        work.launch {
            core.recordSearch(query)
            showRecent()
        }
        load()
    }

    fun setScope(scope: SearchScope) {
        if (_state.value.scope == scope) return
        _state.update { it.copy(scope = scope) }
        if (_state.value.searched != null) load()
    }

    private fun load() {
        searchJob?.cancel()
        moreJob?.cancel()
        _state.update { it.copy(failed = false, moreFailed = false) }
        val (query, scope) = _state.value.run { searched to scope }
        if (query == null || _state.value.shown != null) return
        searchJob = work.launch {
            core.search(query, scope)
                .onSuccess { found -> _state.update { it.copy(results = it.results + (scope to found)) } }
                .onFailure { _state.update { it.copy(failed = true) } }
        }
    }

    /** The end of the list is in sight. */
    fun more() {
        val (scope, shown) = _state.value.run { scope to shown }
        val token = shown?.more ?: return
        if (moreJob?.isActive == true) return
        _state.update { it.copy(moreFailed = false) }
        moreJob = work.launch {
            core.searchMore(token)
                .onSuccess { next ->
                    _state.update { now ->
                        val have = now.results[scope]?.takeIf { it.more == token } ?: return@update now
                        val known = have.items.mapTo(HashSet()) { it.key }
                        now.copy(results = now.results + (scope to FoundItems(have.items + next.items.filter { known.add(it.key) }, next.more)))
                    }
                }
                .onFailure { _state.update { it.copy(moreFailed = true) } }
        }
    }

    private fun clear(query: String = "") {
        listOf(hintJob, searchJob, moreJob).forEach { it?.cancel() }
        _state.update { it.copy(query = query, searched = null, results = emptyMap(), failed = false, moreFailed = false, hints = null) }
    }

    /** One step back within search. False when there is none left and the page itself can go. */
    fun back(): Boolean {
        val now = _state.value
        when {
            now.openMood != null -> closeMood()
            now.query.isNotEmpty() -> clear()
            else -> return false
        }
        return true
    }

    fun forget(query: String) {
        work.launch {
            core.removeSearch(query)
            showRecent()
        }
    }

    fun forgetAll() {
        work.launch {
            core.clearSearches()
            showRecent()
        }
    }

    private suspend fun showRecent() {
        val recent = core.recentSearches(12)
        _state.update { it.copy(recent = recent) }
    }

    /** Asked for when the page is opened, and again the next time if it didn't work. */
    fun loadMoods() {
        if (!_state.value.moods.isNullOrEmpty() || moodsJob?.isActive == true) return
        moodsJob = work.launch {
            val moods = core.moods().getOrDefault(emptyList())
            _state.update { it.copy(moods = moods) }
        }
    }

    fun knownCover(mood: Mood): String? = covers[mood]

    /** For a tile in sight; the tile stops waiting once it is scrolled away. */
    suspend fun cover(mood: Mood): String? {
        covers[mood]?.let { return it }
        val saved = core.savedMoodCover(mood)
        if (saved != null) return saved.also { covers[mood] = it }
        // Whoever only scrolls past wants none of them
        delay(TYPING_PAUSE_MS)
        return gate.withPermit {
            val items = moodItems[mood] ?: core.moodItems(mood).getOrNull() ?: return@withPermit null
            // Opening it is then a matter of no time
            moodItems[mood] = items
            val found = items.take(8).map { if (it is HomeItem.Collection) it.thumbnail else (it as HomeItem.Song).track.thumbnail }.filter { it.isNotBlank() }
            // The same playlist often leads several moods
            val url = found.firstOrNull { it !in covers.values } ?: found.firstOrNull() ?: return@withPermit null
            covers[mood] = url
            core.saveMoodCover(mood, url)
            url
        }
    }

    fun openMood(mood: Mood) {
        moodJob?.cancel()
        _state.update { it.copy(openMood = OpenMood(mood, moodItems[mood])) }
        if (mood in moodItems) return
        moodJob = work.launch {
            val items = core.moodItems(mood).getOrNull()
            if (items != null) moodItems[mood] = items
            _state.update { it.copy(openMood = OpenMood(mood, items, failed = items == null)) }
        }
    }

    fun closeMood() {
        moodJob?.cancel()
        _state.update { it.copy(openMood = null) }
    }
}
