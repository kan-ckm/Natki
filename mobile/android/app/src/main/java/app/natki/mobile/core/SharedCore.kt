package app.natki.mobile.core

import app.natki.mobile.core.link.CodeNews
import app.natki.mobile.core.link.Computer
import app.natki.mobile.core.link.CoverNews
import app.natki.mobile.core.link.Deed
import app.natki.mobile.core.link.Door
import app.natki.mobile.core.link.HeldBack
import app.natki.mobile.core.link.Hold
import app.natki.mobile.core.link.Invite
import app.natki.mobile.core.link.LibraryChanges
import app.natki.mobile.core.link.LibrarySnapshot
import app.natki.mobile.core.link.LinkCalls
import app.natki.mobile.core.link.LinkFailure
import app.natki.mobile.core.link.LinkProblem
import app.natki.mobile.core.link.Listener
import app.natki.mobile.core.link.Removals
import app.natki.mobile.core.link.SharedCover
import app.natki.mobile.core.link.SharedLibrary
import app.natki.mobile.core.link.SharedLike
import app.natki.mobile.core.link.SharedLyrics
import app.natki.mobile.core.link.SharedPlaylist
import app.natki.mobile.core.link.AccountsNews
import app.natki.mobile.core.link.SyncCalls
import app.natki.mobile.core.link.SyncMemory
import app.natki.mobile.core.lyrics.placeWords
import app.natki.mobile.core.net.NatkiHttp
import app.natki.mobile.core.offline.ListeningSnapshot
import app.natki.mobile.core.offline.PlayRecord
import java.io.File
import java.io.IOException
import java.io.InterruptedIOException
import java.util.Locale
import java.util.TimeZone
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.buffer
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import uniffi.natki_ffi.Account as BridgeAccount
import uniffi.natki_ffi.AccountArtist as BridgeAccountArtist
import uniffi.natki_ffi.AccountSongs as BridgeSongs
import uniffi.natki_ffi.AddedSongs
import uniffi.natki_ffi.ArtistPage
import uniffi.natki_ffi.Brought as BridgeBrought
import uniffi.natki_ffi.Collection
import uniffi.natki_ffi.CollectionPage
import uniffi.natki_ffi.CoreException
import uniffi.natki_ffi.Credit as BridgeCredit
import uniffi.natki_ffi.ErrorKind
import uniffi.natki_ffi.Followed
import uniffi.natki_ffi.Found
import uniffi.natki_ffi.Habits
import uniffi.natki_ffi.HomeShelf
import uniffi.natki_ffi.HttpAnswer
import uniffi.natki_ffi.HttpRequest
import uniffi.natki_ffi.HttpSender
import uniffi.natki_ffi.InfoListener
import uniffi.natki_ffi.IpChoice
import uniffi.natki_ffi.Item
import uniffi.natki_ffi.LinkCaller
import uniffi.natki_ffi.LinkDoor
import uniffi.natki_ffi.LinkException
import uniffi.natki_ffi.LinkNews
import uniffi.natki_ffi.LinkPartner
import uniffi.natki_ffi.LinkedTrack as BridgeTrack
import uniffi.natki_ffi.LyricsSheet
import uniffi.natki_ffi.MatchListener
import uniffi.natki_ffi.MatchStep as FoundStep
import uniffi.natki_ffi.MusicService as BridgeService
import uniffi.natki_ffi.Mix as BridgeMix
import uniffi.natki_ffi.NatkiCore
import uniffi.natki_ffi.Played
import uniffi.natki_ffi.SearchKind
import uniffi.natki_ffi.SendException
import uniffi.natki_ffi.SharedChanges
import uniffi.natki_ffi.SharedDeed
import uniffi.natki_ffi.SharedDone
import uniffi.natki_ffi.SharedLibrary as BridgeLibrary
import uniffi.natki_ffi.SharedLike as BridgeLike
import uniffi.natki_ffi.SharedList as BridgeList
import uniffi.natki_ffi.SharedLyrics as BridgeLyrics
import uniffi.natki_ffi.SharedOffset
import uniffi.natki_ffi.SharedOutcome
import uniffi.natki_ffi.SharedPlay
import uniffi.natki_ffi.SharedRemovals
import uniffi.natki_ffi.ShelfReason as BridgeReason
import uniffi.natki_ffi.Skipped
import uniffi.natki_ffi.Song
import uniffi.natki_ffi.SongInfo as BridgeInfo
import uniffi.natki_ffi.ListKind as BridgeListKind
import uniffi.natki_ffi.PlayerPage
import uniffi.natki_ffi.ProofPage
import uniffi.natki_ffi.SignInPage
import uniffi.natki_ffi.SignInStep
import uniffi.natki_ffi.readLinkInvite
import uniffi.natki_ffi.readSharedMemory

