package app.natki.mobile.ui.guide

import androidx.annotation.DrawableRes
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.slideInHorizontally
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.i18n.AppLanguage
import app.natki.mobile.importer.ImportPhase
import app.natki.mobile.ui.GlassDisc
import app.natki.mobile.ui.Glyph
import app.natki.mobile.ui.NatkiField
import app.natki.mobile.ui.NatkiPill
import app.natki.mobile.ui.NatkiUiState
import app.natki.mobile.ui.PairingSheet
import app.natki.mobile.ui.PillTone
import app.natki.mobile.ui.PlayerLooks
import app.natki.mobile.ui.ProfileCard
import app.natki.mobile.ui.SettingRow
import app.natki.mobile.ui.SettingsGroup
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.Swap
import app.natki.mobile.ui.syncNote
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography

private val EDGE = 20.dp
private val SMALL_PLANET = 88.dp
private val MOST_WIDE = 520.dp

/** The pages in front of the practice. The planet stands in the middle first, and over each title after that. */
@Composable
internal fun WelcomePages(step: GuideStep, ui: NatkiUiState, actions: GuideActions) {
    val planet = LocalGuidePlanet.current
    SideEffect { planet.lit = 1f }
    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding().imePadding()) {
        val isWide = maxWidth > maxHeight
        val isHello = step == GuideStep.HELLO
        // With little height the words and buttons need it more than the planet does
        val isLow = maxHeight < 640.dp
        val helloTop = maxHeight * (if (isLow) 0.05f else 0.13f)
        val helloSide = min(maxWidth * 0.62f, maxHeight * (if (isWide) 0.62f else 0.36f))
        val side = if (isHello) helloSide else SMALL_PLANET
        val left = when {
            !isHello -> EDGE - 8.dp
            isWide -> maxWidth * 0.25f - side / 2
            else -> (maxWidth - side) / 2
        }
        val top = when {
            !isHello -> 8.dp
            isWide -> (maxHeight - side) / 2
            else -> helloTop
        }
        Box(Modifier.offset(left, top).size(side).onGloballyPositioned { planet.place = it.boundsInRoot() })
        Swap(
            state = step,
            keeps = { true },
            comes = { slideInHorizontally(NatkiMotion.close()) { if ((targetState as GuideStep).ordinal > (initialState as GuideStep).ordinal) it / 8 else -it / 8 } },
        ) { shown ->
            when {
                shown == GuideStep.HELLO && isWide -> Box(Modifier.fillMaxSize().padding(start = maxWidth / 2), contentAlignment = Alignment.Center) { Hello(ui.language, actions, Modifier.padding(EDGE)) }
                shown == GuideStep.HELLO -> Hello(ui.language, actions, Modifier.fillMaxSize().padding(top = helloTop + helloSide + if (isLow) 14.dp else 28.dp).padding(horizontal = EDGE))
                else -> {
                    val beside = if (isWide) Modifier.padding(start = SMALL_PLANET + 8.dp) else Modifier
                    Column(Modifier.fillMaxSize().then(beside)) {
                        Column(
                            modifier = Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).widthIn(max = MOST_WIDE).padding(horizontal = EDGE)
                                .padding(top = if (isWide) 16.dp else SMALL_PLANET + 22.dp, bottom = 16.dp),
                        ) {
                            when (shown) {
                                GuideStep.MUSIC -> MusicPage(ui, actions)
                                GuideStep.NAME -> NamePage(ui, actions)
                                GuideStep.LOOK -> LookPage(ui, actions)
                                else -> Unit
                            }
                        }
                        Footer(shown, actions)
                    }
                }
            }
        }
    }
}

@Composable
private fun Hello(language: AppLanguage, actions: GuideActions, modifier: Modifier) {
    val colors = NatkiTheme.colors
    val words = NatkiTheme.strings.guide
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally) {
        Text(words.hello, style = NatkiTypography.display(31f, colors.textPrimary), textAlign = TextAlign.Center, modifier = Modifier.semantics { heading() })
        Text(words.helloNote, color = colors.textSecondary, fontSize = 15.sp, lineHeight = 21.sp, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 10.dp, bottom = 26.dp))
        NatkiDropletSegmentedBar(items = AppLanguage.entries, selected = language, onSelect = actions.setLanguage, label = { it.nativeLabel }, modifier = Modifier.widthIn(max = 380.dp))
        Spacer(Modifier.height(16.dp))
        Spacer(Modifier.weight(1f, fill = false).height(200.dp))
        NatkiPill({ actions.go(Guide.Tour(GuideStep.MUSIC)) }, Modifier.fillMaxWidth(), words.start, tone = PillTone.MAIN)
        NatkiPill({ actions.close(false) }, Modifier.padding(top = 4.dp, bottom = 12.dp), words.skip)
    }
}

