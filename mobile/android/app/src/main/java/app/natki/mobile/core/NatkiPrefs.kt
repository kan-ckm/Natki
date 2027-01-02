package app.natki.mobile.core

import android.content.Context
import app.natki.mobile.core.offline.SmartConfig
import app.natki.mobile.core.offline.SmartSource
import app.natki.mobile.i18n.AppLanguage
import java.util.Locale
import kotlin.random.Random

data class AppPreferences(
    val highQualityAudio: Boolean = true,
    val includeBetaUpdates: Boolean = true,
    val language: AppLanguage = AppLanguage.EN,
    val coverAccentEnabled: Boolean = false,
    val reduceMotion: Boolean = false,
    val homeZenMode: Boolean = false,
    val ipFamily: IpFamilyMode = IpFamilyMode.AUTO,
    val downloadWifiOnly: Boolean = true,
    /** With the paired computer, whenever there is Wi-Fi. */
    val autoSync: Boolean = true,
    /** Sign-ins to other services go to the paired computer and come from it, once it says yes too. */
    val shareAccounts: Boolean = false,
    /** Songs are asked for as the YouTube Music account. */
    val playsWithAccount: Boolean = false,
    val smartDownloads: SmartConfig = SmartConfig(),
    val profile: Profile = Profile(),
    val libraryAsGrid: Boolean = true,
    val playlistSort: PlaylistSort = PlaylistSort.RECENT,
    val playback: PlaybackPrefs = PlaybackPrefs(),
    val lyrics: LyricsPrefs = LyricsPrefs(),
    val suggestions: SuggestionFilter = SuggestionFilter(),
    val glass: Boolean = true,
    val bannerTurns: Boolean = true,
    /** The cover has been tapped for its lyrics before, nobody has to be told any more. */
    val knowsLyricsTap: Boolean = false,
    /** The same for the swipe up to the queue. */
    val knowsQueueSwipe: Boolean = false,
    /** How far the first run has come, as GuideProgress has it. */
    val guideAt: String = "",
    val lessonsDone: Set<String> = emptySet(),
)

interface NatkiPrefsStore {
    fun load(): AppPreferences
    fun save(prefs: AppPreferences)
}