/**
 * natki-core, the Rust the desktop app runs on, seen in this app's own types.
 * Nothing outside this file touches the generated bindings.
 */
class SharedCore(dataDir: File, accountKey: ByteArray) {
    internal val core: NatkiCore = Locale.getDefault().let { locale ->
        NatkiCore(
            dataDir = dataDir.absolutePath,
            locale = "${locale.language}_${locale.country}",
            utcOffsetMinutes = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000,
            seal = accountKey,
            sender = OkHttpSender,
        )
    }

    val version: String get() = core.version()

    val ipFamilyLabel: String
        get() = when (core.currentIpFamily()) {
            "V4" -> "IPv4"
            "V6" -> "IPv6"
            else -> "Auto"
        }

    val lyricsSources: List<String> by lazy { core.lyricsSources() }

    suspend fun setLyricsSources(sources: LyricSources) = readable { core.setLyricsSources(sources.on(lyricsSources), sources.inOrder) }

    suspend fun setIpFamily(mode: IpFamilyMode) = readable {
        core.setIpFamily(mode.toChoice())
        NatkiHttp.setIpFamily(mode)
    }

    suspend fun resetSession() = readable { core.resetSession() }

    fun classifyError(raw: String): StreamErrorInfo {
        val error = core.classifyError(raw)
        return StreamErrorInfo(
            kind = when (error.kind) {
                ErrorKind.BOT_CHECK -> StreamErrorKindUi.BOT_CHECK
                ErrorKind.RATE_LIMITED -> StreamErrorKindUi.RATE_LIMITED
                ErrorKind.AUTH_EXPIRED -> StreamErrorKindUi.AUTH_EXPIRED
                ErrorKind.PREMIUM_OR_AGE_RESTRICTED -> StreamErrorKindUi.PREMIUM_OR_AGE_RESTRICTED
                ErrorKind.GEO_OR_UNAVAILABLE -> StreamErrorKindUi.GEO_OR_UNAVAILABLE
                ErrorKind.CDN_FORBIDDEN -> StreamErrorKindUi.CDN_FORBIDDEN
                ErrorKind.NETWORK -> StreamErrorKindUi.NETWORK
                ErrorKind.OTHER -> StreamErrorKindUi.OTHER
            },
            message = raw.ifBlank { "Unable to stream this track right now." },
            cooldownSecs = error.waitSecs?.toLong(),
            bothIpBlocked = error.bothIpBlocked,
        )
    }

    suspend fun home(): List<HomeSection> = readable { core.home().map { it.toSection() } }

    fun keptHome(): KeptHome = core.keptHome().let { kept -> KeptHome(kept.yours.map { it.toSection() }, kept.yoursAgeMs, kept.youtube.map { it.toSection() }) }

    suspend fun homeFor(listening: ListeningSnapshot, personal: Personal): List<HomeSection> = readable {
        val artists = listening.plays.associate { it.track.id to it.track.artist }
        val habits = Habits(
            plays = listening.plays.map { Played(it.track.toSong(), it.playedAtMs) },
            liked = listening.liked.map { it.toSong() },
            skips = listening.latestSkips.map { (id, at) -> Skipped(id, artists[id].orEmpty(), at) },
            followed = personal.followed.map { Followed(it.id, it.name) },
            unwantedSongs = personal.unwanted.songs.map { it.id },
            unwantedArtists = personal.unwanted.artists,
        )
        core.homeFor(habits).map { it.toSection() }
    }

