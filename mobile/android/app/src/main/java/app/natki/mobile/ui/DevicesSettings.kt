package app.natki.mobile.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.keyframes
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleStartEffect
import app.natki.mobile.R
import app.natki.mobile.core.link.AccountSharing
import app.natki.mobile.core.link.Brought
import app.natki.mobile.core.link.ComputerLink
import app.natki.mobile.core.link.LibrarySync
import app.natki.mobile.core.link.LinkProblem
import app.natki.mobile.core.link.LinkState
import app.natki.mobile.core.link.Nearby
import app.natki.mobile.core.link.Pairing
import app.natki.mobile.core.link.Presence
import app.natki.mobile.core.link.SyncState
import app.natki.mobile.core.link.phoneName
import app.natki.mobile.i18n.NatkiStrings
import app.natki.mobile.ui.components.NatkiDialog
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.components.WaveShape
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import kotlin.math.PI
import kotlin.math.sin

const val CODE_DIGITS = 6

/** What was typed or pasted, without the spaces people put into a code. */
internal fun codeDigits(typed: String): String = typed.filter { it in '0'..'9' }.take(CODE_DIGITS)

internal fun presenceLabel(state: LinkState, strings: NatkiStrings): String = strings.devices.run {
    when {
        state.computer == null -> none
        state.presence == Presence.NEAR -> connected
        state.presence == Presence.AWAY -> notThere
        state.presence == Presence.BLOCKED -> blocked
        state.presence == Presence.FORGOTTEN -> forgotten
        else -> looking
    }
}

/** One line for how it went, or how it stands. */
internal fun syncNote(sync: SyncState, problem: LinkProblem?, strings: NatkiStrings): String = strings.devices.run {
    when {
        sync.isRunning -> syncing
        problem != null -> syncProblem(problem)
        sync.brought != null -> if (sync.brought.isEmpty) allSame else brought(sync.brought.likes.size, sync.brought.playlists.size)
        sync.isShared -> syncedAt(shortTime(sync.memory.syncedAtMs))
        else -> syncWhat
    }
}

internal fun shortTime(atMs: Long): String {
    val at = Instant.ofEpochMilli(atMs).atZone(ZoneId.systemDefault())
    return at.format(DateTimeFormatter.ofPattern(if (at.toLocalDate() == LocalDate.now()) "HH:mm" else "d/M HH:mm"))
}

@Composable
fun DevicesSettings(link: ComputerLink, sync: LibrarySync, isAuto: Boolean, setAuto: (Boolean) -> Unit, sharesAccounts: Boolean, setSharesAccounts: (Boolean) -> Unit, justCame: @Composable (Brought) -> Unit) {
    val state by link.state.collectAsState()
    val syncing by sync.state.collectAsState()
    val strings = NatkiTheme.strings
    val words = strings.devices
    val colors = NatkiTheme.colors
    val computer = state.computer
    var unpairing by rememberSaveable { mutableStateOf(false) }
    var undoing by rememberSaveable { mutableStateOf(false) }
    LifecycleStartEffect(computer?.id) {
        if (computer != null) link.look()
        onStopOrDispose {}
    }
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        SettingPicture { LinkPicture(state.presence, Modifier.fillMaxWidth().height(150.dp).padding(horizontal = 40.dp, vertical = 38.dp), syncing.isRunning) }
        when {
            !state.isRead -> Unit
            computer == null -> NatkiPill(link::startPairing, Modifier.fillMaxWidth(), words.pair, R.drawable.ic_link, tone = PillTone.MAIN)
            else -> {
                SettingsGroup(
                    {
                        SettingRow(R.drawable.ic_link, computer.name, note = presenceLabel(state, strings), noteColor = if (state.presence == Presence.FORGOTTEN || state.presence == Presence.BLOCKED) colors.warnText else colors.textSecondary) {
                            when (state.presence) {
                                Presence.NEAR -> Box(Modifier.padding(end = 6.dp).size(9.dp).clip(CircleShape).background(colors.accent))
                                Presence.AWAY, Presence.BLOCKED -> NatkiPill({ link.look() }, label = strings.retry)
                                Presence.FORGOTTEN -> NatkiPill(link::startPairing, label = words.pairAgain, tone = PillTone.MAIN)
                                else -> Unit
                            }
                        }
                    },
                    {
                        // The row above already says when the computer can't be reached
                        val problem = syncing.problem.takeIf { state.presence == Presence.NEAR }
                        SettingRow(R.drawable.ic_update, words.sync, note = syncNote(syncing, problem, strings), noteColor = if (problem != null) colors.warnText else colors.textSecondary) {
                            NatkiPill(sync::sync, label = words.syncNow, enabled = !syncing.isRunning, tone = if (syncing.isShared) PillTone.QUIET else PillTone.MAIN)
                        }
                    },
                    { SettingToggleRow(R.drawable.ic_wifi, words.autoSync, null, isAuto, setAuto) },
                    {
                        // Both have to say yes, since a sign-in is as good as the account
                        val waits = when (syncing.accounts.takeIf { sharesAccounts }) {
                            AccountSharing.WAITING -> words.allowThere
                            AccountSharing.TOO_OLD -> words.syncProblem(LinkProblem.TOO_OLD)
                            else -> null
                        }
                        SettingToggleRow(R.drawable.ic_profile, words.shareAccounts, waits, sharesAccounts, setSharesAccounts)
                    },
                )
                syncing.brought?.let { justCame(it) }
                if (syncing.memory.undoUntilMs > System.currentTimeMillis()) {
                    NatkiPill({ undoing = true }, label = words.undoFirst, enabled = !syncing.isRunning)
                }
                NatkiPill({ unpairing = true }, label = words.unpair, tone = PillTone.DANGER)
            }
        }
    }
    state.pairing?.let { PairingSheet(it, link) }
    if (undoing) {
        NatkiDialog(
            title = words.undoTitle,
            onDismiss = { undoing = false },
            confirm = words.undo,
            onConfirm = {
                undoing = false
                sync.undo()
            },
            danger = true,
        ) { Text(words.undoNote, color = colors.textSecondary, fontSize = 14.sp, lineHeight = 20.sp) }
    }
    if (unpairing && computer != null) {
        NatkiDialog(
            title = words.unpairTitle(computer.name),
            onDismiss = { unpairing = false },
            confirm = words.unpair,
            onConfirm = {
                unpairing = false
                link.unpair()
            },
            danger = true,
        ) { Text(words.unpairNote, color = colors.textSecondary, fontSize = 14.sp) }
    }
}