class SharedPreferencesNatkiPrefsStore(private val context: Context) : NatkiPrefsStore {
    private val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    override fun load(): AppPreferences {
        val lang = prefs.getString(KEY_LANGUAGE, null)?.let(AppLanguage::fromCode) ?: AppLanguage.of(Locale.getDefault())
        val ipMode = prefs.getString(KEY_IP_FAMILY, null)?.let { saved ->
            IpFamilyMode.entries.firstOrNull { it.name == saved }
        } ?: IpFamilyMode.AUTO
        return AppPreferences(
            highQualityAudio = prefs.getBoolean(KEY_HIGH_QUALITY, true),
            includeBetaUpdates = prefs.getBoolean(KEY_INCLUDE_BETA, true),
            language = lang,
            coverAccentEnabled = prefs.getBoolean(KEY_COVER_ACCENT, false),
            reduceMotion = prefs.getBoolean(KEY_REDUCE_MOTION, false),
            homeZenMode = prefs.getBoolean(KEY_HOME_ZEN, false),
            ipFamily = ipMode,
            downloadWifiOnly = prefs.getBoolean(KEY_DOWNLOAD_WIFI_ONLY, true),
            autoSync = prefs.getBoolean(KEY_AUTO_SYNC, true),
            shareAccounts = prefs.getBoolean(KEY_SHARE_ACCOUNTS, false),
            playsWithAccount = prefs.getBoolean(KEY_PLAYS_WITH_ACCOUNT, false),
            smartDownloads = SmartConfig(
                enabled = prefs.getBoolean(KEY_SMART_ENABLED, false),
                source = prefs.getString(KEY_SMART_SOURCE, null)
                    ?.let { saved -> SmartSource.entries.firstOrNull { it.name == saved } }
                    ?: SmartSource.BOTH,
                maxMb = prefs.getInt(KEY_SMART_MAX_MB, SmartConfig().maxMb),
                maxSongs = prefs.getInt(KEY_SMART_MAX_SONGS, SmartConfig().maxSongs),
            ),
            profile = loadProfile(),
            libraryAsGrid = prefs.getBoolean(KEY_LIBRARY_GRID, true),
            playlistSort = prefs.getString(KEY_PLAYLIST_SORT, null)
                ?.let { saved -> PlaylistSort.entries.firstOrNull { it.name == saved } }
                ?: PlaylistSort.RECENT,
            playback = PlaybackPrefs().let {
                PlaybackPrefs(
                    autoplay = prefs.getBoolean(KEY_AUTOPLAY, it.autoplay),
                    evenVolume = prefs.getBoolean(KEY_EVEN_VOLUME, it.evenVolume),
                    skipSilence = prefs.getBoolean(KEY_SKIP_SILENCE, it.skipSilence),
                    skipFailed = prefs.getBoolean(KEY_SKIP_FAILED, it.skipFailed),
                    beat = prefs.getBoolean(KEY_BEAT, it.beat),
                    movingCover = prefs.getString(KEY_MOVING_COVER, null)?.let { saved -> VideoUse.entries.firstOrNull { use -> use.name == saved } } ?: it.movingCover,
                    video = prefs.getString(KEY_VIDEO, null)?.let { saved -> VideoUse.entries.firstOrNull { use -> use.name == saved } } ?: it.video,
                    look = prefs.getString(KEY_PLAYER_LOOK, null)?.let { saved -> PlayerLook.entries.firstOrNull { look -> look.name == saved } } ?: it.look,
                    sound = soundOf { key -> prefs.getString(key, null) },
                    mixes = mixesOf(prefs.getString(KEY_MIXES, null)),
                    crossfadeSecs = prefs.getInt(KEY_CROSSFADE, it.crossfadeSecs),
                )
            },
            lyrics = LyricsPrefs(
                size = prefs.getString(KEY_LYRIC_SIZE, null)
                    ?.let { saved -> LyricSize.entries.firstOrNull { it.name == saved } }
                    ?: LyricSize.MEDIUM,
                softLines = prefs.getBoolean(KEY_SOFT_LINES, true),
                readings = prefs.getBoolean(KEY_READINGS, true),
                sources = LyricSources(
                    order = prefs.getString(KEY_LYRIC_ORDER, null).orEmpty().split('\n').filter { it.isNotEmpty() },
                    off = prefs.getStringSet(KEY_LYRIC_OFF, null).orEmpty().toSet(),
                    inOrder = prefs.getBoolean(KEY_LYRIC_IN_ORDER, false),
                ),
            ),
            suggestions = SuggestionFilter().let {
                SuggestionFilter(prefs.getBoolean(KEY_HIDE_EXPLICIT, it.hideExplicit), prefs.getBoolean(KEY_HIDE_AI, it.hideAi))
            },
            glass = prefs.getBoolean(KEY_GLASS, true),
            bannerTurns = prefs.getBoolean(KEY_BANNER_TURNS, true),
            knowsLyricsTap = prefs.getBoolean(KEY_KNOWS_LYRICS_TAP, false),
            knowsQueueSwipe = prefs.getBoolean(KEY_KNOWS_QUEUE_SWIPE, false),
            guideAt = prefs.getString(KEY_GUIDE_AT, null).orEmpty(),
            lessonsDone = prefs.getStringSet(KEY_LESSONS_DONE, null).orEmpty().toSet(),
        )
    }