    suspend fun search(query: String, scope: SearchScope): FoundItems = readable {
        val kind = when (scope) {
            SearchScope.SONGS -> SearchKind.SONGS
            SearchScope.ALBUMS -> SearchKind.ALBUMS
            SearchScope.PLAYLISTS -> SearchKind.PLAYLISTS
            SearchScope.ARTISTS -> SearchKind.ARTISTS
        }
        core.search(query, kind).toFoundItems()
    }

    suspend fun searchMore(token: String): FoundItems = readable { core.searchMore(token).toFoundItems() }

    suspend fun searchHints(typed: String): SearchHints = readable {
        core.searchHints(typed).let { hints -> SearchHints(hints.queries, hints.items.map { it.toHomeItem() }) }
    }

    suspend fun moods(): List<MoodGroup> = readable {
        core.moods().map { group ->
            MoodGroup(group.title, group.moods.map { Mood(it.title, it.color?.toInt(), it.browseId, it.params) })
        }
    }

    suspend fun moodItems(mood: Mood): List<HomeItem> = readable { core.mood(mood.browseId, mood.params).map { it.toHomeItem() } }

    suspend fun collection(id: String, kind: CollectionKind): CollectionDetail = readable {
        val page = if (kind == CollectionKind.YT_ALBUM) core.album(id) else core.playlist(id)
        page.toDetail(id, kind)
    }

    suspend fun moreSongs(token: String): MoreSongs = readable {
        val page = core.playlistMore(token)
        MoreSongs(page.songs.map { it.toTrack() }, page.more)
    }

    fun isOtherServiceLink(text: String): Boolean = core.isOtherServiceLink(text)

    suspend fun openLink(url: String): LinkedList = readable {
        val list = core.openLink(url)
        LinkedList(
            key = list.key,
            title = list.title,
            tracks = list.tracks.map { it.toLinked() },
            oneSong = list.oneSong,
            cutShort = list.cutShort,
        )
    }

    fun findLinkedSongs(tracks: List<LinkedTrack>): Flow<MatchStep> = channelFlow {
        val listener = object : MatchListener {
            override fun step(step: FoundStep) {
                trySend(step.toMatchStep())
            }
        }
        val complete = readable { core.findLinkedSongs(tracks.map { it.toBridge() }, listener) }
        send(MatchStep.Finished(complete))
    }.buffer(Channel.UNLIMITED)

    suspend fun stream(videoId: String, highQuality: Boolean): ResolvedStream = readable {
        val stream = core.stream(videoId, highQuality)
        stream.url.toHttpUrlOrNull()?.let { NatkiHttp.bindStream(it.host, stream.ipFamily.toMode()) }
        ResolvedStream(
            url = stream.url,
            codec = stream.codec,
            formatLabel = stream.label,
            isHls = stream.isHls,
            approxDurationSecs = stream.durationSecs,
            headers = stream.headers,
            loudnessDb = stream.loudnessDb,
        )
    }

    suspend fun video(track: Track, sharp: Boolean): SongVideo? = readable {
        val video = core.video(track.toSong(), sharp) ?: return@readable null
        video.url.toHttpUrlOrNull()?.let { NatkiHttp.bindVideo(it.host, video.ipFamily.toMode()) }
        SongVideo(video.id, video.url, video.isHls, video.width.toInt(), video.height.toInt(), video.headers)
    }

    /** It comes in many sizes, this is the biggest one to take. */
    suspend fun movingCover(track: Track, sharp: Boolean): SongVideo? = readable {
        val side = if (sharp) 1080 else 768
        core.movingCover(track.toSong())?.let { SongVideo(track.id, it, isHls = ".m3u8" in it, side, side, headers = emptyMap(), loops = true) }
    }

