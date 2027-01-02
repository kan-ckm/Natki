package app.natki.mobile.core

/** Other places people keep music, which they can sign in to and bring it from. */
enum class MusicService(val label: String) {
    SPOTIFY("Spotify"),
    APPLE_MUSIC("Apple Music"),
    YOUTUBE_MUSIC("YouTube Music"),
}

data class AccountList(
    val id: String,
    /** See [LinkedList.key]. */
    val key: String,
    /** Empty for the liked songs, whose name is the app's own. */
    val title: String,
    val cover: String,
    /** 0 when the service doesn't say. */
    val songs: Int,
    val isLiked: Boolean,
    val isChosen: Boolean,
    /** What it became here, if it was brought over before. */
    val playlistId: String?,
    /** Something in it isn't here yet, as far as the service tells. */
    val isNew: Boolean,
)

data class MusicAccount(
    val service: MusicService,
    val isConnected: Boolean = false,
    /** The service no longer takes the sign-in there was. */
    val hasExpired: Boolean = false,
    val name: String = "",
    val importedAtMs: Long? = null,
    val autoImport: Boolean = false,
    val canUndo: Boolean = false,
    val lists: List<AccountList> = emptyList(),
)

sealed interface AccountSongs {
    data class ToFind(val tracks: List<LinkedTrack>) : AccountSongs
    data class Found(val songs: List<Track>) : AccountSongs
}

/** What an import put into the library: songs by their ids, [added] by the playlist that was there before. */
data class BroughtOver(val liked: List<String> = emptyList(), val created: List<String> = emptyList(), val added: Map<String, List<String>> = emptyMap())

enum class SignInNext { WAIT, DONE }

/** What a service's own sign-in page needs to be shown, and who it has to tell. */
interface SignInSession {
    val service: MusicService
    val startUrl: String
    /** Runs on the page before anything of its own, and talks through `window.ipc.postMessage`. */
    val script: String
    /** The only site that may be listened to. */
    val playerOrigin: String
    fun heard(message: String)
    fun cookiesWanted(): List<String>
    /** Asked about twice a second. [open] gets a page that has to be opened as on a computer. */
    fun look(url: String, cookies: List<String>, open: (String) -> Unit): SignInNext
}

interface AccountCalls {
    fun beginSignIn(service: MusicService): SignInSession
    suspend fun signIn(session: SignInSession): Result<MusicAccount>
    suspend fun signOut(service: MusicService)
    suspend fun account(service: MusicService): MusicAccount
    /** The same with its lists as they are now. */
    suspend fun refreshAccount(service: MusicService): Result<MusicAccount>
    suspend fun chooseLists(service: MusicService, ids: Set<String>)
    suspend fun setAutoImport(service: MusicService, isOn: Boolean)
    suspend fun isImportDue(service: MusicService): Boolean
    suspend fun accountSongs(service: MusicService, list: String): Result<AccountSongs>
    /** All of a list is here, so it counts as known until it changes. */
    suspend fun listBrought(service: MusicService, list: String, playlistId: String)
    suspend fun importEnded(service: MusicService, brought: BroughtOver)
    /** What the last import brought, which is then forgotten. */
    suspend fun takeBack(service: MusicService): BroughtOver?
}
