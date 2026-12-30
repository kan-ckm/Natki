package app.natki.mobile.core

import android.content.Context
import app.natki.mobile.core.offline.SmartConfig
import app.natki.mobile.core.offline.SmartSource
import app.natki.mobile.i18n.AppLanguage
import java.util.Locale

data class AppPreferences(
    val highQualityAudio: Boolean = true,
    val includeBetaUpdates: Boolean = true,
    val language: AppLanguage = AppLanguage.EN,
    val coverAccentEnabled: Boolean = false,
    val reduceMotion: Boolean = false,
    val homeZenMode: Boolean = false,
    val ipFamily: IpFamilyMode = IpFamilyMode.AUTO,
    val downloadWifiOnly: Boolean = true,
    val smartDownloads: SmartConfig = SmartConfig(),
)

interface NatkiPrefsStore {
    fun load(): AppPreferences
    fun save(prefs: AppPreferences)
}

class SharedPreferencesNatkiPrefsStore(context: Context) : NatkiPrefsStore {
    private val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    override fun load(): AppPreferences {
        val defaultLang = if (Locale.getDefault().language.equals("vi", ignoreCase = true)) {
            AppLanguage.VI
        } else {
            AppLanguage.EN
        }
        val lang = prefs.getString(KEY_LANGUAGE, null)?.let(AppLanguage::fromCode) ?: defaultLang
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
            smartDownloads = SmartConfig(
                enabled = prefs.getBoolean(KEY_SMART_ENABLED, false),
                source = prefs.getString(KEY_SMART_SOURCE, null)
                    ?.let { saved -> SmartSource.entries.firstOrNull { it.name == saved } }
                    ?: SmartSource.BOTH,
                maxMb = prefs.getInt(KEY_SMART_MAX_MB, SmartConfig().maxMb),
            ),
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
            .putBoolean(KEY_SMART_ENABLED, prefs.smartDownloads.enabled)
            .putString(KEY_SMART_SOURCE, prefs.smartDownloads.source.name)
            .putInt(KEY_SMART_MAX_MB, prefs.smartDownloads.maxMb)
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
        const val KEY_SMART_ENABLED = "smart_downloads_enabled"
        const val KEY_SMART_SOURCE = "smart_downloads_source"
        const val KEY_SMART_MAX_MB = "smart_downloads_max_mb"
    }
}