    suspend fun forgetVideo(videoId: String) = core.forgetVideo(videoId)

    suspend fun standIns(track: Track, gone: Set<String>): List<Track> = readable { core.standIns(track.toSong(), gone.toList()).map { it.toTrack() } }

    suspend fun versions(track: Track): List<Track> = readable { core.versions(track.toSong()).map { it.toTrack() } }

    suspend fun candidates(track: LinkedTrack): List<Track> = readable { core.candidates(track.toBridge()).map { it.toTrack() } }

    fun chooseMatch(track: LinkedTrack, song: Track) = core.chooseMatch(track.toBridge(), song.toSong())

    suspend fun radio(videoId: String): List<Track> = readable { core.radio(videoId).map { it.toTrack() } }

    suspend fun artist(id: String): ArtistDetail = readable { core.artist(id).toDetail() }

    suspend fun mix(mix: Mix): List<Track> = readable { core.mix(BridgeMix(mix.playlistId, mix.videoId, mix.params)).map { it.toTrack() } }

    suspend fun songCredits(songId: String): SongCredits = readable {
        core.songCredits(songId).let { credits -> SongCredits(credits.artists.map { it.toCredit() }, credits.album?.toCredit()) }
    }

    fun songInfo(track: Track): Flow<SongInfo> = channelFlow {
        val listener = object : InfoListener {
            override fun known(info: BridgeInfo) {
                trySend(info.toInfo())
            }
        }
        readable { core.songInfo(track.toSong(), listener) }
    }.conflate()

    fun looksAiMade(title: String, by: String): Boolean = core.looksAiMade(title, by)

    suspend fun forgetStream(videoId: String) = core.forgetStream(videoId)

    /** What each YouTube client answered for the last refused song, for the log. */
    fun takeRefusalDetail(): String? = core.takeRefusalDetail()

    suspend fun lyrics(track: Track, source: String?): LyricsData? = readable {
        core.lyrics(track.toSong(), source)?.toData()
    }

    fun parseLyrics(raw: String): LyricsData? = core.parseLyrics(raw)?.toData()

    fun beginSignIn(service: MusicService): SignInSession = PageSession(service, SignInPage(service.toBridge()))

    suspend fun signIn(session: SignInSession): MusicAccount = readable { core.signIn((session as PageSession).page).toAccount() }

    suspend fun signOut(service: MusicService) = readable { core.signOut(service.toBridge()) }

    fun account(service: MusicService): MusicAccount = core.account(service.toBridge()).toAccount()

    suspend fun refreshAccount(service: MusicService): MusicAccount = readable { core.refreshAccount(service.toBridge()).toAccount() }

    fun chooseLists(service: MusicService, ids: Set<String>) = core.chooseLists(service.toBridge(), ids.toList())

    fun setAutoImport(service: MusicService, isOn: Boolean) = core.setAutoImport(service.toBridge(), isOn)

    fun isImportDue(service: MusicService): Boolean = core.isImportDue(service.toBridge())

    suspend fun accountSongs(service: MusicService, list: String): AccountSongs = readable {
        when (val songs = core.accountSongs(service.toBridge(), list)) {
            is BridgeSongs.ToFind -> AccountSongs.ToFind(songs.tracks.map { it.toLinked() })
            is BridgeSongs.Found -> AccountSongs.Found(songs.songs.map { it.toTrack() })
        }
    }

    suspend fun listSongs(service: MusicService, list: String): List<AccountSong> = readable {
        core.listSongs(service.toBridge(), list).map { AccountSong(it.id, it.title, it.artist, it.cover.orEmpty(), it.isLeftOut) }
    }

    fun leaveOut(service: MusicService, list: String, out: Set<String>, back: Set<String>) = core.leaveOut(service.toBridge(), list, out.toList(), back.toList())

    suspend fun accountArtists(service: MusicService): List<AccountArtist> = readable { core.accountArtists(service.toBridge()).map { it.toArtist() } }

