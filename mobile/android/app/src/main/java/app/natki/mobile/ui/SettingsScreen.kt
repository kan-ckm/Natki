package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.IpFamilyMode
import app.natki.mobile.core.offline.SmartConfig
import app.natki.mobile.diag.NatkiLog
import app.natki.mobile.i18n.AppLanguage
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography

class SettingsActions(
    val back: () -> Unit,
    val setHighQuality: (Boolean) -> Unit,
    val setLanguage: (AppLanguage) -> Unit,
    val setCoverAccent: (Boolean) -> Unit,
    val setOwnMusicOnly: (Boolean) -> Unit,
    val setReduceMotion: (Boolean) -> Unit,
    val setIpFamily: (IpFamilyMode) -> Unit,
    val resetSession: () -> Unit,
    val setWifiOnly: (Boolean) -> Unit,
    val setSmartDownloads: (SmartConfig) -> Unit,
    val clearSmartDownloads: () -> Unit,
    val setIncludeBeta: (Boolean) -> Unit,
    val checkForUpdates: () -> Unit,
    val openUpdate: () -> Unit,
    val openLogs: () -> Unit,
    val profile: ProfileActions,
)

@Composable
fun SettingsScreen(state: NatkiUiState, actions: SettingsActions) {
    BackHandler(onBack = actions.back)
    val strings = NatkiTheme.strings

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = PAGE_EDGE, end = PAGE_EDGE, top = 4.dp, bottom = DOCK_ROOM),
        verticalArrangement = Arrangement.spacedBy(22.dp),
    ) {
        item { PageTitle(strings.settingsTitle, Modifier.padding(horizontal = TEXT_EDGE - PAGE_EDGE, vertical = 6.dp)) }
        item { ProfileCard(state, actions.profile) }
        item { InsightsRow(actions.profile) }
        item {
            SettingsGroup(
                strings.settingsPlaybackSection,
                {
                    SettingToggleRow(R.drawable.ic_music, strings.highQualityAudio, strings.highQualityAudioDesc, state.highQualityAudio, actions.setHighQuality)
                },
            )
        }
        item { DownloadSettings(state, actions.setWifiOnly, actions.setSmartDownloads, actions.clearSmartDownloads) }
        item {
            SettingsGroup(
                strings.settingsAppearanceSection,
                {
                    SettingChoiceRow(R.drawable.ic_lyrics, strings.languageLabel, AppLanguage.entries, state.language, actions.setLanguage) { it.nativeLabel }
                },
                {
                    SettingToggleRow(R.drawable.ic_home, strings.screens.ownMusicOnly, strings.screens.ownMusicOnlyNote, state.homeZenMode, actions.setOwnMusicOnly)
                },
                {
                    SettingToggleRow(R.drawable.ic_album, strings.coverAccentLabel, strings.coverAccentDesc, state.coverAccentEnabled, actions.setCoverAccent)
                },
                {
                    SettingToggleRow(R.drawable.ic_pause, strings.reduceMotionLabel, strings.reduceMotionDesc, state.reduceMotion, actions.setReduceMotion)
                },
            )
        }
        item {
            SettingsGroup(
                strings.settingsNetworkSection,
                {
                    SettingChoiceRow(R.drawable.ic_link, strings.ipFamilyLabel, IpFamilyMode.entries, state.ipFamily, actions.setIpFamily) { mode ->
                        when (mode) {
                            IpFamilyMode.AUTO -> strings.ipAuto
                            IpFamilyMode.V4 -> strings.ipV4
                            IpFamilyMode.V6 -> strings.ipV6
                        }
                    }
                },
                {
                    SettingRow(R.drawable.ic_update, strings.resetSessionTitle, note = strings.resetSessionDesc) {
                        NatkiPill(onClick = actions.resetSession, label = strings.resetSessionAction)
                    }
                },
            )
        }
        item { AboutSettings(state, actions) }
    }
}

@Composable
private fun AboutSettings(state: NatkiUiState, actions: SettingsActions) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val logEntries by NatkiLog.entries.collectAsState()
    val lastCrash by NatkiLog.lastCrash.collectAsState()
    val update = state.update
    SettingsGroup(
        strings.screens.aboutSection,
        {
            Row(
                modifier = Modifier.padding(14.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Image(painterResource(R.drawable.natki_logo), contentDescription = null, modifier = Modifier.size(56.dp))
                Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    Text(strings.aboutTitle, style = NatkiTypography.display(17f, colors.textPrimary))
                    Text(state.version, style = NatkiTypography.mono(11.5f, colors.textSecondary))
                    Text(strings.aboutDescription(state.coreVersion), color = colors.textSecondary, fontSize = 12.5.sp, lineHeight = 17.sp)
                }
            }
        },
        {
            val available = update.availableUpdate
            SettingRow(
                icon = R.drawable.ic_download,
                title = strings.settingsUpdatesSection,
                note = update.error ?: update.statusText ?: strings.installedVersionLabel(state.version),
                noteColor = if (update.error != null) colors.errorText else colors.textSecondary,
            ) {
                NatkiPill(
                    onClick = if (available != null) actions.openUpdate else actions.checkForUpdates,
                    label = if (available != null) strings.install else strings.screens.checkNow,
                    tone = if (available != null) PillTone.MAIN else PillTone.QUIET,
                    enabled = !update.isChecking && !update.isDownloading,
                )
            }
        },
        {
            SettingToggleRow(R.drawable.ic_graphic_eq, strings.includeBetaLabel, strings.includeBetaDesc, update.includeBeta, actions.setIncludeBeta)
        },
        {
            val crashed = !lastCrash.isNullOrBlank()
            SettingRow(
                icon = R.drawable.ic_info,
                title = strings.settingsDiagnosticsSection,
                modifier = Modifier.clickable(onClick = actions.openLogs),
                note = if (crashed) strings.crashCapturedSummary(logEntries.size) else strings.logsRecordedSummary(logEntries.size),
                noteColor = if (crashed) colors.errorText else colors.textSecondary,
            ) { Glyph(R.drawable.ic_chevron, null, colors.textTertiary, 16.dp) }
        },
    )
}
