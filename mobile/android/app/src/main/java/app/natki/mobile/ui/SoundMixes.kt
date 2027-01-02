package app.natki.mobile.ui

import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.EqPrefs
import app.natki.mobile.core.MOST_MIXES
import app.natki.mobile.core.PlaybackPrefs
import app.natki.mobile.core.SongTuning
import app.natki.mobile.core.SoundMix
import app.natki.mobile.core.SoundPrefs
import app.natki.mobile.core.StarterMix
import app.natki.mobile.core.Track
import app.natki.mobile.core.keeping
import app.natki.mobile.core.soundsLike
import app.natki.mobile.core.withMix
import app.natki.mobile.core.withMixAt
import app.natki.mobile.core.withoutMix
import app.natki.mobile.i18n.SoundStrings
import app.natki.mobile.ui.components.NatkiDropletSegmentedBar
import app.natki.mobile.ui.components.NatkiMenu
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.components.rememberPress
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import java.util.UUID
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.sin
import kotlinx.coroutines.delay

/** What the Audio Lab works on: the sound of every song, or the one the song that plays has for itself. */
class Lab(val prefs: PlaybackPrefs, val sound: LabSound, tuning: SongTuning, private val change: (PlaybackPrefs) -> Unit, private val tune: (Track, SongTuning) -> Unit) {
    private val tuning = tuning.takeIf { sound.song != null } ?: SongTuning()
    val isForSong = this.tuning.sound != null

    /** How everything is set. With the main switch off it isn't what is heard. */
    val now: SoundPrefs = this.tuning.sound ?: prefs.sound

    private fun put(to: SoundPrefs, prefs: PlaybackPrefs = this.prefs) {
        if (isForSong) {
            if (prefs != this.prefs) change(prefs)
            forSong(to)
        } else {
            change(prefs.copy(sound = to))
        }
    }

    /** Whoever moves something wants to hear it. */
    fun set(to: SoundPrefs) = put(to.copy(isBypassed = false))

    fun setOn(isOn: Boolean) = put(now.copy(isBypassed = !isOn))

    fun use(mix: SoundMix) = put(mix.sound.copy(mixId = mix.id))

    fun keep(name: String) {
        val id = UUID.randomUUID().toString()
        put(now.copy(mixId = id), prefs.keeping(id, name, now))
    }

    fun change(mix: SoundMix) = change(prefs.withMix(mix))

    fun remove(mix: SoundMix) = change(prefs.withoutMix(mix.id))

    fun bringBack(place: Int, mix: SoundMix) = change(prefs.withMixAt(place, mix))

    /** From here on the song has [own] and the others keep what they have; null and it sounds like them again. */
    fun forSong(own: SoundPrefs?) {
        sound.song?.let { tune(it, tuning.copy(sound = own)) }
    }
}

/** What is on, as short as a name should be. */
private fun SoundPrefs.nameFor(words: SoundStrings, most: Int = 2): String = listOfNotNull(
    words.orbit.takeIf { orbit.isOn },
    (room.preset?.let(words.roomPreset) ?: words.room).takeIf { room.isOn },
    (eq.preset?.let(words.preset) ?: words.equalizer).takeIf { eq.isHeard },
    words.stereo.takeIf { !stereo.isPlain },
    words.loudness.takeIf { loudness.isOn },
).take(most).joinToString(" · ")

/** Their own first, then those that were there from the beginning. */
@Composable
private fun Lab.allMixes(): List<SoundMix> {
    val words = NatkiTheme.strings.screens.settings.sound
    return remember(prefs.mixes, words) { prefs.mixes + StarterMix.entries.map { SoundMix(it.id, it.sound.nameFor(words, most = 1), it.sound) } }
}

/** The mix that sounds just like this. Two may, then the one that was picked. */
private fun List<SoundMix>.like(sound: SoundPrefs): SoundMix? =
    takeIf { sound.isSet }?.filter { it.sound.soundsLike(sound) }?.let { same -> same.firstOrNull { it.id == sound.mixId } ?: same.firstOrNull() }

@Composable
internal fun LabHeading(title: String) = Text(
    title,
    Modifier.padding(start = 4.dp, top = 22.dp, bottom = 10.dp).semantics { heading() },
    color = NatkiTheme.colors.textPrimary,
    fontSize = 16.sp,
    fontWeight = FontWeight.Bold,
)