    suspend fun findArtist(artist: AccountArtist, step: Int): AccountArtist? = readable {
        core.findArtist(BridgeAccountArtist(artist.id, artist.name, artist.photo.ifEmpty { null }), step.toUInt())?.toArtist()
    }

    suspend fun accountCover(url: String): ByteArray = readable { core.accountCover(url) }

    /** Where new Spotify tokens come from, to be given before anything is asked of an account. */
    fun lendPlayer(web: SpotifyPlayerWeb) = core.lendPlayerPage(
        object : PlayerPage {
            override fun open(url: String, cookie: String, script: String): Boolean = attempt { web.open(url, cookie, script) }.isSuccess
            override fun hear(): String? = web.hear()
            override fun letGo(noCookie: String) = web.close(noCookie)
        },
    )

    suspend fun playWithAccount(isOn: Boolean, web: ProofWeb) = readable {
        core.playWithAccount(
            isOn,
            object : ProofPage {
                override fun ask(url: String, agent: String, script: String): String? = web.ask(url, agent, script)
                override fun letGo() = web.close()
            },
        )
    }

    fun listBrought(service: MusicService, list: String, playlistId: String) = core.broughtList(service.toBridge(), list, playlistId)

    fun importEnded(service: MusicService, brought: BroughtOver) =
        core.importEnded(service.toBridge(), BridgeBrought(brought.liked, brought.created, brought.added.map { (id, songs) -> AddedSongs(id, songs) }, brought.followed))

    fun takeBack(service: MusicService): BroughtOver? =
        core.takeBack(service.toBridge())?.let { brought -> BroughtOver(brought.liked, brought.created, brought.added.associate { it.playlistId to it.songs }, brought.followed) }

    /** The generated exception's message is a dump of its fields, the app shows and sorts by the text alone. */
    private inline fun <T> readable(block: () -> T): T = try {
        block()
    } catch (e: CoreException.Failed) {
        throw IOException(e.detail, e)
    }
}

private class PageSession(override val service: MusicService, val page: SignInPage) : SignInSession {
    override val startUrl: String = page.startUrl()
    override val script: String = page.script()
    override val playerOrigin: String = page.playerOrigin()

    override fun heard(message: String) = page.heard(message)

    override fun cookiesWanted(): List<String> = page.cookiesWanted()

    override fun look(url: String, cookies: List<String>, open: (String) -> Unit): SignInNext = when (val step = page.look(url, cookies)) {
        is SignInStep.Wait -> SignInNext.WAIT
        is SignInStep.Open -> SignInNext.WAIT.also { open(step.url) }
        is SignInStep.Done -> SignInNext.DONE
    }
}

private fun MusicService.toBridge(): BridgeService = when (this) {
    MusicService.SPOTIFY -> BridgeService.SPOTIFY
    MusicService.APPLE_MUSIC -> BridgeService.APPLE_MUSIC
    MusicService.YOUTUBE_MUSIC -> BridgeService.YOU_TUBE_MUSIC
}

private fun BridgeService.toService(): MusicService = when (this) {
    BridgeService.SPOTIFY -> MusicService.SPOTIFY
    BridgeService.APPLE_MUSIC -> MusicService.APPLE_MUSIC
    BridgeService.YOU_TUBE_MUSIC -> MusicService.YOUTUBE_MUSIC
}

private fun BridgeListKind.toKind(): ListKind = when (this) {
    BridgeListKind.LIKED -> ListKind.LIKED
    BridgeListKind.ARTISTS -> ListKind.ARTISTS
    BridgeListKind.PLAYLIST -> ListKind.PLAYLIST
}

private fun BridgeAccountArtist.toArtist() = AccountArtist(id, name, picture.orEmpty())

private fun BridgeAccount.toAccount() = MusicAccount(
    service = service.toService(),
    isConnected = isConnected,
    hasExpired = hasExpired,
    name = name.orEmpty(),
    importedAtMs = importedAtSecs?.let { it * 1000 },
    autoImport = autoImport,
    canUndo = canUndo,
    lists = lists.map { AccountList(it.id, it.key, it.title, it.cover.orEmpty(), it.songs.toInt(), it.kind.toKind(), it.isChosen, it.playlistId, it.isNew) },
)