private enum class PairingWay { SCAN, TYPE, SHOW }

/** Whichever device is at hand: this phone reads the computer's code, by camera or typed, or shows one for the computer. */
@Composable
internal fun PairingSheet(pairing: Pairing, link: ComputerLink) {
    val words = NatkiTheme.strings.devices
    val colors = NatkiTheme.colors
    val context = LocalContext.current
    val ways = remember { if (hasCamera(context)) PairingWay.entries else PairingWay.entries - PairingWay.SCAN }
    var way by rememberSaveable { mutableStateOf(ways.first()) }
    NatkiSheet(onDismiss = link::stopPairing, title = words.pair) {
        Text(words.howTo, color = colors.textSecondary, fontSize = 13.sp, lineHeight = 18.sp, modifier = Modifier.padding(horizontal = 8.dp).padding(bottom = 6.dp))
        NatkiDropletSegmentedBar(
            items = ways,
            selected = way,
            onSelect = {
                way = it
                link.clearProblem()
            },
            label = {
                when (it) {
                    PairingWay.SCAN -> words.scan
                    PairingWay.TYPE -> words.typeCode
                    PairingWay.SHOW -> words.showCode
                }
            },
        )
        when (way) {
            PairingWay.SCAN -> {
                CodeScanner(pairing.isBusy, link::scanned)
                Trouble(pairing.problem)
            }
            PairingWay.TYPE -> TypedCode(pairing, link)
            PairingWay.SHOW -> OwnCode(pairing, link)
        }
    }
}

/** The code goes in right away. Which computer it is for only has to be told when there are several. */
@Composable
private fun TypedCode(pairing: Pairing, link: ComputerLink) {
    val words = NatkiTheme.strings.devices
    var code by remember { mutableStateOf("") }
    val target = pairing.target
    // Typed before its computer turned up, or before it was picked: it is sent as soon as there is one
    LaunchedEffect(code, target?.id) { if (code.length == CODE_DIGITS && target != null) link.submit(code) }
    Code(pairing, code, type = { code = it }, again = { link.submit(code) })
    Trouble(pairing.problem ?: pairing.targetProblem)
    SheetGroup {
        if (pairing.found.isEmpty()) {
            Row(Modifier.fillMaxWidth().height(60.dp).padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                Searching(Modifier.size(width = 40.dp, height = 22.dp))
                Text(words.looking, color = NatkiTheme.colors.textSecondary, fontSize = 14.5.sp)
            }
        }
        pairing.found.forEach { FoundComputer(it, isTarget = it == target) { link.pick(it) } }
    }
    key(pairing.picked) { Address(pairing, link::pickAddress) }
}

