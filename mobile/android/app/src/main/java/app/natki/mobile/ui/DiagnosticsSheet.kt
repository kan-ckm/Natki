package app.natki.mobile.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.FileProvider
import app.natki.mobile.R
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.LogLevel
import app.natki.mobile.diag.LogRingBuffer
import app.natki.mobile.diag.NatkiLog
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography

private enum class LogFilter {
    ALL,
    ERRORS,
    PLAYBACK,
    CORE,
    UPDATE,
    CRASH,
}

@Composable
fun DiagnosticsSheet(
    onDismiss: () -> Unit,
    onFeedback: (String) -> Unit,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val context = LocalContext.current
    val entries by NatkiLog.entries.collectAsState()
    val lastCrash by NatkiLog.lastCrash.collectAsState()
    var filter by remember { mutableStateOf(LogFilter.ALL) }
    var expandCrash by remember { mutableStateOf(false) }

    val filtered = remember(entries, filter) {
        when (filter) {
            LogFilter.ALL -> entries
            LogFilter.ERRORS -> LogRingBuffer.filter(entries, errorsOnly = true)
            LogFilter.PLAYBACK -> LogRingBuffer.filter(entries, category = LogCategory.PLAYBACK)
            LogFilter.CORE -> LogRingBuffer.filter(entries, category = LogCategory.CORE)
            LogFilter.UPDATE -> LogRingBuffer.filter(entries, category = LogCategory.UPDATE)
            LogFilter.CRASH -> LogRingBuffer.filter(entries, category = LogCategory.CRASH)
        }
    }

    val listState = rememberLazyListState()
    LaunchedEffect(filtered.size) {
        if (filtered.isNotEmpty()) {
            listState.scrollToItem(filtered.lastIndex)
        }
    }

    NatkiSheet(onDismiss, title = strings.diagnosticsTitle) {
        Text(
            text = strings.diagnosticsSubtitle(filtered.size, entries.size),
            style = NatkiTypography.mono(11f, colors.textTertiary),
            modifier = Modifier.padding(horizontal = 8.dp),
        )
        if (!lastCrash.isNullOrBlank()) {
            val shape = RoundedCornerShape(12.dp)
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(colors.errorSurface)
                    .border(1.dp, colors.errorText.copy(alpha = 0.35f), shape)
                    .clickable { expandCrash = !expandCrash }
                    .padding(12.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = if (expandCrash) strings.crashBannerExpanded else strings.crashBannerCollapsed,
                    color = colors.errorText,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                )
                if (expandCrash) {
                    Text(
                        text = lastCrash.orEmpty().take(3000),
                        color = colors.textPrimary,
                        fontSize = 10.sp,
                        fontFamily = FontFamily.Monospace,
                        lineHeight = 14.sp,
                        maxLines = 18,
                    )
                }
            }
        }

        Row(modifier = Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            LogFilter.entries.forEach { entry ->
                val label = when (entry) {
                    LogFilter.ALL -> strings.filterAll
                    LogFilter.ERRORS -> strings.filterErrors
                    LogFilter.PLAYBACK -> strings.filterPlayback
                    LogFilter.CORE -> strings.filterCore
                    LogFilter.UPDATE -> strings.filterUpdate
                    LogFilter.CRASH -> strings.filterCrash
                }
                NatkiPill(onClick = { filter = entry }, label = label, tone = if (filter == entry) PillTone.MAIN else PillTone.QUIET)
            }
        }

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 240.dp, max = 380.dp)
                .clip(RoundedCornerShape(12.dp))
                .background(colors.surface)
                .border(1.dp, colors.borderSubtle, RoundedCornerShape(12.dp))
                .padding(10.dp),
        ) {
            if (filtered.isEmpty()) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(220.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = strings.noMatchingLogs,
                        color = colors.textTertiary,
                        fontSize = 13.sp,
                    )
                }
            } else {
                LazyColumn(
                    state = listState,
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    items(filtered, key = { it.id }) { item ->
                        val levelColor = when {
                            item.category == LogCategory.CRASH || item.level == LogLevel.ERROR -> colors.errorText
                            item.level == LogLevel.WARN -> colors.warnText
                            else -> colors.textSecondary
                        }
                        Column(modifier = Modifier.fillMaxWidth()) {
                            Text(
                                text = "${item.timestamp} [${item.level.name}/${item.category.name}]",
                                color = levelColor,
                                fontSize = 10.sp,
                                fontFamily = FontFamily.Monospace,
                                fontWeight = FontWeight.SemiBold,
                            )
                            Text(
                                text = item.message,
                                color = colors.textPrimary,
                                fontSize = 11.sp,
                                fontFamily = FontFamily.Monospace,
                                lineHeight = 14.sp,
                            )
                            if (!item.details.isNullOrBlank()) {
                                Text(
                                    text = item.details,
                                    color = colors.textTertiary,
                                    fontSize = 10.sp,
                                    fontFamily = FontFamily.Monospace,
                                    lineHeight = 13.sp,
                                )
                            }
                        }
                    }
                }
            }
        }

        val hasLogs = entries.isNotEmpty() || !lastCrash.isNullOrBlank()
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            NatkiPill(
                onClick = {
                    val report = NatkiLog.buildExportText(includeLastCrash = true)
                    val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                    cm.setPrimaryClip(ClipData.newPlainText("Natki Diagnostics", report))
                    onFeedback(strings.logsCopied)
                },
                label = strings.copy,
                icon = R.drawable.ic_copy,
                enabled = hasLogs,
            )
            NatkiPill(
                onClick = { shareLogs(context, strings.shareDiagnosticsTitle) { onFeedback(strings.logsShareFailed(it)) } },
                label = strings.share,
                icon = R.drawable.ic_share,
                enabled = hasLogs,
            )
            Spacer(Modifier.weight(1f))
            NatkiPill(
                onClick = {
                    NatkiLog.clear(context)
                    onFeedback(strings.logsCleared)
                },
                icon = R.drawable.ic_trash,
                iconLabel = strings.clear,
                enabled = hasLogs,
            )
        }
    }
}

private fun shareLogs(context: Context, title: String, onFailed: (String) -> Unit) {
    runCatching {
        val file = NatkiLog.writeExportFile(context)
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
        val intent = Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_STREAM, uri)
            putExtra(Intent.EXTRA_SUBJECT, "Natki Mobile diagnostics")
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        context.startActivity(Intent.createChooser(intent, title))
    }.onFailure { onFailed(it.message.orEmpty()) }
}