    /** The number and the date are given once and never change after that. */
    @Synchronized
    private fun loadProfile(): Profile {
        if (!prefs.contains(KEY_PROFILE_NUMBER)) {
            val installed = attempt { context.packageManager.getPackageInfo(context.packageName, 0).firstInstallTime }
            prefs.edit()
                .putString(KEY_PROFILE_NUMBER, Random.nextLong(10_000_000_000L, 100_000_000_000L).toString())
                .putLong(KEY_PROFILE_JOINED, installed.getOrDefault(System.currentTimeMillis()))
                .apply()
        }
        return Profile(
            name = prefs.getString(KEY_PROFILE_NAME, null).orEmpty(),
            photo = prefs.getString(KEY_PROFILE_PHOTO, null).orEmpty(),
            cardNumber = prefs.getString(KEY_PROFILE_NUMBER, null).orEmpty(),
            joinedAtMs = prefs.getLong(KEY_PROFILE_JOINED, 0L),
        )
    }

    override fun save(prefs: AppPreferences) {
        this.prefs.edit()
            .putBoolean(KEY_HIGH_QUALITY, prefs.highQualityAudio)
            .putBoolean(KEY_INCLUDE_BETA, prefs.includeBetaUpdates)
            .putString(KEY_LANGUAGE, prefs.language.code)
            .putBoolean(KEY_COVER_ACCENT, prefs.coverAccentEnabled)
            .putBoolean(KEY_REDUCE_MOTION, prefs.reduceMotion)
            .putBoolean(KEY_HOME_ZEN, prefs.homeZenMode)
            .putString(KEY_IP_FAMILY, prefs.ipFamily.name)
            .putBoolean(KEY_DOWNLOAD_WIFI_ONLY, prefs.downloadWifiOnly)
            .putBoolean(KEY_AUTO_SYNC, prefs.autoSync)
            .putBoolean(KEY_SHARE_ACCOUNTS, prefs.shareAccounts)
            .putBoolean(KEY_PLAYS_WITH_ACCOUNT, prefs.playsWithAccount)
            .putBoolean(KEY_SMART_ENABLED, prefs.smartDownloads.enabled)
            .putString(KEY_SMART_SOURCE, prefs.smartDownloads.source.name)
            .putInt(KEY_SMART_MAX_MB, prefs.smartDownloads.maxMb)
            .putInt(KEY_SMART_MAX_SONGS, prefs.smartDownloads.maxSongs)
            .putString(KEY_PROFILE_NAME, prefs.profile.name)
            .putString(KEY_PROFILE_PHOTO, prefs.profile.photo)
            .putBoolean(KEY_LIBRARY_GRID, prefs.libraryAsGrid)
            .putString(KEY_PLAYLIST_SORT, prefs.playlistSort.name)
            .putBoolean(KEY_AUTOPLAY, prefs.playback.autoplay)
            .putBoolean(KEY_EVEN_VOLUME, prefs.playback.evenVolume)
            .putBoolean(KEY_SKIP_SILENCE, prefs.playback.skipSilence)
            .putBoolean(KEY_SKIP_FAILED, prefs.playback.skipFailed)
            .putBoolean(KEY_BEAT, prefs.playback.beat)
            .putString(KEY_MOVING_COVER, prefs.playback.movingCover.name)
            .putString(KEY_VIDEO, prefs.playback.video.name)
            .putString(KEY_PLAYER_LOOK, prefs.playback.look.name)
            .apply { prefs.playback.sound.numbers().forEach { (key, numbers) -> putString(key, numbers) } }
            .putString(KEY_MIXES, prefs.playback.mixes.toText())
            .putInt(KEY_CROSSFADE, prefs.playback.crossfadeSecs)
            .putString(KEY_LYRIC_SIZE, prefs.lyrics.size.name)
            .putBoolean(KEY_SOFT_LINES, prefs.lyrics.softLines)
            .putBoolean(KEY_READINGS, prefs.lyrics.readings)
            .putString(KEY_LYRIC_ORDER, prefs.lyrics.sources.order.joinToString("\n"))
            .putStringSet(KEY_LYRIC_OFF, prefs.lyrics.sources.off)
            .putBoolean(KEY_LYRIC_IN_ORDER, prefs.lyrics.sources.inOrder)
            .putBoolean(KEY_HIDE_EXPLICIT, prefs.suggestions.hideExplicit)
            .putBoolean(KEY_HIDE_AI, prefs.suggestions.hideAi)
            .putBoolean(KEY_GLASS, prefs.glass)
            .putBoolean(KEY_BANNER_TURNS, prefs.bannerTurns)
            .putBoolean(KEY_KNOWS_LYRICS_TAP, prefs.knowsLyricsTap)
            .putBoolean(KEY_KNOWS_QUEUE_SWIPE, prefs.knowsQueueSwipe)
            .putString(KEY_GUIDE_AT, prefs.guideAt)
            .putStringSet(KEY_LESSONS_DONE, prefs.lessonsDone)
            .apply()
    }