private object OkHttpSender : HttpSender {
    override fun send(request: HttpRequest): HttpAnswer = try {
        val answer = NatkiHttp.send(
            method = request.method,
            url = request.url,
            headers = request.headers,
            body = request.body,
            family = request.family.toMode(),
            timeoutMs = request.timeoutMs.toLong(),
        )
        HttpAnswer(answer.status.toUShort(), answer.retryAfter, answer.body, answer.family.toChoice())
    } catch (e: InterruptedIOException) {
        throw SendException.TimedOut()
    } catch (e: Exception) {
        throw SendException.Failed(e.message ?: e.javaClass.simpleName)
    }
}

private fun IpFamilyMode.toChoice(): IpChoice = when (this) {
    IpFamilyMode.AUTO -> IpChoice.AUTO
    IpFamilyMode.V4 -> IpChoice.V4
    IpFamilyMode.V6 -> IpChoice.V6
}

private fun IpChoice.toMode(): IpFamilyMode = when (this) {
    IpChoice.AUTO -> IpFamilyMode.AUTO
    IpChoice.V4 -> IpFamilyMode.V4
    IpChoice.V6 -> IpFamilyMode.V6
}

private fun Song.toTrack() = Track(id, title, artist, album, durationSecs, thumbnail, explicit)

private fun Track.toSong() = Song(id, title, artist, album, durationSecs, thumbnail, explicit)

private fun BridgeTrack.toLinked() = LinkedTrack(id, title, artist, album, durationMs, isrc)

private fun LinkedTrack.toBridge() = BridgeTrack(id, title, artist, album, durationMs, isrc)

private fun FoundStep.toMatchStep(): MatchStep = when (this) {
    is FoundStep.Found -> MatchStep.Found(song.toTrack(), sure)
    is FoundStep.Missing -> MatchStep.Missing(track.toLinked())
    is FoundStep.Waiting -> MatchStep.Waiting(secs.toLong())
}

private fun Collection.toHomeItem() = HomeItem.Collection(
    id = id,
    title = title,
    subtitle = subtitle,
    thumbnail = thumbnail,
    kind = if (isAlbum) CollectionKind.YT_ALBUM else CollectionKind.YT_PLAYLIST,
)

private fun Item.toHomeItem(): HomeItem = when (this) {
    is Item.Track -> HomeItem.Song(song.toTrack())
    is Item.Group -> collection.toHomeItem()
    is Item.Person -> HomeItem.Artist(artist.id, artist.name, artist.detail, artist.photo)
}

private fun Found.toFoundItems() = FoundItems(items.map { it.toHomeItem() }, more)

private fun HomeShelf.toSection() = HomeSection(
    id = id,
    title = title,
    items = items.map { it.toHomeItem() },
    reason = when (reason) {
        null -> null
        BridgeReason.BECAUSE_YOU_LIKE -> ShelfReason.BECAUSE_YOU_LIKE
        BridgeReason.MORE_LIKE -> ShelfReason.MORE_LIKE
        BridgeReason.YOUR_GENRE -> ShelfReason.YOUR_GENRE
        BridgeReason.NEW_GENRE -> ShelfReason.NEW_GENRE
        BridgeReason.NEW_FROM_ARTISTS -> ShelfReason.NEW_FROM_ARTISTS
    },
)

private fun CollectionPage.toDetail(id: String, kind: CollectionKind) =
    CollectionDetail(
        id = id,
        title = title,
        subtitle = subtitle,
        thumbnail = thumbnail,
        kind = kind,
        songs = songs.map { it.toTrack() },
        more = more,
        artists = artists.map { it.toCredit() },
    )

private fun BridgeCredit.toCredit() = Credit(name, id)

private fun BridgeMix.toMix() = Mix(playlistId, videoId, params)