/** For the computer to type. This phone can be called only while this is on screen. */
@Composable
private fun OwnCode(pairing: Pairing, link: ComputerLink) {
    val context = LocalContext.current
    val name = remember { phoneName(context) }
    LifecycleStartEffect(Unit) {
        link.showCode()
        onStopOrDispose { link.hideCode() }
    }
    val digits = pairing.shown?.digits.orEmpty()
    Box(Modifier.clearAndSetSemantics { contentDescription = digits.toList().joinToString(" ") }) { DigitBoxes(digits, isWrong = false) }
    Text(
        listOfNotNull(name, pairing.shown?.address).joinToString("  ·  "),
        style = NatkiTypography.mono(12.5f, NatkiTheme.colors.textSecondary),
        modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
    )
    Trouble(pairing.problem)
}

@Composable
private fun FoundComputer(computer: Nearby, isTarget: Boolean, pick: () -> Unit) {
    val colors = NatkiTheme.colors
    Row(
        modifier = Modifier.fillMaxWidth().selectable(isTarget, role = Role.RadioButton, onClick = pick).height(60.dp).padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Canvas(Modifier.size(width = 40.dp, height = 27.dp)) { drawComputer(Offset.Zero, size, colors.textPrimary) }
        Text(computer.name, color = colors.textPrimary, fontSize = 15.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        if (isTarget) Glyph(R.drawable.ic_check, null, colors.accent, 16.dp)
    }
}

/** For a Wi‑Fi that hides devices from each other, the computer shows its address next to the code. */
@Composable
private fun Address(pairing: Pairing, go: (String) -> Unit) {
    val words = NatkiTheme.strings.devices
    var typing by remember { mutableStateOf(false) }
    var address by remember { mutableStateOf("") }
    if (!typing) {
        NatkiPill({ typing = true }, label = words.typeAddress)
        return
    }
    val focus = remember { FocusRequester() }
    val send = { if (address.isNotBlank() && !pairing.isBusy) go(address) }
    LaunchedEffect(Unit) { focus.requestFocus() }
    NatkiField(
        value = address,
        onValueChange = { address = it },
        placeholder = words.addressExample,
        modifier = Modifier.focusRequester(focus),
        // The plain number pad has no dot on many keyboards
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
        keyboardActions = KeyboardActions(onGo = { send() }),
        trailing = { GlyphButton(R.drawable.ic_chevron, words.typeAddress, { send() }, size = 16.dp) },
    )
}

/** Six boxes, they send themselves off once they are full. */
@Composable
private fun Code(pairing: Pairing, code: String, type: (String) -> Unit, again: () -> Unit) {
    val words = NatkiTheme.strings.devices
    val calm = NatkiTheme.reduceMotion
    val focus = remember { FocusRequester() }
    val shake = remember { Animatable(0f) }
    // Back here as well once an address has led to a computer
    LaunchedEffect(pairing.picked) { focus.requestFocus() }
    LaunchedEffect(pairing.misses) {
        if (pairing.misses == 0) return@LaunchedEffect
        if (!calm) {
            shake.animateTo(0f, keyframes {
                durationMillis = 320
                -9f at 50
                8f at 120
                -5f at 190
                3f at 255
            })
        }
        type("")
    }
    BasicTextField(
        value = code,
        onValueChange = { if (!pairing.isBusy) type(codeDigits(it)) },
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { if (code.length == CODE_DIGITS) again() }),
        modifier = Modifier
            .fillMaxWidth()
            .focusRequester(focus)
            .semantics { contentDescription = words.code }
            .graphicsLayer {
                translationX = shake.value.dp.toPx()
                alpha = if (pairing.isBusy) 0.5f else 1f
            },
        decorationBox = { DigitBoxes(code, isWrong = pairing.problem == LinkProblem.WRONG_CODE && code.isEmpty()) },
    )
}

@Composable
private fun DigitBoxes(code: String, isWrong: Boolean) {
    val colors = NatkiTheme.colors
    val shape = RoundedCornerShape(14.dp)
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        repeat(CODE_DIGITS) { at ->
            val rim = if (isWrong) colors.errorText else if (at == code.length) colors.accent else colors.borderGlass
            Box(Modifier.weight(1f).height(58.dp).clip(shape).background(colors.onGlass).border(1.dp, rim, shape), contentAlignment = Alignment.Center) {
                Text(code.getOrNull(at)?.toString().orEmpty(), style = NatkiTypography.mono(23f, colors.textPrimary, FontWeight.Bold), textAlign = TextAlign.Center)
            }
        }
    }
}