@Composable
private fun Heading(title: String, note: String) {
    val colors = NatkiTheme.colors
    Text(title, style = NatkiTypography.display(28f, colors.textPrimary), modifier = Modifier.semantics { heading() })
    Text(note, color = colors.textSecondary, fontSize = 14.5.sp, lineHeight = 20.sp, modifier = Modifier.padding(top = 8.dp, bottom = 22.dp))
}

@Composable
private fun MusicPage(ui: NatkiUiState, actions: GuideActions) {
    val strings = NatkiTheme.strings
    val words = strings.guide
    val linked by actions.link.state.collectAsState()
    val syncing by actions.sync.state.collectAsState()
    val computer = linked.computer
    var isAsked by rememberSaveable { mutableStateOf(false) }
    // Whoever pairs from here came for the library
    LaunchedEffect(computer?.id) { if (isAsked && computer != null && !syncing.isShared) actions.sync.sync() }
    val pair = {
        isAsked = true
        actions.link.startPairing()
    }
    Heading(words.music, words.musicNote)
    SettingsGroup({ SettingRow(R.drawable.ic_youtube_music, "YouTube Music", note = words.youTubeNote) { Ready() } })
    Spacer(Modifier.height(14.dp))
    SettingsGroup(
        {
            if (computer == null) {
                SourceRow(R.drawable.ic_computer, words.computer, words.computerNote, isReady = false, onClick = pair)
            } else {
                SettingRow(R.drawable.ic_computer, computer.name, note = syncNote(syncing, syncing.problem, strings), noteColor = if (syncing.problem != null) NatkiTheme.colors.warnText else NatkiTheme.colors.textSecondary) {
                    if (syncing.isShared && syncing.problem == null) Ready() else NatkiPill(actions.sync::sync, label = words.fetch, enabled = !syncing.isRunning, tone = PillTone.MAIN)
                }
            }
        },
        {
            val import = ui.importLink.state
            SourceRow(
                icon = R.drawable.ic_spotify,
                title = words.links,
                note = if (import.isRunning) import.progressText(strings.importLink) else words.linksNote,
                isReady = import.phase == ImportPhase.DONE && import.found > 0,
                onClick = actions.importMusic,
            )
        },
    )
    linked.pairing?.let { PairingSheet(it, actions.link) }
}

@Composable
private fun SourceRow(@DrawableRes icon: Int, title: String, note: String, isReady: Boolean, onClick: () -> Unit) {
    SettingRow(icon, title, Modifier.clickable(onClick = onClick), note) {
        if (isReady) Ready() else Glyph(R.drawable.ic_chevron, null, NatkiTheme.colors.textTertiary, 16.dp)
    }
}

@Composable
private fun Ready() {
    val colors = NatkiTheme.colors
    Box(Modifier.size(22.dp).clip(CircleShape).background(colors.accent), contentAlignment = Alignment.Center) { Glyph(R.drawable.ic_check, null, colors.accentInk, 11.dp) }
}

@Composable
private fun NamePage(ui: NatkiUiState, actions: GuideActions) {
    val words = NatkiTheme.strings.guide
    // The profile leaves out the space one is still typing behind
    var name by rememberSaveable { mutableStateOf(ui.profile.name) }
    Heading(words.name, words.nameNote)
    NatkiField(
        value = name,
        onValueChange = {
            name = it
            actions.profile.setName(it)
        },
        placeholder = NatkiTheme.strings.screens.profile.namePlaceholder,
    )
    Spacer(Modifier.height(18.dp))
    ProfileCard(ui, actions.profile, isNamedHere = false)
}

@Composable
private fun LookPage(ui: NatkiUiState, actions: GuideActions) {
    val words = NatkiTheme.strings.guide
    val context = LocalContext.current
    val song = remember { sampleSongs(context).first() }
    Heading(words.look, words.lookNote)
    SettingsGroup({ PlayerLooks(song, ui.playbackPrefs.look, actions.setLook) })
}

/** Back, where one is, and on. It stays while the pages change above it. */
@Composable
private fun Footer(step: GuideStep, actions: GuideActions) {
    val strings = NatkiTheme.strings
    Row(
        modifier = Modifier.fillMaxWidth().padding(start = EDGE - 4.dp, end = EDGE, top = 6.dp, bottom = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        GlassDisc(R.drawable.ic_arrow_left, strings.back, { step.before?.let { actions.go(Guide.Tour(it)) } })
        Row(Modifier.weight(1f).clearAndSetSemantics {}, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            GuideStep.entries.drop(1).forEach { Dot(isHere = it == step) }
        }
        NatkiPill({ step.next?.let { actions.go(Guide.Tour(it)) } }, label = strings.guide.next, tone = PillTone.MAIN)
    }
}

@Composable
private fun Dot(isHere: Boolean) {
    val colors = NatkiTheme.colors
    val width: Dp by animateDpAsState(if (isHere) 18.dp else 6.dp, label = "dot")
    Box(Modifier.size(width, 6.dp).clip(CircleShape).background(if (isHere) colors.textPrimary else colors.textTertiary))
}