private fun ArtistPage.toDetail() = ArtistDetail(
    name = name,
    photo = photo,
    audience = audience,
    about = about,
    shuffle = shuffle?.toMix(),
    radio = radio?.toMix(),
    shelves = shelves.map { shelf ->
        ArtistShelf(shelf.title, shelf.items.map { it.toHomeItem() }.distinctBy { it.key }, shelf.moreId?.let { WholeShelf(it, shelf.moreParams) })
    },
)

private fun BridgeInfo.toInfo() = SongInfo(
    artists = artists.map { CreditedArtist(it.name, it.id, it.photo) },
    album = album?.toCredit(),
    genre = genre,
    released = released,
    writtenBy = writtenBy,
    producedBy = producedBy,
    label = label,
    lengthSecs = lengthSecs,
    about = about.map { AboutText(it.text, it.source, it.url) },
)

private fun LyricsSheet.toData() = LyricsData(
    providerName = source,
    isSynced = isSynced,
    lines = lines.map { line ->
        val backing = line.backing?.let { LyricLineUi(it.timeMs, it.text, placeWords(it.text, it.words), it.endMs) }
        LyricLineUi(line.timeMs, line.text, placeWords(line.text, line.words), line.endMs, backing, line.reading)
    },
)

/** Natki Link, the part of natki-core that talks to a paired computer. [phoneId] is read when the first call is made. */
class SharedLink(private val phoneId: () -> String, private val phoneName: () -> String, private val shared: () -> SharedCore) : LinkCalls, SyncCalls {
    private val caller by lazy { LinkCaller(phoneId()) }

    override suspend fun knock(address: String): Door = ask { caller.knock(address) }.let { Door(it.id, it.name, it.kind, it.host, it.port.toInt()) }

    override suspend fun pair(door: Door, code: String): Computer = ask {
        caller.pair(LinkDoor(door.id, door.name, door.kind, door.host, door.port.toUShort()), code, phoneName())
    }.toComputer()

    override suspend fun hello(computer: Computer): String = ask { caller.hello(computer.toPartner()) }

    override suspend fun unlink(computer: Computer) = ask { caller.unlink(computer.toPartner()) }

    override fun readInvite(text: String): Invite? = readLinkInvite(text)?.let { Invite(it.id, it.code, it.addresses) }

    override fun showCode(): Flow<CodeNews> = flow {
        val door = ask { caller.openDoor(phoneName()) }
        try {
            while (true) {
                when (val news = door.next() ?: break) {
                    is LinkNews.Code -> emit(CodeNews.Shown(news.code, door.port().toInt()))
                    is LinkNews.Paired -> emit(CodeNews.Paired(news.partner.toComputer()))
                }
            }
        } finally {
            door.shut()
            door.destroy()
        }
    }

    override suspend fun sync(computer: Computer, seen: LibrarySnapshot, listener: Listener, removals: Removals): LibraryChanges =
        when (val outcome = ask { caller.sync(computer.toPartner(), seen.memory, seen.library.toShared(listener), removals.toShared()) }) {
            is SharedOutcome.Done -> outcome.changes.toChanges()
            is SharedOutcome.Held -> throw outcome.hold.run { HeldBack(Hold(onComputer, likes.toInt(), playlists.toInt(), songs.toInt())) }
        }

    override suspend fun covers(computer: Computer, have: Map<String, String>): CoverNews =
        ask { caller.covers(computer.toPartner(), have) }.let { news -> CoverNews(news.covers.map { SharedCover(it.listId, it.tag, it.picture) }, news.more) }

    override suspend fun accounts(computer: Computer, playlists: List<String>, sharesSignIns: Boolean): AccountsNews =
        ask { caller.shareAccounts(computer.toPartner(), shared().core, playlists, sharesSignIns) }.let { news -> AccountsNews(news.isAllowed, news.signedIn.map { it.toService() }) }

    override suspend fun undoFirstSync(computer: Computer, seen: LibrarySnapshot, listener: Listener): LibraryChanges =
        ask { caller.undoFirstSync(computer.toPartner(), seen.memory.orEmpty(), seen.library.toShared(listener)) }.toChanges()