@Composable
private fun Trouble(problem: LinkProblem?) {
    if (problem == null) return
    Text(
        NatkiTheme.strings.devices.problem(problem),
        color = NatkiTheme.colors.errorText,
        fontSize = 13.sp,
        lineHeight = 18.sp,
        modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp).semantics { liveRegion = LiveRegionMode.Polite },
    )
}

/** A few bars that go up and down while something is being looked for. */
@Composable
private fun Searching(modifier: Modifier) {
    val colors = NatkiTheme.colors
    val at = waveTurn(isMoving = true)
    Canvas(modifier) { drawWave(0f, size.width, colors.textSecondary, 7, at) }
}

/** This phone and the computer, with the sound between them: dots until they are paired, a wave when they hear each other, one that moves while they talk. */
@Composable
fun LinkPicture(presence: Presence, modifier: Modifier, isSyncing: Boolean = false) {
    val colors = NatkiTheme.colors
    val at = waveTurn(isMoving = presence == Presence.LOOKING || isSyncing)
    Canvas(modifier) {
        val phone = Size(size.height * 0.52f, size.height)
        val computer = Size(size.height * 1.5f, size.height)
        drawPhone(Offset.Zero, phone, colors.textPrimary)
        drawComputer(Offset(size.width - computer.width, 0f), computer, colors.textPrimary)
        val gap = size.height * 0.24f
        val from = phone.width + gap
        val to = size.width - computer.width - gap
        when (presence) {
            Presence.NEAR -> drawWave(from, to, colors.accent, 13, at)
            Presence.LOOKING -> drawWave(from, to, colors.textSecondary, 13, at)
            else -> repeat(5) { drawCircle(colors.textTertiary, size.height * 0.025f, Offset(from + (to - from) * it / 4f, center.y)) }
        }
    }
}

/** Goes from 0 to 1 over and over. Nothing at all when it stands still, so that no frame is drawn for it. */
@Composable
internal fun waveTurn(isMoving: Boolean): (() -> Float)? {
    if (!isMoving || NatkiTheme.reduceMotion) return null
    val turn = rememberInfiniteTransition(label = "looking").animateFloat(0f, 1f, infiniteRepeatable(tween(1_400, easing = LinearEasing), RepeatMode.Restart), label = "turn")
    return { turn.value }
}

private val WAVE = WaveShape.heights("natki-link", 64)

internal fun DrawScope.drawWave(from: Float, to: Float, ink: Color, bars: Int, turn: (() -> Float)?) {
    val step = (to - from) / bars
    val wide = step * 0.46f
    val at = turn?.invoke()
    repeat(bars) { bar ->
        val swell = if (at == null) 1f else 0.5f + 0.5f * sin((at - bar / bars.toFloat()) * 2 * PI.toFloat())
        val high = (size.height * 0.62f * (0.35f + 0.65f * WAVE[bar]) * (0.45f + 0.55f * swell)).coerceAtLeast(wide)
        drawRoundRect(ink, Offset(from + step * bar + (step - wide) / 2f, (size.height - high) / 2f), Size(wide, high), CornerRadius(wide / 2f))
    }
}

private fun DrawScope.drawPhone(at: Offset, size: Size, ink: Color) {
    val line = size.height * 0.045f
    drawRoundRect(ink, at + Offset(line / 2, line / 2), Size(size.width - line, size.height - line), CornerRadius(size.width * 0.2f), Stroke(line))
    drawRoundRect(ink, at + Offset(size.width * 0.36f, size.height * 0.88f), Size(size.width * 0.28f, line * 0.8f), CornerRadius(line))
}

private fun DrawScope.drawComputer(at: Offset, size: Size, ink: Color) {
    val line = size.height * 0.055f
    val side = size.width * 0.1f
    drawRoundRect(ink, at + Offset(side + line / 2, line / 2), Size(size.width - side * 2 - line, size.height * 0.84f - line), CornerRadius(size.height * 0.09f), Stroke(line))
    drawRoundRect(ink, at + Offset(0f, size.height * 0.9f), Size(size.width, size.height * 0.1f), CornerRadius(size.height * 0.05f))
}