    private companion object {
        const val PREFS_NAME = "natki_mobile_prefs"
        const val KEY_HIGH_QUALITY = "high_quality_audio"
        const val KEY_INCLUDE_BETA = "include_beta_updates"
        const val KEY_LANGUAGE = "app_language"
        const val KEY_COVER_ACCENT = "cover_accent_enabled"
        const val KEY_REDUCE_MOTION = "reduce_motion"
        const val KEY_HOME_ZEN = "home_zen_mode"
        const val KEY_IP_FAMILY = "ip_family_mode"
        const val KEY_DOWNLOAD_WIFI_ONLY = "download_wifi_only"
        const val KEY_AUTO_SYNC = "auto_sync"
        const val KEY_SHARE_ACCOUNTS = "share_accounts"
        const val KEY_PLAYS_WITH_ACCOUNT = "plays_with_account"
        const val KEY_SMART_ENABLED = "smart_downloads_enabled"
        const val KEY_SMART_SOURCE = "smart_downloads_source"
        const val KEY_SMART_MAX_MB = "smart_downloads_max_mb"
        const val KEY_SMART_MAX_SONGS = "smart_downloads_max_songs"
        const val KEY_PLAYLIST_SORT = "playlist_sort"
        const val KEY_LIBRARY_GRID = "library_as_grid"
        const val KEY_AUTOPLAY = "autoplay"
        const val KEY_EVEN_VOLUME = "even_volume"
        const val KEY_SKIP_SILENCE = "skip_silence"
        const val KEY_SKIP_FAILED = "skip_failed"
        const val KEY_BEAT = "player_beat"
        const val KEY_MOVING_COVER = "moving_cover"
        const val KEY_VIDEO = "music_video"
        const val KEY_PLAYER_LOOK = "player_look"
        const val KEY_CROSSFADE = "crossfade_secs"
        const val KEY_MIXES = "lab_mixes"
        const val KEY_LYRIC_SIZE = "lyric_size"
        const val KEY_SOFT_LINES = "lyric_soft_lines"
        const val KEY_READINGS = "lyric_readings"
        const val KEY_LYRIC_ORDER = "lyric_source_order"
        const val KEY_LYRIC_OFF = "lyric_sources_off"
        const val KEY_LYRIC_IN_ORDER = "lyric_sources_in_order"
        const val KEY_KNOWS_LYRICS_TAP = "knows_lyrics_tap"
        const val KEY_KNOWS_QUEUE_SWIPE = "knows_queue_swipe"
        const val KEY_GUIDE_AT = "guide_at"
        const val KEY_LESSONS_DONE = "lessons_done"
        const val KEY_HIDE_EXPLICIT = "hide_explicit"
        const val KEY_HIDE_AI = "hide_ai"
        const val KEY_GLASS = "glass"
        const val KEY_BANNER_TURNS = "banner_turns"
        const val KEY_PROFILE_NAME = "profile_name"
        const val KEY_PROFILE_PHOTO = "profile_photo"
        const val KEY_PROFILE_NUMBER = "profile_card_number"
        const val KEY_PROFILE_JOINED = "profile_joined_at"
    }
}
