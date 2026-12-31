package app.natki.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.IpFamilyMode
import app.natki.mobile.core.offline.SmartConfig
import app.natki.mobile.diag.NatkiLog
import app.natki.mobile.i18n.AppLanguage
import app.natki.mobile.ui.components.DropletStyle
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography

@Composable
fun SettingsScreen(
    state: NatkiUiState,
    onBack: () -> Unit,
    onHighQualityChange: (Boolean) -> Unit,
    onLanguageChange: (AppLanguage) -> Unit,
    onCoverAccentChange: (Boolean) -> Unit,
    onReduceMotionChange: (Boolean) -> Unit,
    onIpFamilyChange: (IpFamilyMode) -> Unit,
    onResetYouTubeSession: () -> Unit,
    onDownloadWifiOnlyChange: (Boolean) -> Unit,
    onSmartDownloadsChange: (SmartConfig) -> Unit,
    onClearSmartDownloads: () -> Unit,
    onIncludeBetaChange: (Boolean) -> Unit,
    onCheckForUpdates: () -> Unit,
    onOpenUpdateDialog: () -> Unit,
    onOpenDiagnostics: () -> Unit,
) {
    BackHandler(onBack = onBack)
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val logEntries by NatkiLog.entries.collectAsState()
    val lastCrash by NatkiLog.lastCrash.collectAsState()
    val update = state.update

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 16.dp),
        contentPadding = PaddingValues(top = 12.dp, bottom = 160.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        item {
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onBack, modifier = Modifier.size(48.dp)) {
                    Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = strings.back, tint = colors.textPrimary)
                }
                Text(text = strings.settingsTitle, style = NatkiTypography.display(26f, colors.textPrimary))
            }
        }

        item {
            SectionHeader(strings.settingsPlaybackSection)
            SurfaceCard {
                SettingToggleRow(
                    title = strings.highQualityAudio,
                    description = strings.highQualityAudioDesc,
                    checked = state.highQualityAudio,
                    onCheckedChange = onHighQualityChange,
                )
            }
        }

        item {
            SectionHeader(strings.downloads.settingsDownloadsSection)
            DownloadSettingsCard(
                state = state,
                onWifiOnlyChange = onDownloadWifiOnlyChange,
                onSmartChange = onSmartDownloadsChange,
                onClearSmart = onClearSmartDownloads,
            )
        }

        item {
            SectionHeader(strings.settingsAppearanceSection)
            SurfaceCard {
                Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(
                            text = strings.languageLabel,
                            color = colors.textPrimary,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Medium,
                        )
                        NatkiDropletSegmentedBar(
                            items = AppLanguage.entries,
                            selected = state.language,
                            onSelect = onLanguageChange,
                            label = { it.nativeLabel },
                            style = DropletStyle.ACCENT,
                        )
                    }
                    SettingToggleRow(
                        title = strings.coverAccentLabel,
                        description = strings.coverAccentDesc,
                        checked = state.coverAccentEnabled,
                        onCheckedChange = onCoverAccentChange,
                    )
                    SettingToggleRow(
                        title = strings.reduceMotionLabel,
                        description = strings.reduceMotionDesc,
                        checked = state.reduceMotion,
                        onCheckedChange = onReduceMotionChange,
                    )
                }
            }
        }

        item {
            SectionHeader(strings.settingsNetworkSection)
            SurfaceCard {
                Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(
                            text = strings.ipFamilyLabel,
                            color = colors.textPrimary,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Medium,
                        )
                        NatkiDropletSegmentedBar(
                            items = IpFamilyMode.entries,
                            selected = state.ipFamily,
                            onSelect = onIpFamilyChange,
                            label = { mode ->
                                when (mode) {
                                    IpFamilyMode.AUTO -> strings.ipAuto
                                    IpFamilyMode.V4 -> strings.ipV4
                                    IpFamilyMode.V6 -> strings.ipV6
                                }
                            },
                            style = DropletStyle.ACCENT,
                        )
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(
                                text = strings.resetSessionTitle,
                                color = colors.textPrimary,
                                fontSize = 14.sp,
                                fontWeight = FontWeight.Medium,
                            )
                            Text(
                                text = strings.resetSessionDesc,
                                color = colors.textSecondary,
                                fontSize = 12.sp,
                            )
                        }
                        Button(
                            onClick = onResetYouTubeSession,
                            colors = ButtonDefaults.buttonColors(
                                containerColor = colors.surfaceHover,
                                contentColor = colors.textPrimary,
                            ),
                        ) {
                            Text(strings.resetSessionAction)
                        }
                    }
                }
            }
        }

        item {
            SectionHeader(strings.settingsUpdatesSection)
            SurfaceCard {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(
                        text = strings.installedVersionLabel(state.version),
                        color = colors.textSecondary,
                        fontSize = 12.sp,
                    )
                    SettingToggleRow(
                        title = strings.includeBetaLabel,
                        description = strings.includeBetaDesc,
                        checked = update.includeBeta,
                        onCheckedChange = onIncludeBetaChange,
                    )
                    update.statusText?.let { status ->
                        Text(
                            text = status,
                            color = if (update.availableUpdate != null) colors.accent else colors.textSecondary,
                            fontSize = 12.sp,
                        )
                    }
                    update.error?.let { err ->
                        Text(
                            text = err,
                            color = colors.errorText,
                            fontSize = 12.sp,
                        )
                    }
                    Spacer(Modifier.height(2.dp))
                    val available = update.availableUpdate
                    Button(
                        onClick = {
                            if (available != null) onOpenUpdateDialog() else onCheckForUpdates()
                        },
                        enabled = !update.isChecking && !update.isDownloading,
                        colors = ButtonDefaults.buttonColors(
                            containerColor = colors.accent,
                            contentColor = colors.accentInk,
                        ),
                    ) {
                        if (update.isChecking) {
                            CircularProgressIndicator(
                                color = colors.accentInk,
                                strokeWidth = 2.dp,
                                modifier = Modifier.size(16.dp),
                            )
                        } else {
                            Text(
                                text = if (available != null) {
                                    strings.updateTo(available.tagName)
                                } else {
                                    strings.checkForUpdates
                                },
                            )
                        }
                    }
                }
            }
        }

        item {
            SectionHeader(strings.settingsDiagnosticsSection)
            SurfaceCard {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        text = if (!lastCrash.isNullOrBlank()) {
                            strings.crashCapturedSummary(logEntries.size)
                        } else {
                            strings.logsRecordedSummary(logEntries.size)
                        },
                        color = if (!lastCrash.isNullOrBlank()) colors.errorText else colors.textSecondary,
                        fontSize = 12.sp,
                    )
                    Spacer(Modifier.height(2.dp))
                    Button(
                        onClick = onOpenDiagnostics,
                        colors = ButtonDefaults.buttonColors(
                            containerColor = colors.surfaceHover,
                            contentColor = colors.textPrimary,
                        ),
                    ) {
                        Text(strings.viewLogs)
                    }
                }
            }
        }

        item {
            SurfaceCard {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .size(34.dp)
                                .clip(RoundedCornerShape(8.dp))
                                .background(colors.artworkScrim)
                                .border(1.dp, colors.borderSubtle, RoundedCornerShape(8.dp)),
                            contentAlignment = Alignment.Center,
                        ) {
                            Image(
                                painter = painterResource(R.drawable.natki_logo),
                                contentDescription = "Natki",
                                contentScale = ContentScale.Fit,
                                modifier = Modifier.size(32.dp),
                            )
                        }
                        Text(
                            text = strings.aboutTitle,
                            color = colors.textPrimary,
                            fontSize = 15.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                    Text(
                        text = strings.aboutDescription(state.coreVersion),
                        color = colors.textTertiary,
                        fontSize = 12.sp,
                        lineHeight = 17.sp,
                    )
                }
            }
        }

        item {
            SurfaceCard {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        text = strings.roadmapTitle,
                        color = colors.textPrimary,
                        fontSize = 15.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                    Text(
                        text = strings.roadmapBody,
                        color = colors.textSecondary,
                        fontSize = 12.sp,
                        lineHeight = 19.sp,
                    )
                }
            }
        }
    }
}

@Composable
private fun SectionHeader(title: String) {
    Text(
        text = title,
        color = NatkiTheme.colors.textTertiary,
        fontSize = 12.sp,
        fontWeight = FontWeight.SemiBold,
        modifier = Modifier.padding(start = 4.dp, bottom = 6.dp),
    )
}

@Composable
internal fun SettingToggleRow(
    title: String,
    description: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    val colors = NatkiTheme.colors
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
            Text(
                text = title,
                color = colors.textPrimary,
                fontSize = 14.sp,
                fontWeight = FontWeight.Medium,
            )
            Text(
                text = description,
                color = colors.textSecondary,
                fontSize = 12.sp,
                lineHeight = 16.sp,
            )
        }
        Switch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            colors = SwitchDefaults.colors(
                checkedThumbColor = colors.accentInk,
                checkedTrackColor = colors.accent,
                uncheckedThumbColor = colors.textSecondary,
                uncheckedTrackColor = colors.surfaceHover,
            ),
        )
    }
}
