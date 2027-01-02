package app.natki.mobile

import app.natki.mobile.core.AccountArtist
import app.natki.mobile.core.AccountCalls
import app.natki.mobile.core.AccountList
import app.natki.mobile.core.AccountSong
import app.natki.mobile.core.offline.SmartRun
import app.natki.mobile.core.offline.SmartUpdate
import app.natki.mobile.importer.alike
import app.natki.mobile.core.ListKind
import app.natki.mobile.core.AccountSongs
import app.natki.mobile.core.AppPreferences
import app.natki.mobile.core.ArtistDetail
import app.natki.mobile.core.AvatarStore
import app.natki.mobile.core.BroughtOver
import app.natki.mobile.core.CollectionDetail
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.CoverPalette
import app.natki.mobile.core.Credit
import app.natki.mobile.core.FollowedArtist
import app.natki.mobile.core.FoundItems
import app.natki.mobile.core.HistoryDay
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.HomeSection
import app.natki.mobile.core.IpFamilyMode
import app.natki.mobile.core.KeptHome
import app.natki.mobile.core.LinkedList
import app.natki.mobile.core.LinkedTrack
import app.natki.mobile.core.LyricSize
import app.natki.mobile.core.LyricSources
import app.natki.mobile.core.LyricsData
import app.natki.mobile.core.LyricsPrefs
import app.natki.mobile.core.MatchStep
import app.natki.mobile.core.Mix
import app.natki.mobile.core.Mood
import app.natki.mobile.core.MoodCovers
import app.natki.mobile.core.MoodGroup
import app.natki.mobile.core.MoreSongs
import app.natki.mobile.core.MusicAccount
import app.natki.mobile.core.MusicService
import app.natki.mobile.core.NatkiCoreClient
import app.natki.mobile.core.NatkiPrefsStore
import app.natki.mobile.core.PlaylistSort
import app.natki.mobile.core.Profile
import app.natki.mobile.core.ResolvedStream
import app.natki.mobile.core.SavedCollection
import app.natki.mobile.core.SearchHints
import app.natki.mobile.core.SearchScope
import app.natki.mobile.core.ShelfReason
import app.natki.mobile.core.SignInNext
import app.natki.mobile.core.SignInSession
import app.natki.mobile.core.SongCredits
import app.natki.mobile.core.SongEdit
import app.natki.mobile.core.SongInfo
import app.natki.mobile.core.SongVideo
import app.natki.mobile.core.StorageTrouble
import app.natki.mobile.core.StreamErrorInfo
import app.natki.mobile.core.StreamErrorKindUi
import app.natki.mobile.core.SuggestionFilter
import app.natki.mobile.core.Track
import app.natki.mobile.core.SongToCheck
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.core.arranged
import app.natki.mobile.core.historyByDay
import app.natki.mobile.core.isNoRoom
import app.natki.mobile.core.link.LibraryChanges
import app.natki.mobile.core.offline.DownloadOrigin
import app.natki.mobile.core.offline.OfflineManager
import app.natki.mobile.core.offline.OfflineSong
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.core.offline.PlayRecord
import app.natki.mobile.core.offline.SmartConfig
import app.natki.mobile.core.orderWith
import app.natki.mobile.core.phone.PhoneLibrary
import app.natki.mobile.core.songsBy
import app.natki.mobile.i18n.AppLanguage
import app.natki.mobile.i18n.stringsFor
import app.natki.mobile.importer.ImportPhase
import app.natki.mobile.importer.ImportSource
import app.natki.mobile.importer.LinkImporter
import app.natki.mobile.ui.NatkiViewModel
import app.natki.mobile.ui.OpenArtist
import app.natki.mobile.ui.PlayerHint
import app.natki.mobile.ui.SearchPage
import app.natki.mobile.ui.SongPicks
import app.natki.mobile.core.browserAgent
import app.natki.mobile.ui.collageCovers
import app.natki.mobile.core.desktopAgent
import app.natki.mobile.ui.guide.Guide
import app.natki.mobile.ui.guide.GuideProgress
import app.natki.mobile.ui.guide.GuideStep
import app.natki.mobile.update.AppUpdater
import app.natki.mobile.update.AvailableUpdate
import java.io.File
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class NatkiViewModelTest {
    private val testDispatcher = StandardTestDispatcher()

    @Before
    fun setUp() {
        Dispatchers.setMain(testDispatcher)
    }

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    @Test
    fun aPhoneWithoutRoomSaysSoAndGoesOn() = runTest {
        val sample = Track(id = "abc", title = "Night Drive", artist = "Natki")
        val fake = FakeNatkiCoreClient(searchPool = listOf(sample))
        val vm = NatkiViewModel(fake, background = testDispatcher)
        advanceUntilIdle()
        fake.failsToSave = true
        vm.toggleLike(sample)
        advanceUntilIdle()
        assertEquals(stringsFor(AppLanguage.EN).notSaved, vm.state.value.toast?.message)
        assertTrue(vm.state.value.likedIds.isEmpty())

        fake.failsToSave = false
        vm.toggleLike(sample)
        advanceUntilIdle()
        assertEquals(setOf("abc"), vm.state.value.likedIds)
    }

    @Test
    fun whatTheAppSavesByItselfIsToldOnce() = runTest {
        val storage = StorageTrouble()
        var told = 0
        backgroundScope.launch(testDispatcher) { storage.news.collect { told++ } }
        runCurrent()
        repeat(3) {
            CoroutineScope(SupervisorJob() + testDispatcher + storage.behind).launch { throw RuntimeException(IOException(NO_ROOM)) }
            runCurrent()
        }
        assertEquals(1, told)
        assertTrue("anything else is still an error", !IllegalStateException("lost").isNoRoom())
    }

    @Test
    fun searchAndLikeSyncAcrossState() = runTest {
        val sample = Track(id = "abc", title = "Night Drive", artist = "Natki")
        val fake = FakeNatkiCoreClient(searchPool = listOf(sample))
        val vm = NatkiViewModel(fake, background = testDispatcher)
        advanceUntilIdle()

        vm.search.submit("Night")
        advanceUntilIdle()
        val first = vm.search.state.value.shown?.items?.single() as HomeItem.Song
        assertEquals("abc", first.track.id)

        vm.toggleLike(sample)
        advanceUntilIdle()
        assertTrue("abc" in vm.state.value.likedIds)
        assertEquals(1, vm.state.value.likedSongs.size)

        vm.toggleLike(sample)
        advanceUntilIdle()
        assertFalse("abc" in vm.state.value.likedIds)
        assertTrue(vm.state.value.likedSongs.isEmpty())
    }

    @Test
    fun aSyncShowsAtOnceAndFillsOnlyAnEmptyProfile() = runTest {
        val fake = FakeNatkiCoreClient()
        val synced = MutableSharedFlow<LibraryChanges>()
        val avatars = object : AvatarStore {
            override suspend fun keep(photo: String): String? = null
            override suspend fun forget(path: String) = Unit
            override suspend fun keepPacked(photo: String) = "/kept/$photo"
        }
        val vm = NatkiViewModel(fake, avatars = avatars, synced = synced, background = testDispatcher)
        advanceUntilIdle()
        vm.createPlaylist("Rain")
        advanceUntilIdle()
        vm.pages.openPlaylist(vm.state.value.playlists.single())
        advanceUntilIdle()

        val song = Track(id = "a", title = "A", artist = "B")
        fake.toggleLike(song)
        synced.emit(LibraryChanges(name = "Mai", photo = "one"))
        advanceUntilIdle()
        assertTrue("a" in vm.state.value.likedIds)
        assertEquals("Rain", vm.pages.collection?.detail?.title)
        assertEquals("Mai" to "/kept/one", vm.state.value.profile.run { name to photo })
        synced.emit(LibraryChanges(name = "Lan", photo = "two"))
        advanceUntilIdle()
        assertEquals("Mai" to "/kept/one", vm.state.value.profile.run { name to photo })
    }

    @Test
    fun aSongLeadsToItsArtistAndAlbumAndBackAgain() = runTest {
        val fake = FakeNatkiCoreClient()
        val vm = NatkiViewModel(fake, background = testDispatcher)
        advanceUntilIdle()
        val song = Track("s", "Song", "Mai, Lan", album = "Rain")
        vm.pages.openArtistOf(song, "Lan")
        advanceUntilIdle()
        val failed = vm.pages.state.value.single() as OpenArtist
        assertEquals("Lan", failed.name)
        assertTrue(failed.error != null)

        // Back online the same page fills in
        fake.credits = SongCredits(listOf(Credit("Mai", "UC1"), Credit("Lan", "UC2")), Credit("Rain", "MP1"))
        vm.pages.retry(failed)
        advanceUntilIdle()
        val artist = vm.pages.state.value.single() as OpenArtist
        assertEquals("UC2" to null, artist.id to artist.error)

        vm.pages.openAlbumOf(song)
        advanceUntilIdle()
        assertEquals("MP1", vm.pages.collection?.detail?.id)
        vm.pages.close()
        assertEquals(listOf(artist), vm.pages.state.value)
        // The one already on top doesn't open a second time
        vm.pages.openArtist("UC2", "Lan")
        assertEquals(1, vm.pages.state.value.size)
    }

    @Test
    fun aSongWithoutAnAlbumSaysSo() = runTest {
        val fake = FakeNatkiCoreClient()
        fake.credits = SongCredits(listOf(Credit("Mai", "UC1")), null)
        val vm = NatkiViewModel(fake, background = testDispatcher)
        advanceUntilIdle()
        vm.pages.openAlbumOf(Track("s", "Song", "Mai", album = "Rain"))
        advanceUntilIdle()
        assertEquals(stringsFor(vm.state.value.language).people.noAlbum, vm.pages.collection?.error)
    }

    private fun named(vararg titles: String) = titles.map { Track(id = it, title = it, artist = "Artist") }

    @Test
    fun typingAsksOnceForAPauseAndTheSearchedWordsKeepTheirResults() = runTest {
        val fake = FakeNatkiCoreClient(searchPool = named("Rain", "Rain again"))
        val search = NatkiViewModel(fake, background = testDispatcher).search
        advanceUntilIdle()
        listOf("r", "ra", "rain").forEach(search::type)
        advanceUntilIdle()
        assertEquals(listOf("hints rain"), fake.asked)
        assertEquals(SearchPage.TYPING, search.state.value.page)
        assertEquals(listOf("rain remix"), search.state.value.hints?.queries)

        search.submit()
        assertEquals(SearchPage.LOADING, search.state.value.page)
        advanceUntilIdle()
        assertEquals(SearchPage.RESULTS, search.state.value.page)
        search.type("rainy")
        assertEquals(SearchPage.TYPING, search.state.value.page)
        search.type("rain")
        assertEquals(SearchPage.RESULTS, search.state.value.page)

        assertTrue(search.back())
        assertEquals(SearchPage.IDLE, search.state.value.page)
        assertEquals(listOf("rain"), search.state.value.recent)
        assertFalse(search.back())
    }

    @Test
    fun furtherResultsJoinTheListOnceAndGoingBackToAScopeAsksNothing() = runTest {
        val fake = FakeNatkiCoreClient(searchPool = named("Rain"))
        val search = NatkiViewModel(fake, background = testDispatcher).search
        search.submit("rain")
        advanceUntilIdle()
        search.more()
        advanceUntilIdle()
        assertTrue(search.state.value.moreFailed)
        assertEquals(1, search.state.value.shown?.items?.size)

        fake.further = Result.success(FoundItems(named("Rain", "Storm").map { HomeItem.Song(it) }))
        search.more()
        advanceUntilIdle()
        assertEquals(listOf("song-Rain", "song-Storm"), search.state.value.shown?.items?.map { it.key })
        assertEquals(null, search.state.value.shown?.more)

        search.setScope(SearchScope.ALBUMS)
        advanceUntilIdle()
        search.setScope(SearchScope.SONGS)
        advanceUntilIdle()
        assertEquals(listOf("SONGS rain", "ALBUMS rain"), fake.asked)
        assertEquals(2, search.state.value.shown?.items?.size)

        search.submit("offline")
        advanceUntilIdle()
        assertEquals(SearchPage.FAILED, search.state.value.page)
        search.submit("snow")
        advanceUntilIdle()
        assertEquals(SearchPage.NOTHING, search.state.value.page)
    }

    @Test
    fun aMoodsCoverIsLookedUpOnceAndOpensItAtOnce() = runTest {
        val (chill, sad) = listOf("chill", "sad").map { Mood(it, null, "moods", it) }
        val fake = FakeNatkiCoreClient()
        val search = NatkiViewModel(fake, background = testDispatcher).search
        assertEquals("https://covers/top", search.cover(chill))
        // Not the one the tile before it has
        assertEquals("https://covers/sad", search.cover(sad))
        search.cover(chill)
        search.openMood(chill)
        assertEquals(2, search.state.value.openMood?.items?.size)
        assertEquals(listOf("mood chill", "mood sad"), fake.asked)

        val later = NatkiViewModel(fake, background = testDispatcher).search
        assertEquals("https://covers/sad", later.cover(sad))
        assertEquals(2, fake.asked.size)
    }

    @Test
    fun keptMoodCoversSurviveARestartForAWeek() {
        val file = File.createTempFile("mood", "covers").apply { deleteOnExit() }
        val mood = Mood("Chill", null, "moods", "x=")
        var now = 1_000L
        MoodCovers(file) { now }.put(mood, "https://covers/a")
        assertEquals("https://covers/a", MoodCovers(file) { now }.get(mood))
        assertEquals(null, MoodCovers(file) { now }.get(mood.copy(params = "y=")))
        now += 8L * 24 * 60 * 60 * 1000
        assertEquals(null, MoodCovers(file) { now }.get(mood))
    }

    @Test
    fun aPlaylistsCoverIsFourDifferentPicturesOrOne() {
        fun songs(vararg covers: String) = covers.mapIndexed { at, cover -> Track("$at", "t", "a", thumbnail = cover) }
        assertEquals(listOf("a", "b", "c", "d"), collageCovers(songs("a", "b", "", "b", "c", "d", "e")))
        // An album's songs all bring the same cover
        assertEquals(listOf("a"), collageCovers(songs("a", "a", "a", "a")))
        assertEquals(listOf("a"), collageCovers(songs("", "a", "b", "c")))
        assertEquals(emptyList<String>(), collageCovers(emptyList()))
    }

    @Test
    fun playlistsComeInTheChosenOrderWithPinnedOnesFirst() {
        fun playlist(name: String, created: Long, played: Long, pinned: Boolean = false) =
            UserPlaylist(name, name, 0, emptyList(), pinned, createdAtMs = created, playedAtMs = played)
        val all = listOf(playlist("Zen", 4, 50), playlist("Đi làm", 2, 0), playlist("ấm áp", 60, 0), playlist("Chill", 3, 40), playlist("Ghim", 0, 0, pinned = true))
        fun names(sort: PlaylistSort) = all.arranged(sort).map { it.name }
        assertEquals(listOf("Ghim", "ấm áp", "Zen", "Chill", "Đi làm"), names(PlaylistSort.RECENT))
        assertEquals(listOf("Ghim", "ấm áp", "Chill", "Đi làm", "Zen"), names(PlaylistSort.NAME))
        assertEquals(listOf("Ghim", "ấm áp", "Zen", "Chill", "Đi làm"), names(PlaylistSort.NEWEST))
    }

    @Test
    fun anOrderMadeByHandIgnoresPinsAndLeavesHiddenOnesInPlace() {
        fun playlist(id: String, position: Int, pinned: Boolean = false, created: Long = 0) =
            UserPlaylist(id, id, 0, emptyList(), pinned, createdAtMs = created, position = position)
        val all = listOf(playlist("a", 1, pinned = true), playlist("b", 0), playlist("new", -1, created = 5), playlist("newer", -1, created = 9))
        assertEquals(listOf("newer", "new", "b", "a"), all.arranged(PlaylistSort.OWN).map { it.id })
        assertEquals(listOf("3", "x", "1", "y", "2"), orderWith(listOf("1", "x", "2", "y", "3"), listOf("3", "1", "2")))
    }

    @Test
    fun aSavedAlbumOpensWithItsSongsWhenTheNetworkIsGone() = runTest {
        val core = FakeNatkiCoreClient()
        val vm = NatkiViewModel(core, background = testDispatcher)
        advanceUntilIdle()
        val song = Track("s", "Song", "Artist")
        val album = CollectionDetail("album", "Album", "Artist", "cover", CollectionKind.YT_ALBUM, listOf(song))
        vm.toggleSaved(album)
        advanceUntilIdle()
        val saved = vm.state.value.playlists.single()
        assertTrue(saved.isAlbum)

        core.collectionFails = true
        vm.pages.openPlaylist(saved)
        advanceUntilIdle()
        assertEquals(listOf(song), vm.pages.collection?.detail?.songs)
        assertEquals(CollectionKind.YT_ALBUM, vm.pages.collection?.detail?.kind)
        assertNull(vm.pages.collection?.error)

        vm.arrangePlaylists(listOf("album"))
        advanceUntilIdle()
        assertEquals(PlaylistSort.OWN, vm.state.value.playlistSort)
        vm.toggleSaved(album)
        advanceUntilIdle()
        assertTrue(vm.state.value.playlists.isEmpty())
    }

    @Test
    fun playingAPlaylistMovesItToTheFront() = runTest {
        val fake = FakeNatkiCoreClient()
        val vm = NatkiViewModel(fake, background = testDispatcher)
        vm.createPlaylist("first")
        vm.createPlaylist("second")
        advanceUntilIdle()
        val second = vm.state.value.playlists.first { it.name == "second" }
        vm.playlistPlayed(second.id)
        advanceUntilIdle()
        assertEquals("second", vm.state.value.playlists.arranged(PlaylistSort.RECENT).first().name)
    }

    @Test
    fun historyIsSplitAtMidnightWhereTheListenerIs() {
        val zone = java.time.ZoneId.of("Asia/Ho_Chi_Minh")
        fun at(day: Int, hour: Int) = java.time.LocalDateTime.of(2027, 1, day, hour, 0).atZone(zone).toInstant().toEpochMilli()
        fun play(id: String, day: Int, hour: Int) = PlayRecord(Track(id, id, "a"), at(day, hour))
        val plays = listOf(play("a", 20, 1), play("b", 20, 0), play("a", 20, 0), play("a", 19, 23), play("c", 18, 9), play("d", 14, 9), play("c", 13, 9))
        assertEquals(
            listOf(HistoryDay.TODAY to listOf("a", "b"), HistoryDay.YESTERDAY to listOf("a"), HistoryDay.THIS_WEEK to listOf("c", "d"), HistoryDay.EARLIER to listOf("c")),
            historyByDay(plays, at(20, 2), zone).map { (day, songs) -> day to songs.map { it.id } },
        )
        assertEquals(HistoryDay.TODAY, historyByDay(listOf(play("a", 21, 1)), at(20, 2), zone).single().first)
    }

    @Test
    fun suggestionsComeBackWithoutAskingAgainAndTheChoiceIsKept() = runTest {
        val fake = FakeNatkiCoreClient()
        val songs = listOf(Track("1", "Song", "a", explicit = true), Track("2", "AI cover", "b"), Track("3", "Other", "c"))
        fake.home = Result.success(listOf(HomeSection("s", "Shelf", songs.map { HomeItem.Song(it) })))
        val prefs = InMemoryPrefsStore()
        val vm = NatkiViewModel(fake, prefsStore = prefs, background = testDispatcher)
        advanceUntilIdle()
        fun shown() = vm.state.value.homeSections.flatMap { it.items }.map { (it as HomeItem.Song).track.id }
        assertEquals(listOf("1", "3"), shown())

        vm.setSuggestions(SuggestionFilter(hideExplicit = true, hideAi = true))
        advanceUntilIdle()
        assertEquals(listOf("3"), shown())

        fake.home = Result.failure(IOException("offline"))
        vm.setSuggestions(SuggestionFilter(hideExplicit = false, hideAi = false))
        advanceUntilIdle()
        assertEquals(listOf("1", "2", "3"), shown())
        vm.setLyricsPrefs(LyricsPrefs(LyricSize.LARGE, softLines = false))
        assertEquals(SuggestionFilter(hideExplicit = false, hideAi = false), prefs.load().suggestions)
        assertEquals(LyricsPrefs(LyricSize.LARGE, softLines = false), prefs.load().lyrics)
    }

    @Test
    fun homeThatFailsSaysSoInPlainWordsAndKeepsWhatItHad() = runTest {
        val fake = FakeNatkiCoreClient()
        fake.home = Result.failure(IOException("HTTP 403 for /youtubei/v1/browse"))
        val vm = NatkiViewModel(fake, background = testDispatcher)
        advanceUntilIdle()
        assertEquals("Check your connection and try again.", vm.state.value.homeError)
        assertEquals(null, vm.state.value.toast)

        val shelf = HomeSection("s", "Today", listOf(HomeItem.Song(Track(id = "a", title = "A", artist = "B"))))
        fake.home = Result.success(listOf(shelf))
        vm.refreshAll()
        advanceUntilIdle()
        assertEquals(null, vm.state.value.homeError)

        fake.home = Result.failure(IOException("HTTP 403 for /youtubei/v1/browse"))
        vm.refreshAll()
        advanceUntilIdle()
        assertEquals(listOf(shelf), vm.state.value.homeSections)
        assertEquals("Unable to load recommendations", vm.state.value.toast?.message)
    }

    @Test
    fun homeShowsWhatItHadAtOnceAndOnesOwnShelvesComeFirst() = runTest {
        fun shelf(id: String, reason: ShelfReason? = null) = HomeSection(id, id, listOf(HomeItem.Song(Track(id, id, "by $id"))), reason)
        fun NatkiViewModel.shelves() = state.value.homeSections.map { it.id }
        val fake = FakeNatkiCoreClient()
        fake.kept = KeptHome(listOf(shelf("mine", ShelfReason.MORE_LIKE)), yoursAgeMs = 60_000L, youtube = listOf(shelf("old")))
        fake.home = Result.failure(IOException("offline"))
        val vm = NatkiViewModel(fake, background = testDispatcher)
        advanceUntilIdle()
        assertEquals("Without a connection it is as it was", listOf("mine", "old"), vm.shelves())
        assertEquals("Nobody asked, so nobody is told", null, vm.state.value.toast)
        assertEquals("Shelves from a minute ago are not grown again", 0, fake.yoursAsked)

        fake.home = Result.success(listOf(shelf("new")))
        fake.yours = Result.failure(IOException("offline"))
        vm.refreshAll()
        advanceUntilIdle()
        assertEquals(1, fake.yoursAsked)
        assertEquals("Ones own stay when they can't be grown", listOf("mine", "new"), vm.shelves())
        assertEquals(null, vm.state.value.toast)

        fake.yours = Result.success(listOf(shelf("fresh", ShelfReason.YOUR_GENRE)))
        vm.refreshAll()
        advanceUntilIdle()
        assertEquals(listOf("fresh", "new"), vm.shelves())
    }

    @Test
    fun whatSomeoneDoesNotWantLeavesHomeAtOnce() = runTest {
        val fake = FakeNatkiCoreClient()
        val songs = listOf(Track("1", "One", "Ann, Bo"), Track("2", "Two", "Cy"), Track("3", "Three", "Di"))
        fake.home = Result.success(listOf(HomeSection("s", "s", songs.map { HomeItem.Song(it) } + HomeItem.Artist("a", "Bo", "", ""))))
        val personal = FakePersonalStore()
        val vm = NatkiViewModel(fake, personal = personal, background = testDispatcher)
        advanceUntilIdle()
        personal.setBlocked("bo", true)
        personal.setUnwanted(songs[1], true)
        advanceUntilIdle()
        assertEquals(listOf("song-3"), vm.state.value.homeSections.flatMap { it.items }.map { it.key })
        personal.setBlocked("Bo", false)
        advanceUntilIdle()
        assertEquals(3, vm.state.value.homeSections.single().items.size)
    }

    @Test
    fun followingHidingAndRenamingShowAtOnceAndCanBeTakenBack() = runTest {
        val vm = NatkiViewModel(FakeNatkiCoreClient(), personal = FakePersonalStore(), background = testDispatcher)
        val song = Track("1", "One", "Ann")
        vm.taste.setFollowing(FollowedArtist("a", "Ann"), true)
        vm.taste.setBlocked("Bo", true)
        vm.taste.rename(song, " First ", "Ann", null)
        advanceUntilIdle()
        val now = vm.state.value.personal
        assertTrue(now.isFollowing("a"))
        assertTrue(now.unwanted.hasArtist("bo"))
        assertEquals(song.copy(title = "First"), now.shown(song))
        // The artist is as YouTube has it, so a better name from there still comes through
        assertNull(now.edits.getValue("1").artist)

        vm.taste.setFollowing(FollowedArtist("a", "Ann"), false)
        advanceUntilIdle()
        assertFalse(vm.state.value.personal.isFollowing("a"))
        vm.state.value.toast?.onAction?.invoke()
        vm.taste.resetNames(song)
        advanceUntilIdle()
        assertTrue(vm.state.value.personal.isFollowing("a"))
        assertEquals(song, vm.state.value.personal.shown(song))
    }

    @Test
    fun aChosenVersionPlaysFromNowOnAndReplacesTheDownload() = runTest {
        val song = Track("1", "One", "Ann")
        val offline = FakeOfflineManager { AppPreferences() }
        val vm = NatkiViewModel(FakeNatkiCoreClient(), personal = FakePersonalStore(), offline = offline, background = testDispatcher)
        offline.songs.value = listOf(OfflineSong(song, OfflineStatus.READY, DownloadOrigin.MANUAL, 0L))
        var changes = 0
        val other = vm.taste.versions(song)!!.single()
        vm.taste.rename(song, "First", "Ann", null)
        vm.taste.useVersion(song, other.id) { changes++ }
        vm.taste.useVersion(song, other.id) { changes++ }
        advanceUntilIdle()
        assertEquals(1, changes)
        assertEquals(other.id, vm.state.value.personal.playId("1"))
        assertEquals(OfflineStatus.QUEUED, offline.songs.value.single().status)
        vm.taste.useVersion(song, song.id) { changes++ }
        advanceUntilIdle()
        assertEquals(2, changes)
        // Going back to the original leaves the name it was given
        assertEquals(SongEdit(title = "First"), vm.state.value.personal.edits["1"])
    }

    @Test
    fun aCardGivesAllOfItsSongsWithoutBeingOpened() = runTest {
        val fake = FakeNatkiCoreClient()
        val (one, two, three) = listOf("1", "2", "3").map { Track(it, it, "Ann") }
        fake.collection = CollectionDetail("PL1", "", "", "", CollectionKind.YT_PLAYLIST, listOf(one), more = "a")
        fake.morePages["a"] = MoreSongs(listOf(one, two), "b")
        fake.morePages["b"] = MoreSongs(listOf(three), "gone")
        val vm = NatkiViewModel(fake, background = testDispatcher)
        val first = vm.pages.peek(HomeItem.Collection(id = "PL1", kind = CollectionKind.YT_PLAYLIST, title = "Mix", subtitle = "", thumbnail = "cover"))!!
        assertEquals("Mix", first.title)
        var whole = first
        vm.pages.withAll(first) { whole = it }
        advanceUntilIdle()
        // The last page doesn't come, what did is not lost
        assertEquals(listOf(one, two, three), whole.songs)
        assertTrue(vm.pages.state.value.isEmpty())
    }

    @Test
    fun severalSongsGoWhereTheyAreSentTogether() = runTest {
        val vm = NatkiViewModel(FakeNatkiCoreClient(), background = testDispatcher)
        val songs = listOf("1", "2", "3").map { Track(it, it, "Ann") }
        val picks = SongPicks()
        picks.start(songs[0])
        picks.toggle(songs[2])
        picks.toggle(songs[1])
        picks.toggle(songs[2])
        assertEquals(listOf(songs[0], songs[1]), picks.songs)
        vm.toggleLike(songs[0])
        advanceUntilIdle()
        vm.likeAll(picks.songs)
        vm.createPlaylist("Trip", picks.songs)
        advanceUntilIdle()
        assertEquals(setOf("1", "2"), vm.state.value.likedIds)
        val playlist = vm.state.value.playlists.single { it.name == "Trip" }
        assertEquals(picks.songs, playlist.songs)
        vm.addTracksToPlaylist(playlist.id, songs)
        advanceUntilIdle()
        assertEquals("1 song added to the playlist", vm.state.value.toast?.message)
    }

    @Test
    fun ownSongsOfAnArtistAreFoundByAnyOfTheirNames() {
        val duet = Track("1", "One", "Ann, Bo")
        val solo = Track("2", "Two", "bo ")
        assertEquals(listOf(duet, solo), songsBy("Bo", listOf(duet, solo, duet, Track("3", "Three", "Bobby"))))
    }

    @Test
    fun downloadsSyncIntoStateAndSettingsAreSavedBeforeScheduling() = runTest {
        val track = Track(id = "t1", title = "Rain", artist = "Artist")
        val prefs = InMemoryPrefsStore()
        val offline = FakeOfflineManager(savedPrefs = prefs::load)
        val vm = NatkiViewModel(FakeNatkiCoreClient(), prefsStore = prefs, offline = offline, background = testDispatcher)
        advanceUntilIdle()

        vm.downloadTracks(listOf(track))
        advanceUntilIdle()
        assertEquals(listOf("t1"), vm.state.value.offlineSongs.map { it.track.id })
        assertEquals("Added to downloads", vm.state.value.toast?.message)

        vm.downloadTracks(listOf(track))
        advanceUntilIdle()
        assertEquals("Already downloaded", vm.state.value.toast?.message)

        vm.setSmartDownloads(SmartConfig(enabled = true, maxMb = 512))
        vm.setDownloadWifiOnly(false)
        // Workers read the stored settings, so they must already be current when scheduling happens
        assertEquals(SmartConfig(enabled = true, maxMb = 512), offline.prefsWhenApplied?.smartDownloads)
        assertEquals(false, offline.prefsWhenApplied?.downloadWifiOnly)

        for ((update, said) in listOf(
            SmartUpdate(3) to "3 new songs kept",
            SmartUpdate() to "No new songs to keep",
            SmartUpdate(isHeldUp = true) to "Couldn't download now, Natki will try again later",
            SmartUpdate(1, isHeldUp = true) to "1 new song kept",
        )) {
            offline.nextUpdate = update
            vm.updateSmartDownloads()
            advanceUntilIdle()
            assertEquals(said, vm.state.value.toast?.message)
        }

        vm.setDownloadsPaused(true)
        advanceUntilIdle()
        assertTrue(vm.state.value.downloadsPaused)
        vm.setDownloadsPaused(false)
        advanceUntilIdle()
        assertFalse(vm.state.value.downloadsPaused)

        vm.removeDownloads(setOf("t1"))
        advanceUntilIdle()
        assertTrue(vm.state.value.offlineSongs.isEmpty())
    }

    @Test
    fun theProfileIsKeptAndAnUnreadablePhotoLeavesTheOldOne() = runTest {
        val prefs = InMemoryPrefsStore()
        prefs.save(AppPreferences(profile = Profile(name = "An", photo = "old.jpg", cardNumber = "12345678901", joinedAtMs = 5L)))
        val forgotten = mutableListOf<String>()
        val avatars = object : AvatarStore {
            override suspend fun keep(photo: String): String? = null
            override suspend fun forget(path: String) { forgotten += path }
            override suspend fun keepPacked(photo: String): String? = null
        }
        val vm = NatkiViewModel(FakeNatkiCoreClient(), prefsStore = prefs, avatars = avatars, background = testDispatcher)
        advanceUntilIdle()

        vm.setProfileName("  " + "B".repeat(40) + " ")
        assertEquals("B".repeat(32), prefs.load().profile.name)
        assertEquals("The number stays when the name changes", "12345678901", prefs.load().profile.cardNumber)

        vm.setProfilePhoto("content://gone")
        advanceUntilIdle()
        assertEquals("old.jpg", vm.state.value.profile.photo)
        assertEquals(stringsFor(AppLanguage.EN).screens.profile.photoFailed, vm.state.value.toast?.message)
        assertTrue(forgotten.isEmpty())

        vm.setProfilePhoto(null)
        advanceUntilIdle()
        assertEquals("", prefs.load().profile.photo)
        assertEquals(listOf("old.jpg"), forgotten)
    }

    @Test
    fun longPlaylistFillsInAndAsksAgainOnlyForWhatIsMissing() = runTest {
        fun songs(ids: IntRange) = ids.map { Track(id = "s$it", title = "Song $it", artist = "Artist") }
        val fake = FakeNatkiCoreClient()
        fake.collection = CollectionDetail(
            "PL1", "Long", "Natki", "", CollectionKind.YT_PLAYLIST, songs(1..2), more = "p2",
        )
        fake.morePages["p2"] = MoreSongs(songs(1..4), "p3")
        val vm = NatkiViewModel(fake, background = testDispatcher)
        advanceUntilIdle()

        vm.pages.openCollection("PL1", CollectionKind.YT_PLAYLIST)
        advanceUntilIdle()
        assertEquals(songs(1..4), vm.pages.collection?.detail?.songs)
        assertEquals("p3", vm.pages.collection?.detail?.more)
        assertFalse(vm.pages.collection!!.isLoadingMore)

        fake.morePages["p3"] = MoreSongs(songs(5..5), null)
        vm.pages.retryRest()
        advanceUntilIdle()
        assertEquals(songs(1..5), vm.pages.collection?.detail?.songs)
        assertEquals(null, vm.pages.collection?.detail?.more)
    }

    @Test
    fun aPastedLinkFillsOnePlaylistAndSaysWhatIsMissing() = runTest {
        val wanted = (1..3).map { LinkedTrack("w$it", "Song $it", "Artist") }
        fun found(n: Int, sure: Boolean = true) = MatchStep.Found(Track("s$n", "Song $n", "Artist"), sure)
        val fake = FakeNatkiCoreClient()
        fake.link = LinkedList("spotify:1", "Road trip", wanted)
        fake.steps = flowOf(found(1), MatchStep.Waiting(3), MatchStep.Missing(wanted[1]), found(3, sure = false), MatchStep.Finished(true))
        val held = mutableListOf<String>()
        val vm = NatkiViewModel(fake, importer = LinkImporter(fake, this) { held += it }, background = testDispatcher)
        advanceUntilIdle()

        vm.search.submit("https://open.spotify.com/playlist/1")
        advanceUntilIdle()
        val result = vm.state.value.importLink.state
        assertEquals(ImportPhase.DONE, result.phase)
        assertEquals(listOf("https://open.spotify.com/playlist/1"), held)
        assertEquals(1 to 1, result.missing to result.doubtful)
        assertEquals(listOf("s1", "s3"), vm.state.value.playlists.single().songs.map { it.id })
        assertTrue(vm.search.state.value.recent.isEmpty())

        // The same link again adds to the same playlist, and stops early without losing what it found
        vm.closeImportLink()
        fake.steps = flowOf(found(1), found(2), MatchStep.Finished(false))
        vm.showImportLink("https://open.spotify.com/playlist/1")
        vm.startImport()
        advanceUntilIdle()
        assertEquals(ImportPhase.STOPPED, vm.state.value.importLink.state.phase)
        assertEquals(listOf("s1", "s3", "s2"), vm.state.value.playlists.single().songs.map { it.id })

        vm.showImportLink("hello")
        vm.startImport()
        assertTrue(vm.state.value.importLink.notALink)
    }

    private fun song(id: String) = Track(id, "Song $id", "Artist")

    @Test
    fun whatAnImportWasUnsureOfWaitsForADecision() = runTest {
        val wanted = (1..3).map { LinkedTrack("w$it", "Song $it", "Artist") }
        val fake = FakeNatkiCoreClient()
        fake.link = LinkedList("spotify:1", "Road trip", wanted)
        fake.steps = flowOf(MatchStep.Missing(wanted[0]), MatchStep.Found(song("2"), true), MatchStep.Found(song("3"), false), MatchStep.Finished(true))
        val vm = NatkiViewModel(fake, importer = LinkImporter(fake, this), background = testDispatcher)
        vm.search.submit("https://open.spotify.com/playlist/1")
        advanceUntilIdle()

        val list = vm.state.value.playlists.single().id
        val checks = vm.accounts.state.value.toCheck
        assertEquals(listOf(SongToCheck(wanted[0], null, list), SongToCheck(wanted[2], song("3"), list)), checks)

        // The one that was missing joins the playlist, the other one is replaced
        vm.accounts.openCheck()
        advanceUntilIdle()
        vm.accounts.chooseMatch(checks[0], vm.accounts.candidates(checks[0])!!.single())
        advanceUntilIdle()
        assertTrue(vm.accounts.state.value.isCheckOpen)
        vm.accounts.chooseMatch(checks[1], song("live"))
        advanceUntilIdle()
        assertEquals(setOf("2", "w1-other", "live"), vm.state.value.playlists.single().songs.mapTo(HashSet()) { it.id })
        assertTrue(vm.accounts.state.value.toCheck.isEmpty())
        // With nothing left there is nothing to look at
        assertFalse(vm.accounts.state.value.isCheckOpen)
    }

    @Test
    fun anAccountBringsTheChosenListsAndTakesThemOutAgain() = runTest {
        val fake = FakeNatkiCoreClient().apply {
            toggleLike(song("a"))
            steps = flowOf(MatchStep.Found(song("c"), true), MatchStep.Finished(true))
        }
        val service = FakeAccounts().apply {
            now = now.copy(lists = listOf(list("liked", isLiked = true), list("road"), list("unwanted")))
            songs["liked"] = Result.success(AccountSongs.Found(listOf(song("a"), song("b"))))
            songs["road"] = Result.success(AccountSongs.ToFind(listOf(LinkedTrack("w1", "Song c", "Artist"))))
        }
        val held = mutableListOf<String>()
        val vm = NatkiViewModel(fake, importer = LinkImporter(fake, this, service) { held += it }, background = testDispatcher, accountCalls = service)
        advanceUntilIdle()

        vm.accounts.open(MusicService.SPOTIFY)
        val session = vm.accounts.state.value.signingIn!!
        vm.accounts.signedIn(session)
        advanceUntilIdle()
        assertEquals(setOf("liked", "road", "unwanted"), vm.accounts.state.value.chosen)
        vm.accounts.choose("unwanted")
        vm.accounts.bring()
        advanceUntilIdle()

        assertEquals(listOf("account:SPOTIFY"), held)
        assertEquals(ImportPhase.DONE, vm.state.value.importLink.state.phase)
        assertEquals(2, vm.state.value.importLink.state.added)
        assertEquals(listOf("a", "b"), fake.likedSongs().map { it.id })
        assertEquals(listOf("List road"), vm.state.value.playlists.map { it.name })
        assertEquals(listOf("road"), service.known)
        assertEquals(null, vm.state.value.toast)

        // Nothing new there, so nothing is fetched and nothing is said
        vm.accounts.bring()
        advanceUntilIdle()
        assertEquals(0, vm.state.value.importLink.state.added)

        service.follows += listOf(FollowedArtist("UC1", "Before"), FollowedArtist("UC2", "Brought"))
        service.last = BroughtOver(liked = listOf("b"), created = vm.state.value.playlists.map { it.id }, followed = listOf("UC2"))
        vm.accounts.undo()
        advanceUntilIdle()
        assertEquals(listOf("a"), fake.likedSongs().map { it.id })
        assertTrue(vm.state.value.playlists.isEmpty())
        assertEquals(listOf("UC1"), service.follows.map { it.id })
        assertTrue(vm.accounts.state.value.wasUndone)
    }

    @Test
    fun aQuietImportLeavesWhatWasThrownAwayAndOnlySpeaksOfNews() = runTest {
        val fake = FakeNatkiCoreClient().apply { steps = flowOf(MatchStep.Found(song("c"), true), MatchStep.Finished(true)) }
        val service = FakeAccounts().apply {
            now = now.copy(isConnected = true, lists = listOf(list("gone").copy(playlistId = "pl-thrown-away")))
            songs["gone"] = Result.success(AccountSongs.ToFind(listOf(LinkedTrack("w1", "Song c", "Artist"))))
        }
        val held = mutableListOf<String>()
        val importer = LinkImporter(fake, this, service) { held += it }
        val vm = NatkiViewModel(fake, importer = importer, background = testDispatcher, accountCalls = service)
        advanceUntilIdle()

        importer.start(ImportSource.Account(MusicService.SPOTIFY, isQuiet = true))
        advanceUntilIdle()
        assertTrue(fake.playlists().isEmpty())
        assertTrue(held.isEmpty())
        assertEquals(null, vm.state.value.toast)

        // Asked for, it does come back, and one that is offline says so
        importer.start(ImportSource.Account(MusicService.SPOTIFY))
        advanceUntilIdle()
        assertEquals(1, fake.playlists().size)
        vm.state.value.toast!!.onAction!!.invoke()
        assertEquals(MusicService.SPOTIFY, vm.accounts.state.value.open)
        service.online = false
        importer.start(ImportSource.Account(MusicService.SPOTIFY))
        advanceUntilIdle()
        assertEquals(ImportPhase.FAILED, importer.state.value.phase)
    }

    @Test
    fun aPlaylistThatIsTheSameOneTakesTheSongsInsteadOfASecond() = runTest {
        val fake = FakeNatkiCoreClient()
        val mine = fake.createPlaylist("list Road ")
        fake.addSongsToPlaylist(mine.id, listOf(song("a"), song("b")))
        val other = fake.createPlaylist("List sun")
        fake.addSongsToPlaylist(other.id, listOf(song("x"), song("y")))
        val service = FakeAccounts().apply {
            now = now.copy(isConnected = true, lists = listOf(list("road"), list("sun")))
            songs["road"] = Result.success(AccountSongs.Found(listOf(song("a"), song("b"), song("c"))))
            songs["sun"] = Result.success(AccountSongs.Found(listOf(song("x"), song("p"), song("q"))))
        }
        LinkImporter(fake, this, service).start(ImportSource.Account(MusicService.SPOTIFY))
        advanceUntilIdle()
        assertEquals(3, fake.playlists().size)
        assertEquals(listOf("a", "b", "c"), fake.playlists().first { it.id == mine.id }.songs.map { it.id })
        assertEquals(BroughtOver(created = service.last!!.created, added = mapOf(mine.id to listOf("c"))), service.last)
        assertEquals(1, service.last!!.created.size)
        assertEquals(listOf("road", "sun"), service.covers)
    }

    @Test
    fun sameSongsWrittenInAnotherWayStillMakeTheSamePlaylist() {
        val rain = UserPlaylist("p", "Mưa", 2, listOf(song("1").copy(title = "Hôm nay (feat. Ai đó)"), song("2").copy(title = "Ngày mai")))
        val empty = UserPlaylist("e", "Mưa", 0, emptyList())
        assertEquals("p", listOf(empty, rain).alike("mưa", listOf("Hôm Nay", "Ngày mai - Remastered", "Mới"))?.id)
        assertEquals(null, listOf(empty, rain).alike("Mưa", listOf("Hôm nay", "Một", "Hai")))
        assertEquals(null, listOf(rain).alike("Nắng", listOf("Hôm nay", "Ngày mai")))
    }

    @Test
    fun followedArtistsComeOnceAndStopWhenYouTubeIsBusy() = runTest {
        val service = FakeAccounts().apply {
            now = now.copy(isConnected = true, lists = listOf(list("artists").copy(kind = ListKind.ARTISTS)))
            follows += FollowedArtist("UC1", "Here")
            artists += listOf(AccountArtist(null, "here", ""), AccountArtist(null, "new", ""), AccountArtist("UC1", "Other name", ""), AccountArtist("UC2", "Known", ""))
        }
        val importer = LinkImporter(FakeNatkiCoreClient(), this, service)
        importer.start(ImportSource.Account(MusicService.SPOTIFY))
        advanceUntilIdle()
        assertEquals(listOf("new"), service.lookedFor)
        assertEquals(listOf("UC1", "UC-new", "UC2"), service.follows.map { it.id })
        assertEquals(listOf("UC-new", "UC2"), service.last!!.followed)
        assertEquals(ImportPhase.DONE to 2, importer.state.value.run { phase to followed })

        service.artists.add(0, AccountArtist(null, "busy", ""))
        importer.start(ImportSource.Account(MusicService.SPOTIFY))
        advanceUntilIdle()
        assertEquals(ImportPhase.STOPPED, importer.state.value.phase)

        // Nobody asked, so nobody is looked up
        service.lookedFor.clear()
        importer.start(ImportSource.Account(MusicService.SPOTIFY, isQuiet = true))
        advanceUntilIdle()
        assertTrue(service.lookedFor.isEmpty())
    }

    @Test
    fun aSignInFromTheComputerIsSaidOnceAndLeadsToItsPage() = runTest {
        val synced = MutableSharedFlow<LibraryChanges>()
        val vm = NatkiViewModel(FakeNatkiCoreClient(), background = testDispatcher, synced = synced, accountCalls = FakeAccounts().apply { now = now.copy(isConnected = true) })
        advanceUntilIdle()
        synced.emit(LibraryChanges())
        advanceUntilIdle()
        assertEquals(null, vm.state.value.toast)
        synced.emit(LibraryChanges(signedIn = listOf(MusicService.SPOTIFY, MusicService.YOUTUBE_MUSIC)))
        runCurrent()
        val toast = vm.state.value.toast!!
        assertTrue("Spotify, YouTube Music" in toast.message)
        toast.onAction!!()
        assertEquals(MusicService.SPOTIFY, vm.accounts.state.value.open)
    }

    @Test
    fun songsLeftOutOfAListCountOnceItIsClosed() = runTest {
        val service = FakeAccounts().apply {
            now = now.copy(isConnected = true, lists = listOf(list("road")))
            songs["road"] = Result.success(AccountSongs.Found(listOf(song("a"), song("b"))))
            leftOut += "a"
        }
        val vm = NatkiViewModel(FakeNatkiCoreClient(), background = testDispatcher, accountCalls = service)
        advanceUntilIdle()
        vm.accounts.open(MusicService.SPOTIFY)
        vm.accounts.openList(service.now.lists.single())
        advanceUntilIdle()
        assertEquals(setOf("a"), vm.accounts.state.value.leftOut)
        vm.accounts.chooseSong("a")
        vm.accounts.chooseSong("b")
        assertEquals(setOf("a"), service.leftOut)
        vm.accounts.closeList()
        advanceUntilIdle()
        assertEquals(setOf("b"), service.leftOut)
        assertEquals(null, vm.accounts.state.value.openList)
    }

    @Test
    fun aListThatDoesNotLoadIsCountedAndTheRestStillComes() = runTest {
        val fake = FakeNatkiCoreClient()
        val service = FakeAccounts().apply {
            now = now.copy(isConnected = true, lists = listOf(list("broken"), list("fine")))
            songs["broken"] = Result.failure(IOException("HTTP 500"))
            songs["fine"] = Result.success(AccountSongs.Found(listOf(song("a"))))
        }
        val importer = LinkImporter(fake, this, service)
        importer.start(ImportSource.Account(MusicService.SPOTIFY))
        advanceUntilIdle()
        assertEquals(ImportPhase.DONE, importer.state.value.phase)
        assertEquals(1 to 1, importer.state.value.run { unread to added })
        assertEquals(listOf("fine"), service.known)
    }

    @Test
    fun anImportStartsAgainFromWhatWasWrittenDown() {
        listOf(ImportSource.Link("https://open.spotify.com/playlist/1"), ImportSource.Account(MusicService.YOUTUBE_MUSIC)).forEach {
            assertEquals(it, ImportSource.read(it.written()))
        }
    }

    @Test
    fun aSignInPageSeesABrowserAndNotAnApp() {
        val phone = "Mozilla/5.0 (Linux; Android 15; Phone Build/AP3A; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/140.0.0.0 Mobile Safari/537.36"
        assertEquals("Mozilla/5.0 (Linux; Android 15; Phone Build/AP3A) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile Safari/537.36", browserAgent(phone))
        assertEquals("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36", desktopAgent(phone))
    }

    @Test
    fun aHiddenImportThatWasFrozenSaysSoOnce() = runTest {
        val fake = FakeNatkiCoreClient()
        fake.link = LinkedList("spotify:1", "Road trip", listOf(LinkedTrack("w1", "Song 1", "Artist")))
        val steps = MutableSharedFlow<MatchStep>()
        fake.steps = steps
        val importer = LinkImporter(fake, backgroundScope)
        val vm = NatkiViewModel(fake, importer = importer, background = testDispatcher)
        importer.heldBack()
        assertFalse(importer.state.value.heldBack)

        vm.showImportLink("https://open.spotify.com/playlist/1")
        vm.startImport()
        vm.closeImportLink()
        runCurrent()
        importer.heldBack()
        runCurrent()
        assertTrue(vm.state.value.importLink.state.heldBack)
        val toast = vm.state.value.toast!!
        assertEquals(stringsFor(vm.state.value.language).importLink.heldBack, toast.message)
        toast.onAction!!.invoke()
        assertTrue(vm.state.value.importLink.visible)
    }

    @Test
    fun playlistCreateRenamePinReorderAndDeleteSyncOpenCollection() = runTest {
        val t1 = Track(id = "t1", title = "Rain", artist = "Artist")
        val t2 = Track(id = "t2", title = "Sun", artist = "Artist")
        val fake = FakeNatkiCoreClient()
        val vm = NatkiViewModel(fake, background = testDispatcher)
        advanceUntilIdle()

        vm.createPlaylist("Focus")
        advanceUntilIdle()
        val pl = vm.state.value.playlists.first()
        vm.pages.openPlaylist(pl)

        vm.addTrackToPlaylist(pl.id, t1)
        vm.addTrackToPlaylist(pl.id, t2)
        advanceUntilIdle()
        assertEquals(2, vm.pages.collection?.detail?.songs?.size)

        vm.moveTrackInPlaylist(pl.id, 1, 0)
        vm.renamePlaylist(pl.id, "Deep Focus")
        vm.togglePinPlaylist(pl.id)
        advanceUntilIdle()

        assertEquals("Deep Focus", vm.pages.collection?.detail?.title)
        assertTrue(vm.pages.collection?.detail?.isPinned == true)
        assertEquals("t2", vm.pages.collection?.detail?.songs?.first()?.id)

        vm.removeTrackFromPlaylist(pl.id, "t2")
        advanceUntilIdle()
        assertEquals(1, vm.pages.collection?.detail?.songs?.size)

        vm.deletePlaylist(pl.id, everywhere = false)
        advanceUntilIdle()
        assertTrue(vm.state.value.playlists.isEmpty())
        assertEquals(listOf("Deep Focus"), vm.state.value.deletedPlaylists.map { it.name })

        vm.state.value.toast?.onAction?.invoke()
        advanceUntilIdle()
        assertEquals(listOf("Deep Focus"), vm.state.value.playlists.map { it.name })
        assertTrue(vm.state.value.deletedPlaylists.isEmpty())
    }

    @Test
    fun duplicatePlaylistAddAndSaveQueueAsPlaylistWorkCorrectly() = runTest {
        val t1 = Track(id = "t1", title = "Đêm Mưa", artist = "An, Binh")
        val t1Dup = Track(id = "t1-alt", title = "Dem Mua", artist = "An")
        val t2 = Track(id = "t2", title = "Sunrise", artist = "Kai")
        val fake = FakeNatkiCoreClient()
        val vm = NatkiViewModel(fake, background = testDispatcher)
        advanceUntilIdle()

        vm.createPlaylist("Mix")
        advanceUntilIdle()
        val pl = vm.state.value.playlists.first()

        vm.addTrackToPlaylist(pl.id, t1)
        advanceUntilIdle()
        assertEquals("Added to playlist", vm.state.value.toast?.message)

        vm.addTrackToPlaylist(pl.id, t1Dup)
        advanceUntilIdle()
        assertEquals("Already in playlist", vm.state.value.toast?.message)
        assertEquals(1, vm.state.value.playlists.first().songCount)

        vm.saveQueueAsPlaylist("Saved Queue", listOf(t1, t1Dup, t2))
        advanceUntilIdle()
        val saved = vm.state.value.playlists.first { it.name == "Saved Queue" }
        assertEquals(2, saved.songCount)
        assertEquals("Saved 2 songs to \"Saved Queue\"", vm.state.value.toast?.message)
    }

    @Test
    fun hintsComeOneAfterTheOtherAndNeverAgain() = runTest {
        val prefs = InMemoryPrefsStore()
        val vm = NatkiViewModel(FakeNatkiCoreClient(), prefsStore = prefs, background = testDispatcher)
        assertEquals(PlayerHint.LYRICS, vm.state.value.playerHint)
        vm.learn(PlayerHint.LYRICS)
        assertEquals(PlayerHint.QUEUE, vm.state.value.playerHint)
        vm.learn(PlayerHint.QUEUE)
        val later = NatkiViewModel(FakeNatkiCoreClient(), prefsStore = prefs, background = testDispatcher)
        assertEquals(listOf(null, null), listOf(vm, later).map { it.state.value.playerHint })
    }

    @Test
    fun theFirstRunGoesOnWhereItWasAndIsNeverShownAgain() = runTest {
        val prefs = InMemoryPrefsStore()
        fun open() = NatkiViewModel(FakeNatkiCoreClient(), prefsStore = prefs, background = testDispatcher)
        val first = open()
        advanceUntilIdle()
        assertEquals(Guide.Tour(GuideStep.HELLO), first.state.value.guide)
        first.goInGuide(Guide.Tour(GuideStep.NAME))

        val second = open()
        advanceUntilIdle()
        assertEquals(Guide.Tour(GuideStep.NAME), second.state.value.guide)
        second.closeGuide(isOver = false)
        assertEquals("It's in Settings, under How to use Natki", second.state.value.toast?.message)

        val third = open()
        advanceUntilIdle()
        assertNull(third.state.value.guide)
        // Seen again by choice, it is not kept and nobody is told where it is
        third.goInGuide(Guide.Tour(GuideStep.LOOK))
        third.closeGuide(isOver = false)
        assertNull(third.state.value.toast)
        assertEquals(GuideProgress.DONE, prefs.saved.guideAt)
    }

    @Test
    fun whoeverHasMusicAlreadyIsLeftAlone() = runTest {
        val prefs = InMemoryPrefsStore()
        val fake = FakeNatkiCoreClient().apply { toggleLike(Track("1", "Here before", "Artist", "")) }
        val vm = NatkiViewModel(fake, prefsStore = prefs, background = testDispatcher)
        advanceUntilIdle()
        assertNull(vm.state.value.guide)
        assertTrue(vm.state.value.isGuideDecided)
        assertEquals(GuideProgress.DONE, prefs.saved.guideAt)
    }

    @Test
    fun sourcesChangedInARowAskAgainOnceForTheSongThatIsShown() = runTest {
        val fake = FakeNatkiCoreClient()
        val prefs = InMemoryPrefsStore()
        val vm = NatkiViewModel(fake, prefsStore = prefs, background = testDispatcher)
        val shown = Track("1", "Shown", "Artist", "")
        vm.loadLyricsFor(shown)
        advanceUntilIdle()
        assertEquals(1, fake.lyricsAsked)

        val off = LyricSources(off = setOf("A", "B"), inOrder = true)
        vm.setLyricsPrefs(LyricsPrefs(sources = LyricSources(off = setOf("A"))))
        vm.setLyricsPrefs(LyricsPrefs(sources = off))
        advanceUntilIdle()
        assertEquals(listOf(off), fake.sourceChanges)
        assertEquals(2, fake.lyricsAsked)
        assertEquals(off, prefs.load().lyrics.sources)

        vm.setLyricsPrefs(LyricsPrefs(LyricSize.LARGE, sources = off))
        vm.saveCustomLyrics(Track("2", "Gone by", "Artist", ""), "words")
        advanceUntilIdle()
        assertEquals("Neither the size nor another song's words touch what is shown", 2, fake.lyricsAsked)
        assertEquals("1", vm.state.value.lyricsTrackId)
    }

    @Test
    fun selectLyricsProviderAndImportUrlUpdateState() = runTest {
        val track = Track(id = "song-1", title = "Track", artist = "Artist")
        val fake = FakeNatkiCoreClient()
        val vm = NatkiViewModel(fake, background = testDispatcher)
        advanceUntilIdle()

        vm.selectLyricsProvider(track, "LyricsPlus")
        advanceUntilIdle()
        assertEquals("LyricsPlus", vm.state.value.lyricsPreferredProvider)
        assertEquals("LyricsPlus", fake.lastLyricsProvider)

        vm.importLyricsFromUrl(track, "ftp://invalid")
        advanceUntilIdle()
        assertEquals("Enter a valid HTTP or HTTPS URL.", vm.state.value.toast?.message)

        vm.importLyricsFromUrl(track, "https://example.com/song.lrc")
        advanceUntilIdle()
        assertEquals("https://example.com/song.lrc", fake.lastImportedLyricsUrl)
        assertEquals("Custom lyrics saved", vm.state.value.toast?.message)
    }

    @Test
    fun preferencesLanguageZenAndIpFamilyPersist() = runTest {
        val prefs = InMemoryPrefsStore()
        val fake = FakeNatkiCoreClient()
        val vm = NatkiViewModel(fake, prefsStore = prefs, installedVersion = "beta-0.7", background = testDispatcher)
        advanceUntilIdle()

        vm.setLanguage(AppLanguage.VI)
        vm.setIpFamily(IpFamilyMode.V4)
        vm.setCoverAccentEnabled(true)
        vm.setReduceMotion(true)
        vm.setHomeZenMode(true)
        advanceUntilIdle()

        assertEquals(AppLanguage.VI, vm.state.value.language)
        assertEquals(IpFamilyMode.V4, vm.state.value.ipFamily)
        assertTrue(vm.state.value.homeZenMode)
        assertTrue(prefs.saved.coverAccentEnabled)
        assertTrue(prefs.saved.reduceMotion)
        assertTrue(prefs.saved.homeZenMode)
    }

    @Test
    fun checkForUpdatesPublishesAvailableBetaRelease() = runTest {
        val expected = AvailableUpdate(
            tagName = "beta-0.7",
            title = "Natki Mobile beta-0.7",
            notes = "Pure Kotlin core",
            apkName = "Natki-Mobile-beta-0.7.apk",
            apkUrl = "https://example.com/beta-0.7.apk",
            apkSizeBytes = 14_000_000L,
            sha256Url = "https://example.com/SHA256SUMS.txt",
        )
        val fakeUpdater = object : AppUpdater {
            override suspend fun checkForUpdate(
                currentVersion: String,
                includeBeta: Boolean,
            ): Result<AvailableUpdate?> = Result.success(expected)

            override suspend fun downloadAndVerify(
                update: AvailableUpdate,
                onProgress: (Float) -> Unit,
            ): Result<File> = Result.failure(UnsupportedOperationException("Not used in JVM unit test"))
        }

        val vm = NatkiViewModel(FakeNatkiCoreClient(), fakeUpdater, installedVersion = "beta-0.6", background = testDispatcher)
        advanceUntilIdle()

        assertEquals("beta-0.7", vm.state.value.update.availableUpdate?.tagName)
        assertEquals("beta-0.6", vm.state.value.version)
    }

    private class InMemoryPrefsStore : NatkiPrefsStore {
        var saved = AppPreferences()
        override fun load(): AppPreferences = saved
        override fun save(prefs: AppPreferences) {
            saved = prefs
        }
    }

    /** A service with two lists: what is liked, whose songs it names itself, and a playlist that has to be looked for. */
    private class FakeAccounts : AccountCalls {
        var now = MusicAccount(MusicService.SPOTIFY)
        var online = true
        val songs = mutableMapOf<String, Result<AccountSongs>>()
        val known = mutableListOf<String>()
        var last: BroughtOver? = null

        fun list(id: String, isLiked: Boolean = false) =
            AccountList(id, "spotify:$id", if (isLiked) "" else "List $id", "", 2, if (isLiked) ListKind.LIKED else ListKind.PLAYLIST, isChosen = true, playlistId = null, isNew = true)

        fun session() = object : SignInSession {
            override val service = MusicService.SPOTIFY
            override val startUrl = "https://accounts.spotify.com/login"
            override val script = ""
            override val playerOrigin = "https://open.spotify.com"
            override fun heard(message: String) = Unit
            override fun cookiesWanted() = emptyList<String>()
            override fun look(url: String, cookies: List<String>, open: (String) -> Unit) = SignInNext.WAIT
        }

        override fun beginSignIn(service: MusicService): SignInSession = session()
        override suspend fun signIn(session: SignInSession): Result<MusicAccount> {
            now = now.copy(isConnected = true, name = "Listener")
            return Result.success(now)
        }
        override suspend fun signOut(service: MusicService) {
            now = MusicAccount(service)
        }
        override suspend fun account(service: MusicService) = if (service == now.service) now else MusicAccount(service)
        override suspend fun refreshAccount(service: MusicService) = if (online) Result.success(now) else Result.failure(IOException("offline"))
        override suspend fun chooseLists(service: MusicService, ids: Set<String>) {
            now = now.copy(lists = now.lists.map { it.copy(isChosen = it.id in ids) })
        }
        override suspend fun setAutoImport(service: MusicService, isOn: Boolean) {
            now = now.copy(autoImport = isOn)
        }
        override suspend fun isImportDue(service: MusicService) = false
        override suspend fun accountSongs(service: MusicService, list: String) = songs.getValue(list)
        val leftOut = mutableSetOf<String>()
        override suspend fun listSongs(service: MusicService, list: String): Result<List<AccountSong>> =
            songs.getValue(list).map { found -> (found as AccountSongs.Found).songs.map { AccountSong(it.id, it.title, it.artist, "", it.id in leftOut) } }
        override suspend fun leaveOut(service: MusicService, list: String, out: Set<String>, back: Set<String>) {
            leftOut += out
            leftOut -= back
        }
        val artists = mutableListOf<AccountArtist>()
        val lookedFor = mutableListOf<String>()
        override suspend fun accountArtists(service: MusicService) = Result.success(artists.toList())
        override suspend fun findArtist(artist: AccountArtist, step: Int): Result<AccountArtist?> {
            lookedFor += artist.name
            return if (artist.name == "busy") Result.failure(IOException("bot")) else Result.success(artist.copy(id = "UC-${artist.name}"))
        }
        val follows = mutableListOf<FollowedArtist>()
        override suspend fun followed(): List<FollowedArtist> = follows.toList()
        override suspend fun follow(artist: FollowedArtist) {
            follows += artist
        }
        override suspend fun unfollow(ids: List<String>) {
            follows.removeAll { it.id in ids }
        }
        val covers = mutableListOf<String>()
        override suspend fun bringCover(list: AccountList, playlistId: String): Boolean = covers.add(list.id)
        var playsSignedIn = false
        override suspend fun playWithAccount(isOn: Boolean) {
            playsSignedIn = isOn
        }
        override suspend fun listBrought(service: MusicService, list: String, playlistId: String) {
            known += list
            now = now.copy(lists = now.lists.map { if (it.id == list) it.copy(playlistId = playlistId, isNew = false) else it })
        }
        override suspend fun importEnded(service: MusicService, brought: BroughtOver) {
            last = brought
            now = now.copy(canUndo = brought != BroughtOver())
        }
        override suspend fun takeBack(service: MusicService): BroughtOver? = last.also {
            last = null
            now = now.copy(canUndo = false)
        }
    }

    private class FakeNatkiCoreClient(
        private val searchPool: List<Track> = emptyList(),
    ) : NatkiCoreClient {
        var collection: CollectionDetail? = null
        var collectionFails = false
        val morePages = mutableMapOf<String, MoreSongs>()
        var link: LinkedList? = null
        var steps: Flow<MatchStep> = emptyFlow()
        private val imported = mutableMapOf<String, String>()
        private val liked = linkedMapOf<String, Track>()
        private val recent = mutableListOf<Track>()
        private val storedPlaylists = linkedMapOf<String, UserPlaylist>()
        private val searches = mutableListOf<String>()
        private var nextId = 1
        var lastIpFamily: IpFamilyMode = IpFamilyMode.AUTO
        var lastLyricsProvider: String? = null
        var lyricsAsked = 0
        val sourceChanges = mutableListOf<LyricSources>()
        var lastImportedLyricsUrl: String? = null

        override suspend fun appVersion(): String = "beta-0.8"
        override suspend fun coreVersion(): String = "natki-core"
        override suspend fun setIpFamily(mode: IpFamilyMode): Result<Unit> {
            lastIpFamily = mode
            return Result.success(Unit)
        }
        override suspend fun forgetStream(videoId: String) = Unit
        override suspend fun songVideo(track: Track, sharp: Boolean): Result<SongVideo?> = Result.success(null)
        override suspend fun movingCover(track: Track, sharp: Boolean): Result<SongVideo?> = Result.success(null)
        override suspend fun forgetVideo(videoId: String) = Unit
        override suspend fun radio(videoId: String): Result<List<Track>> = Result.success(emptyList())
        var credits: SongCredits? = null
        override suspend fun songCredits(songId: String): Result<SongCredits> = credits?.let { Result.success(it) } ?: Result.failure(IOException("offline"))
        override suspend fun artist(id: String): Result<ArtistDetail> = Result.success(ArtistDetail("Artist $id", "", "", "", null, null, emptyList()))
        override suspend fun mix(mix: Mix): Result<List<Track>> = Result.success(emptyList())
        override fun songInfo(track: Track): Flow<SongInfo> = emptyFlow()
        override fun looksAiMade(title: String, by: String): Boolean = title.contains("AI cover")
        override suspend fun currentIpFamily(): String = lastIpFamily.name
        override suspend fun resetYouTubeSession() = Unit
        override suspend fun classifyStreamError(rawError: String): StreamErrorInfo =
            StreamErrorInfo(StreamErrorKindUi.OTHER, rawError)
        override suspend fun extractCoverPalette(url: String): CoverPalette? = null
        var home: Result<List<HomeSection>> = Result.success(emptyList())
        override suspend fun homeFeed(): Result<List<HomeSection>> = home
        var kept = KeptHome()
        var yours: Result<List<HomeSection>> = Result.success(emptyList())
        var yoursAsked = 0
        override suspend fun keptHome(): KeptHome = kept
        override suspend fun homeForYou(): Result<List<HomeSection>> {
            yoursAsked += 1
            return yours
        }

        val asked = mutableListOf<String>()
        var further: Result<FoundItems> = Result.failure(IOException("offline"))

        override suspend fun search(query: String, scope: SearchScope): Result<FoundItems> {
            asked += "$scope $query"
            if (query == "offline") return Result.failure(IOException("HTTP 500"))
            return Result.success(FoundItems(searchPool.filter { it.title.contains(query, ignoreCase = true) }.map { HomeItem.Song(it) }, more = "page 2"))
        }

        override suspend fun searchMore(token: String): Result<FoundItems> = further

        override suspend fun searchHints(typed: String): Result<SearchHints> {
            asked += "hints $typed"
            return Result.success(SearchHints(listOf("$typed remix"), emptyList()))
        }

        override suspend fun moods(): Result<List<MoodGroup>> = Result.success(emptyList())

        override suspend fun moodItems(mood: Mood): Result<List<HomeItem>> {
            asked += "mood ${mood.title}"
            return Result.success(listOf("top", mood.title).map { HomeItem.Collection(it, it, "", "https://covers/$it", CollectionKind.YT_PLAYLIST) })
        }

        val savedCovers = mutableMapOf<String, String>()
        override suspend fun savedMoodCover(mood: Mood): String? = savedCovers[mood.title]
        override suspend fun saveMoodCover(mood: Mood, url: String) {
            savedCovers[mood.title] = url
        }

        override suspend fun fetchCollection(id: String, kind: CollectionKind): Result<CollectionDetail> =
            if (collectionFails) Result.failure(IOException("offline")) else Result.success(collection ?: CollectionDetail(id, "Test", "", "", kind, emptyList()))

        override fun isOtherServiceLink(text: String) = text.startsWith("https://open.spotify.com/")

        override suspend fun openLink(url: String): Result<LinkedList> =
            link?.let { Result.success(it) } ?: Result.failure(IOException("private"))

        override fun findLinkedSongs(tracks: List<LinkedTrack>): Flow<MatchStep> = steps

        override suspend fun importedPlaylist(key: String, name: String, alike: String?): UserPlaylist {
            playlists().firstOrNull { it.id == alike }?.let { return it }
            val id = imported.getOrPut(key) { createPlaylist(name).id }
            return playlists().first { it.id == id }
        }

        override val onPhone = MutableStateFlow(PhoneLibrary())
        override suspend fun lookOnPhone() = Unit
        var toCheck = emptyList<SongToCheck>()
        override suspend fun candidates(track: LinkedTrack): Result<List<Track>> = Result.success(listOf(Track("${track.id}-other", track.title, track.artist)))
        override suspend fun songsToCheck(): List<SongToCheck> = toCheck
        override suspend fun noteUnsure(listId: String, asked: List<LinkedTrack>, unsure: List<SongToCheck>) {
            val decided = asked.mapTo(HashSet()) { it.id }
            toCheck = toCheck.filterNot { it.listId == listId && it.wanted.id in decided } + unsure.map { it.copy(listId = listId) }
        }
        override suspend fun chooseMatch(check: SongToCheck, song: Track) {
            toCheck = toCheck.filterNot { it.key == check.key }
            check.found?.let { removeSongFromPlaylist(check.listId, it.id) }
            addSongsToPlaylist(check.listId, listOf(song))
        }
        override suspend fun forgetSongsToCheck() {
            toCheck = emptyList()
        }

        override suspend fun moreSongs(token: String): Result<MoreSongs> =
            morePages[token]?.let { Result.success(it) } ?: Result.failure(IOException("offline"))

        override suspend fun versions(track: Track): Result<List<Track>> = Result.success(listOf(Track("${track.id}-live", track.title, track.artist)))
        override suspend fun resolveStream(track: Track, highQuality: Boolean): Result<ResolvedStream> =
            Result.failure(UnsupportedOperationException("Not needed in JVM unit test"))

        override suspend fun getLyrics(track: Track, preferredProvider: String?): Result<LyricsData?> {
            lastLyricsProvider = preferredProvider
            lyricsAsked++
            return Result.success(null)
        }

        override fun lyricsSources(): List<String> = listOf("LrcLib", "Custom")
        override suspend fun setLyricsSources(sources: LyricSources) {
            sourceChanges += sources
        }

        override suspend fun importLyricsFromUrl(songId: String, url: String): Result<Unit> {
            lastImportedLyricsUrl = url
            return Result.success(Unit)
        }

        override suspend fun saveCustomLyrics(songId: String, rawText: String) = Unit
        override suspend fun updateLyricsOffset(songId: String, offsetMs: Long) = Unit
        override suspend fun clearCustomLyrics(songId: String) = Unit

        var failsToSave = false

        override suspend fun toggleLike(track: Track): Boolean {
            if (failsToSave) throw IOException(NO_ROOM)
            return if (liked.containsKey(track.id)) {
                liked.remove(track.id)
                false
            } else {
                liked[track.id] = track
                true
            }
        }

        override suspend fun likeSongs(tracks: List<Track>, newestAtMs: Long): List<String> =
            tracks.filter { it.id !in liked }.onEach { liked[it.id] = it }.map { it.id }

        override suspend fun unlikeSongs(ids: List<String>) = ids.forEach(liked::remove)

        override suspend fun isLiked(songId: String): Boolean = liked.containsKey(songId)
        override fun likes(songId: String): Flow<Boolean> = flowOf(liked.containsKey(songId))
        override suspend fun likedSongs(): List<Track> = liked.values.toList()
        override suspend fun recordPlay(track: Track): Long {
            recent.add(0, track)
            return 0L
        }
        override suspend fun recordListen(track: Track, startedAtMs: Long, listenedMs: Long, reachedEnd: Boolean) = Unit
        override suspend fun listens(): List<PlayRecord> = emptyList()
        override suspend fun history(limit: Int): List<PlayRecord> = recent.take(limit).map { PlayRecord(it, 0L) }
        override suspend fun recentSongs(limit: Int): List<Track> = recent.take(limit)
        override suspend fun playlists(): List<UserPlaylist> = storedPlaylists.values.toList()

        override suspend fun createPlaylist(name: String): UserPlaylist {
            val id = "pl-${nextId++}"
            val pl = UserPlaylist(id = id, name = name, songCount = 0, songs = emptyList())
            storedPlaylists[id] = pl
            return pl
        }

        override suspend fun renamePlaylist(playlistId: String, newName: String) {
            storedPlaylists[playlistId]?.let { storedPlaylists[playlistId] = it.copy(name = newName) }
        }

        override suspend fun togglePinPlaylist(playlistId: String): Boolean {
            val existing = storedPlaylists[playlistId] ?: return false
            val next = !existing.isPinned
            storedPlaylists[playlistId] = existing.copy(isPinned = next)
            return next
        }

        override suspend fun playlistPlayed(playlistId: String) {
            storedPlaylists[playlistId]?.let { storedPlaylists[playlistId] = it.copy(playedAtMs = 9_000L) }
        }

        override suspend fun addSongToPlaylist(playlistId: String, track: Track): Boolean =
            addSongsToPlaylist(playlistId, listOf(track)) > 0

        override suspend fun addSongsToPlaylist(playlistId: String, tracks: List<Track>): Int {
            val existing = storedPlaylists[playlistId] ?: return 0
            val nextSongs = existing.songs.toMutableList()
            var added = 0
            for (track in tracks) {
                val key = app.natki.mobile.core.TextFold.normalizeVi(track.title) +
                    "|" +
                    app.natki.mobile.core.TextFold.normalizeVi(
                        track.artist.split(',', '&').firstOrNull().orEmpty(),
                    )
                val dup = nextSongs.any { s ->
                    s.id == track.id ||
                        (app.natki.mobile.core.TextFold.normalizeVi(s.title) +
                            "|" +
                            app.natki.mobile.core.TextFold.normalizeVi(
                                s.artist.split(',', '&').firstOrNull().orEmpty(),
                            )) == key
                }
                if (!dup) {
                    nextSongs.add(track)
                    added += 1
                }
            }
            storedPlaylists[playlistId] = existing.copy(songCount = nextSongs.size, songs = nextSongs)
            return added
        }

        override suspend fun removeSongFromPlaylist(playlistId: String, songId: String) {
            val existing = storedPlaylists[playlistId] ?: return
            val songs = existing.songs.filterNot { it.id == songId }
            storedPlaylists[playlistId] = existing.copy(songCount = songs.size, songs = songs)
        }

        override suspend fun moveSongInPlaylist(playlistId: String, fromIndex: Int, toIndex: Int) {
            val existing = storedPlaylists[playlistId] ?: return
            val list = existing.songs.toMutableList()
            val item = list.removeAt(fromIndex)
            list.add(toIndex, item)
            storedPlaylists[playlistId] = existing.copy(songs = list)
        }

        override suspend fun saveCollection(detail: CollectionDetail) {
            val before = storedPlaylists[detail.id] ?: UserPlaylist(detail.id, detail.title, 0, emptyList())
            storedPlaylists[detail.id] = before.copy(
                name = detail.title,
                songCount = detail.songs.size,
                songs = detail.songs,
                saved = SavedCollection(detail.kind, detail.subtitle, detail.thumbnail),
            )
        }

        override suspend fun arrangePlaylists(ids: List<String>) =
            ids.forEachIndexed { at, id -> storedPlaylists[id]?.let { storedPlaylists[id] = it.copy(position = at) } }

        private val deleted = LinkedHashMap<String, UserPlaylist>()
        override suspend fun deletePlaylist(playlistId: String, everywhere: Boolean) {
            storedPlaylists.remove(playlistId)?.let { deleted[playlistId] = it }
        }
        override suspend fun deletedPlaylists(): List<UserPlaylist> = deleted.values.toList()
        override suspend fun restorePlaylist(playlistId: String) {
            deleted.remove(playlistId)?.let { storedPlaylists[playlistId] = it }
        }

        override suspend fun recentSearches(limit: Int): List<String> = searches.take(limit)
        override suspend fun recordSearch(query: String) {
            searches.remove(query)
            searches.add(0, query)
        }
        override suspend fun removeSearch(query: String) {
            searches.remove(query)
        }
        override suspend fun clearSearches() {
            searches.clear()
        }
    }

    private class FakeOfflineManager(private val savedPrefs: () -> AppPreferences) : OfflineManager {
        override val songs = MutableStateFlow<List<OfflineSong>>(emptyList())
        override val progress = MutableStateFlow<Map<String, Float>>(emptyMap())
        override val isPaused = MutableStateFlow(false)
        var prefsWhenApplied: AppPreferences? = null

        override suspend fun download(tracks: List<Track>): Int {
            val new = tracks.filter { t -> songs.value.none { it.track.id == t.id } }
            songs.update { it + new.map { t -> OfflineSong(t, OfflineStatus.QUEUED, DownloadOrigin.MANUAL, 0L) } }
            return new.size
        }

        override suspend fun remove(songIds: Set<String>) = songs.update { list -> list.filterNot { it.track.id in songIds } }
        override fun pause() {
            isPaused.value = true
        }
        override fun resume() {
            isPaused.value = false
        }
        override suspend fun keepPermanently(songId: String) = Unit
        override suspend fun clearSmart(): Int = 0
        override val smartRun = MutableStateFlow(SmartRun.IDLE)
        var nextUpdate = SmartUpdate()
        override suspend fun updateSmart() = nextUpdate
        override fun protectQueue(songIds: Set<String>) = Unit
        override fun applySettings(smart: SmartConfig, wifiOnly: Boolean) {
            prefsWhenApplied = savedPrefs()
        }
    }
}

/** As Android says it. */
private const val NO_ROOM = "write failed: ENOSPC (No space left on device)"