    override fun read(memory: String, partnerId: String): SyncMemory = readSharedMemory(memory, phoneId(), partnerId).let { SyncMemory(it.syncedAt, it.undoUntil) }

    private fun SharedLibrary.toShared(listener: Listener) = BridgeLibrary(
        likes = likes.map { BridgeLike(it.track.toSong(), it.atMs) },
        lists = lists.map { BridgeList(it.id, it.name, it.createdAtMs, it.songs.map(Track::toSong)) },
        offsets = offsets.map { (songId, ms) -> SharedOffset(songId, ms.toInt()) },
        lyrics = lyrics.map { BridgeLyrics(it.songId, it.text, it.atMs) },
        plays = plays.map { SharedPlay(it.track.toSong(), it.playedAtMs, it.listenedMs) },
        done = done.mapNotNull { one -> one.deed.toShared()?.let { SharedDone(it, one.listId, one.songId, one.atMs) } },
        name = listener.name,
        photo = listener.photo,
    )

    private fun Removals.toShared(): SharedRemovals = when (this) {
        Removals.ASK -> SharedRemovals.ASK
        Removals.APPLY -> SharedRemovals.APPLY
        Removals.KEEP -> SharedRemovals.KEEP
    }

    /** The others can be seen in the library itself. */
    private fun Deed.toShared(): SharedDeed? = when (this) {
        Deed.LIKED, Deed.LYRICS -> null
        Deed.UNLIKED -> SharedDeed.UNLIKED
        Deed.PUT_IN -> SharedDeed.PUT_IN
        Deed.TAKEN_OUT -> SharedDeed.TAKEN_OUT
        Deed.LIST_CHANGED -> SharedDeed.LIST_CHANGED
        Deed.LIST_GONE_HERE -> SharedDeed.LIST_GONE_HERE
        Deed.LIST_GONE_EVERYWHERE -> SharedDeed.LIST_GONE_EVERYWHERE
        Deed.OFFSET_CHANGED -> SharedDeed.OFFSET_CHANGED
    }

    private fun SharedChanges.toChanges() = LibraryChanges(
        renamed = renamed,
        likes = likes.map { SharedLike(it.song.toTrack(), it.at) },
        lists = lists.map { list -> SharedPlaylist(list.id, list.name, list.createdAt, list.songs.map { it.toTrack() }) },
        goneLists = goneLists,
        offsets = offsets.associate { it.songId to it.ms.toLong() },
        lyrics = lyrics.map { SharedLyrics(it.songId, it.text, it.at) },
        plays = plays.map { PlayRecord(it.song.toTrack(), it.at, it.ms) },
        gonePlays = gonePlays.map { PlayRecord(it.song.toTrack(), it.at) },
        name = name,
        photo = photo,
        again = again,
        memory = memory,
    )

    private fun LinkPartner.toComputer() = Computer(id, name, kind, host, port.toInt(), key)

    private fun Computer.toPartner() = LinkPartner(id, name, kind, host, port.toUShort(), key)

    private suspend fun <T> ask(call: suspend () -> T): T = withContext(Dispatchers.IO) {
        try {
            call()
        } catch (e: LinkException) {
            throw LinkFailure(
                when (e) {
                    is LinkException.Away -> LinkProblem.AWAY
                    is LinkException.BadAddress -> LinkProblem.BAD_ADDRESS
                    is LinkException.WrongCode -> LinkProblem.WRONG_CODE
                    is LinkException.NotPairing -> LinkProblem.NOT_PAIRING
                    is LinkException.Full -> LinkProblem.FULL
                    is LinkException.TooOld -> LinkProblem.TOO_OLD
                    is LinkException.NotPaired -> LinkProblem.NOT_PAIRED
                    is LinkException.Off -> LinkProblem.OFF
                    is LinkException.Refused -> LinkProblem.REFUSED
                },
            )
        }
    }
}