/** The head of the lab: what is done to the song now, the switch between that and the song as it is, and whether it is for this song alone. */
@Composable
internal fun NowHeard(lab: Lab, live: LabLive) {
    val words = NatkiTheme.strings.screens.settings.sound
    val colors = NatkiTheme.colors
    val now = lab.now
    val all = lab.allMixes()
    val same = all.like(now)
    val origin = all.firstOrNull { it.id == now.mixId }
    val title = if (now.isSet) (same ?: origin)?.name ?: now.nameFor(words) else words.original
    val note = when {
        now.isSet && now.isBypassed -> words.hearsOriginal
        lab.isForSong -> lab.prefs.sound.heard.let { others -> words.others(if (others.isSet) all.like(others)?.name ?: others.nameFor(words) else words.original) }
        !now.isSet -> words.tryOne
        same == null && origin != null -> words.mixChanged
        else -> now.label(words)?.takeIf { it != title }
    }
    var asksHow by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(24.dp)
    val lit by animateFloatAsState(if (now.isOn) 1f else 0f, tween(if (NatkiTheme.reduceMotion) 0 else NatkiMotion.TOGGLE_MS), label = "nowHeard")
    Column(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.accent.copy(alpha = 0.06f + 0.34f * lit), shape)
            .then(if (NatkiTheme.reduceMotion) Modifier else Modifier.animateContentSize(NatkiMotion.makeRoom()))
            .padding(8.dp),
    ) {
        Box(Modifier.fillMaxWidth().height(104.dp).clip(RoundedCornerShape(17.dp)).background(colors.canvas.copy(alpha = 0.45f)).clearAndSetSemantics {}) {
            SongBars(live, isAlone = !now.isOn)
            MixPicture(now, now.isOn, Modifier.fillMaxSize().padding(horizontal = 20.dp, vertical = 16.dp).graphicsLayer { alpha = 0.25f + 0.75f * lit }, live)
        }
        Row(Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(start = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(title, color = colors.textPrimary, fontSize = 18.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (note != null) Text(note, color = colors.textSecondary, fontSize = 12.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (now.isOn && same == null && lab.prefs.mixes.size < MOST_MIXES) {
                // One of their own was changed: that one, or one more
                NatkiPill({ if (lab.prefs.mixes.any { it.id == now.mixId }) asksHow = true else lab.keep(now.nameFor(words)) }, label = words.keepMix)
            }
            if (now.isSet) {
                Box(
                    Modifier.size(width = 64.dp, height = 48.dp).clip(CircleShape).toggleable(now.isOn, role = Role.Switch, onValueChange = lab::setOn).semantics { contentDescription = words.labSwitch },
                    contentAlignment = Alignment.Center,
                ) { NatkiSwitch(now.isOn) }
            }
        }
        lab.sound.song?.let { song ->
            // Looking at the other side must not cost what was set here
            var before by remember(song.id) { mutableStateOf<SoundPrefs?>(null) }
            NatkiDropletSegmentedBar(
                items = listOf(false, true),
                selected = lab.isForSong,
                onSelect = { isForSong ->
                    if (isForSong) {
                        lab.forSong(before ?: now)
                    } else {
                        before = now
                        lab.forSong(null)
                    }
                },
                label = { if (it) words.thisSong else words.allSongs },
            )
        }
    }
    if (asksHow) {
        NatkiMenu({ asksHow = false }, title = words.keepMix) { close ->
            origin?.let { mix -> SheetRow(R.drawable.ic_check, words.updateMix(mix.name), { close { lab.change(mix.copy(sound = now)) } }) }
            SheetRow(R.drawable.ic_plus, words.saveAsNew, { close { lab.keep(now.nameFor(words)) } })
        }
    }
}

/** The song itself. It steps back behind what is done to it. */
@Composable
private fun SongBars(live: LabLive, isAlone: Boolean) {
    val ink = NatkiTheme.colors.textPrimary
    val alone by animateFloatAsState(if (isAlone) 1f else 0f, tween(if (NatkiTheme.reduceMotion) 0 else NatkiMotion.TOGGLE_MS), label = "songBars")
    Canvas(Modifier.fillMaxSize().padding(horizontal = 20.dp, vertical = 16.dp)) {
        live.seen
        val step = size.width / live.bars.size
        val wide = step * 0.42f
        live.bars.forEachIndexed { at, loud ->
            // Waves of its own, so there is something to see while nothing plays
            val still = (0.16f + 0.3f * abs(sin(at * 0.9f) * sin(at * 0.37f + 0.6f))) * alone
            val tall = size.height * maxOf(still, loud.coerceIn(0f, 1f) * 0.9f)
            if (tall > wide) drawRoundRect(ink, Offset(step * at + (step - wide) / 2f, center.y - tall / 2f), Size(wide, tall), CornerRadius(wide / 2f), alpha = 0.1f + 0.45f * alone)
        }
    }
}

private class Removed(val place: Int, val mix: SoundMix)

/** One tap and it sounds like that. The card that is lit is the one heard. */
@Composable
internal fun MixShelf(lab: Lab) {
    val words = NatkiTheme.strings.screens.settings.sound
    val mixes = lab.prefs.mixes
    val all = lab.allMixes()
    val heardId = all.like(lab.now)?.id?.takeIf { lab.now.isOn }
    var removed by remember { mutableStateOf<Removed?>(null) }
    var menuOf by remember { mutableStateOf<SoundMix?>(null) }
    var renaming by remember { mutableStateOf<SoundMix?>(null) }
    LaunchedEffect(removed) {
        if (removed == null) return@LaunchedEffect
        delay(UNDO_MS)
        removed = null
    }
    val list = rememberLazyListState()
    val cards = buildList<Any> {
        addAll(all)
        removed?.let { add(it.place.coerceAtMost(size), it) }
    }
    // One just saved may stand out of sight
    var known by remember { mutableIntStateOf(mixes.size) }
    LaunchedEffect(mixes.size) {
        if (mixes.size > known && mixes.last().id == heardId) list.animateScrollToItem(mixes.lastIndex)
        known = mixes.size
    }
    LazyRow(Modifier.toTheEdges(MIX_EDGE), list, contentPadding = PaddingValues(horizontal = MIX_EDGE), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        items(cards, key = { if (it is SoundMix) it.id else "removed" }) { card ->
            val place = if (NatkiTheme.reduceMotion) Modifier else Modifier.animateItem()
            when (card) {
                is SoundMix -> {
                    val isOwn = mixes.any { it.id == card.id }
                    val isHeard = card.id == heardId
                    MixCard(
                        title = card.name,
                        isOn = isHeard,
                        modifier = place,
                        onClick = { if (!isHeard) lab.use(card) else if (isOwn) menuOf = card },
                        onLongClick = if (isOwn) ({ menuOf = card }) else null,
                    ) { MixPicture(card.sound, isHeard, Modifier.fillMaxSize().padding(8.dp)) }
                }
                is Removed -> MixCard(words.undo, false, place.alpha(0.6f), onClick = {
                    lab.bringBack(card.place, card.mix)
                    removed = null
                }) { Glyph(R.drawable.ic_undo, null, NatkiTheme.colors.textPrimary, 22.dp) }
            }
        }
    }

    menuOf?.let { mix ->
        NatkiMenu({ menuOf = null }, title = mix.name) { close ->
            SheetRow(R.drawable.ic_edit, words.renameMix, { close { renaming = mix } })
            SheetRow(R.drawable.ic_trash, NatkiTheme.strings.delete, {
                close {
                    removed = Removed(mixes.indexOfFirst { it.id == mix.id }, mix)
                    lab.remove(mix)
                }
            }, danger = true)
        }
    }
    renaming?.let { mix ->
        NameDialog(words.renameMix, mix.name, NatkiTheme.strings.saveLyrics, { lab.change(mix.copy(name = it)) }, placeholder = words.mixName) { renaming = null }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun MixCard(title: String, isOn: Boolean, modifier: Modifier, onClick: () -> Unit, onLongClick: (() -> Unit)? = null, picture: @Composable () -> Unit) {
    val colors = NatkiTheme.colors
    val press = rememberPress(0.95f)
    val shape = RoundedCornerShape(18.dp)
    val lit by animateFloatAsState(if (isOn) 1f else 0f, tween(if (NatkiTheme.reduceMotion) 0 else NatkiMotion.TOGGLE_MS), label = "mixCard")
    val moreOptions = NatkiTheme.strings.moreOptions
    Column(
        modifier
            .width(124.dp)
            .semantics(mergeDescendants = true) {
                selected = isOn
            }
            .then(press.modifier)
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.accent.copy(alpha = 0.06f + 0.5f * lit), shape)
            .combinedClickable(press.source, indication = null, role = Role.Button, onClick = onClick, onLongClick = onLongClick, onLongClickLabel = moreOptions.takeIf { onLongClick != null })
            .padding(6.dp),
    ) {
        Box(Modifier.fillMaxWidth().height(58.dp).clip(RoundedCornerShape(12.dp)).background(colors.canvas.copy(alpha = 0.45f)).clearAndSetSemantics {}, contentAlignment = Alignment.Center) { picture() }
        Row(Modifier.padding(start = 6.dp, end = 4.dp, top = 8.dp, bottom = 4.dp), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(title, Modifier.weight(1f), color = colors.textPrimary, fontSize = 13.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            // One of their own opens its menu with another tap
            if (isOn) if (onLongClick != null) Glyph(R.drawable.ic_more, moreOptions, colors.textPrimary, 16.dp) else Box(Modifier.size(7.dp).background(colors.accent, CircleShape))
        }
    }
}

/** A mix at a glance, only what is on in it: the line of the equalizer, the way round of 8D, the walls of the room, how wide and how even it is. Stands still without [live]. */
@Composable
private fun MixPicture(sound: SoundPrefs, isLit: Boolean, modifier: Modifier, live: LabLive? = null) {
    val colors = NatkiTheme.colors
    val lit by animateFloatAsState(if (isLit) 1f else 0f, tween(if (NatkiTheme.reduceMotion) 0 else NatkiMotion.TOGGLE_MS), label = "mixPicture")
    val line = remember { Path() }
    Canvas(modifier) {
        val ink = lerp(colors.textSecondary, colors.accent, lit)
        val thin = Stroke(1.25.dp.toPx())
        if (sound.room.isOn) {
            val wall = roomWall(sound.room.size)
            for (step in 0..2) {
                val part = Size(size.width * wall * (1f - step * 0.2f), size.height * wall * (1f - step * 0.2f))
                drawRoundRect(ink, Offset(center.x - part.width / 2f, center.y - part.height / 2f), part, CornerRadius(6.dp.toPx()), alpha = 0.34f - step * 0.09f, style = thin)
            }
        }
        if (sound.loudness.isOn) {
            val gap = size.height * (0.5f - 0.24f * sound.loudness.compression)
            for (way in listOf(-1f, 1f)) drawLine(ink, Offset(0f, center.y + way * gap), Offset(size.width, center.y + way * gap), 2.dp.toPx(), StrokeCap.Round, alpha = 0.4f)
        }
        if (!sound.stereo.isPlain) {
            val wide = if (sound.stereo.mono) 0.06f else 0.12f + 0.19f * sound.stereo.width
            for (way in listOf(-1f, 1f)) {
                val x = center.x + way * size.width * wide + sound.stereo.balance * size.width * 0.06f
                drawLine(ink, Offset(x, size.height * 0.24f), Offset(x, size.height * 0.76f), 3.dp.toPx(), StrokeCap.Round, alpha = 0.5f)
            }
        }
        if (sound.orbit.isOn) {
            val wide = size.width * (0.2f + 0.26f * sound.orbit.depth)
            val flat = size.height * 0.34f
            drawOval(ink, center - Offset(wide, flat), Size(wide * 2f, flat * 2f), alpha = 0.75f, style = thin)
            if (sound.isOn) live?.seen
            val turn = (live?.turn ?: RESTING_TURN) * 2f * PI.toFloat()
            drawCircle(ink, 4.dp.toPx(), center + Offset(sin(turn) * wide, -cos(turn) * flat))
        }
        if (sound.eq.isOn) {
            val step = size.width / sound.eq.gains.size
            fun y(band: Int) = center.y - sound.eq.gains[band] / EqPrefs.MOST * size.height / 2f
            line.reset()
            line.moveTo(0f, y(0))
            for (band in sound.eq.gains.indices) {
                val x = step * (band + 0.5f)
                if (band == 0) line.lineTo(x, y(0)) else line.cubicTo(x - step / 2, y(band - 1), x - step / 2, y(band), x, y(band))
            }
            line.lineTo(size.width, y(sound.eq.gains.lastIndex))
            drawPath(line, ink, style = Stroke(2.25.dp.toPx(), cap = StrokeCap.Round))
        }
    }
}

/** The shelf runs out over the page's own margins by this much. */
internal val MIX_EDGE = 12.dp
private const val RESTING_TURN = 0.35f
private const val UNDO_MS = 6_000L
