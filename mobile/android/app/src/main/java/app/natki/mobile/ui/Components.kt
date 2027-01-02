package app.natki.mobile.ui

import androidx.annotation.DrawableRes
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.slideInHorizontally
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.indication
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.material3.minimumInteractiveComponentSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.core.phone.isPhoneCover
import app.natki.mobile.ui.components.Backdrop
import app.natki.mobile.ui.components.LivelyGlyph
import app.natki.mobile.ui.components.PulledRow
import app.natki.mobile.ui.components.RowPull
import app.natki.mobile.ui.components.Swap
import app.natki.mobile.ui.components.glassButton
import app.natki.mobile.ui.components.glassOver
import app.natki.mobile.ui.components.glassRim
import app.natki.mobile.ui.components.isCover
import app.natki.mobile.ui.components.rememberPress
import app.natki.mobile.ui.theme.NatkiMotion
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import app.natki.mobile.ui.theme.formatDurationMs
import app.natki.mobile.ui.theme.largeCover
import coil.compose.AsyncImage
import coil.request.ImageRequest
import java.util.Locale

/** Rows carry 8dp of their own, so their covers line up with plain text at [TEXT_EDGE]. */
val PAGE_EDGE = 12.dp
val TEXT_EDGE = 20.dp

/** What a list leaves free under its last row for the dock that floats over it. */
val DOCK_ROOM = 190.dp

/** One of the icons shared with the desktop app. */
@Composable
fun Glyph(@DrawableRes icon: Int, label: String?, tint: Color, size: Dp, modifier: Modifier = Modifier) {
    Icon(painter = painterResource(icon), contentDescription = label, tint = tint, modifier = modifier.size(size))
}

@Composable
fun GlyphButton(
    @DrawableRes icon: Int,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    tint: Color = NatkiTheme.colors.textPrimary,
    size: Dp = 20.dp,
    enabled: Boolean = true,
) = GlyphButton(onClick, modifier, enabled) { Glyph(icon, label, tint, size) }

@Composable
fun GlyphButton(onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true, glyph: @Composable () -> Unit) {
    val press = rememberPress(0.86f)
    Box(
        modifier = modifier
            .size(48.dp)
            .then(press.modifier)
            .alpha(if (enabled) 1f else 0.38f)
            .clip(CircleShape)
            .clickable(press.source, LocalIndication.current, enabled = enabled, role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { glyph() }
}

private val DISC = 38.dp

/** A finger needs more room than the disc shows. */
val DISC_AIR = 5.dp

/** A round button on a disc of glass: what a page or the player offers at its top or beside a title. Rows use the bare [GlyphButton]. */
@Composable
fun GlassDisc(
    @DrawableRes icon: Int,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    tint: Color = NatkiTheme.colors.textPrimary,
    size: Dp = 17.dp,
    turned: Float = 0f,
    progress: Float? = null,
) {
    val press = rememberPress(0.88f)
    Box(
        modifier = modifier
            .size(DISC + DISC_AIR * 2)
            .clickable(press.source, indication = null, role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = press.modifier.size(DISC).glassButton(CircleShape).indication(press.source, LocalIndication.current),
            contentAlignment = Alignment.Center,
        ) {
            if (progress != null) {
                // Around its rim
                CircularProgressIndicator(
                    progress = { progress },
                    color = NatkiTheme.colors.accent,
                    trackColor = Color.Transparent,
                    strokeWidth = 2.dp,
                    modifier = Modifier.fillMaxSize(),
                )
            }
            LivelyGlyph(icon, label, tint, size, if (turned == 0f) Modifier else Modifier.rotate(turned))
        }
    }
}

/** A uniform round secondary action beside a [HeroPill], lighting up when [isActive]. */
@Composable
fun CircleAction(
    @DrawableRes icon: Int,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    isActive: Boolean = false,
    enabled: Boolean = true,
    progress: Float? = null,
) {
    val colors = NatkiTheme.colors
    val press = rememberPress(0.88f)
    val fill by animateColorAsState(
        targetValue = if (isActive) colors.pillActive else colors.pillActive.copy(alpha = 0f),
        animationSpec = tween(if (NatkiTheme.reduceMotion) 0 else NatkiMotion.TOGGLE_MS, easing = NatkiMotion.IosEasing),
        label = "circleFill",
    )
    Box(
        modifier = modifier
            .size(48.dp)
            .alpha(if (enabled) 1f else 0.42f)
            .clickable(press.source, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { if (isActive) selected = true },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = press.modifier
                .size(44.dp)
                .then(
                    if (isActive) {
                        Modifier.clip(CircleShape).background(fill).border(1.dp, colors.accent.copy(alpha = 0.28f), CircleShape)
                    } else {
                        Modifier.glassButton(CircleShape)
                    },
                )
                .indication(press.source, LocalIndication.current),
            contentAlignment = Alignment.Center,
        ) {
            if (progress != null) {
                CircularProgressIndicator(
                    progress = { progress },
                    color = colors.accent,
                    trackColor = colors.borderSubtle,
                    strokeWidth = 2.dp,
                    modifier = Modifier.fillMaxSize(),
                )
            }
            LivelyGlyph(icon, label, if (isActive) colors.accent else colors.textPrimary, 18.dp)
        }
    }
}

/** The prominent action button of a page header or banner; keep at most one solid [PillTone.MAIN] per view. */
@Composable
fun HeroPill(
    label: String,
    @DrawableRes icon: Int,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    tone: PillTone = PillTone.MAIN,
    isActive: Boolean = false,
    enabled: Boolean = true,
) {
    val colors = NatkiTheme.colors
    val press = rememberPress(0.94f)
    val isMain = tone == PillTone.MAIN
    val contentColor = if (isMain) colors.accentInk else colors.textPrimary
    val iconColor = if (isMain) colors.accentInk else if (isActive) colors.accent else colors.textPrimary
    val activeFill by animateColorAsState(
        targetValue = if (isActive) colors.pillActive else colors.pillActive.copy(alpha = 0f),
        animationSpec = tween(if (NatkiTheme.reduceMotion) 0 else NatkiMotion.TOGGLE_MS, easing = NatkiMotion.IosEasing),
        label = "heroPillFill",
    )
    val chrome = when {
        isMain -> Modifier.clip(CircleShape).background(colors.accent)
        isActive -> Modifier.clip(CircleShape).background(activeFill).border(1.dp, colors.accent.copy(alpha = 0.24f), CircleShape)
        else -> Modifier.glassButton(CircleShape)
    }
    Row(
        modifier = modifier
            .minimumInteractiveComponentSize()
            .then(press.modifier)
            .alpha(if (enabled) 1f else 0.45f)
            .height(44.dp)
            .then(chrome)
            .clickable(press.source, LocalIndication.current, enabled = enabled, role = Role.Button, onClick = onClick)
            .growsWithText()
            .padding(horizontal = if (isMain) 22.dp else 18.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
    ) {
        LivelyGlyph(icon, null, iconColor, 16.dp)
        Text(label, color = contentColor, fontSize = 15.sp, fontWeight = FontWeight.Bold, maxLines = 1)
    }
}

/** A button whose words change gets wider or narrower instead of jumping. */
@Composable
private fun Modifier.growsWithText(): Modifier = if (NatkiTheme.reduceMotion) this else animateContentSize(NatkiMotion.close())

enum class PillTone { QUIET, MAIN, DANGER }

/** The one button shape of the app: filled for the main action of a page, quiet for the rest. Without [label] it is round. */
@Composable
fun NatkiPill(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    label: String? = null,
    @DrawableRes icon: Int? = null,
    iconLabel: String? = null,
    tone: PillTone = PillTone.QUIET,
    enabled: Boolean = true,
) {
    val colors = NatkiTheme.colors
    val (ink, fill) = when (tone) {
        PillTone.QUIET -> colors.textPrimary to null
        PillTone.MAIN -> colors.accentInk to colors.accent
        PillTone.DANGER -> colors.errorText to colors.errorSurface
    }
    val press = rememberPress()
    Row(
        modifier = modifier
            .minimumInteractiveComponentSize()
            .then(press.modifier)
            .alpha(if (enabled) 1f else 0.45f)
            .height(40.dp)
            .then(if (fill == null) Modifier.glassButton(CircleShape) else Modifier.clip(CircleShape).background(fill))
            .clickable(press.source, LocalIndication.current, enabled = enabled, role = Role.Button, onClick = onClick)
            .growsWithText()
            .padding(horizontal = if (label == null) 12.dp else 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(7.dp, Alignment.CenterHorizontally),
    ) {
        if (icon != null) LivelyGlyph(icon, iconLabel, ink, if (label == null) 16.dp else 14.dp)
        if (label != null) Text(label, color = ink, fontSize = 14.sp, fontWeight = FontWeight.Bold, maxLines = 1)
    }
}

@Composable
fun NatkiSwitch(checked: Boolean) {
    val colors = NatkiTheme.colors
    val ms = if (NatkiTheme.reduceMotion) 0 else NatkiMotion.TOGGLE_MS
    val track by animateColorAsState(
        if (checked) colors.accent else colors.surfaceHover,
        tween(ms, easing = NatkiMotion.IosEasing),
        label = "switchTrack",
    )
    val knob by animateColorAsState(
        if (checked) colors.accentInk else colors.textPrimary.copy(alpha = 0.85f),
        tween(ms, easing = NatkiMotion.IosEasing),
        label = "switchKnob",
    )
    val place by animateDpAsState(if (checked) 21.dp else 3.dp, tween(ms, easing = NatkiMotion.IosEasing), label = "switchPlace")
    Box(modifier = Modifier.size(width = 44.dp, height = 26.dp).clip(CircleShape).background(track)) {
        Box(modifier = Modifier.offset(x = place, y = 3.dp).size(20.dp).clip(CircleShape).background(knob))
    }
}

/** A line to type in. With an [icon] it is the round search field, without one a box in a dialog. */
@Composable
fun NatkiField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    @DrawableRes icon: Int? = null,
    singleLine: Boolean = true,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
    keyboardActions: KeyboardActions = KeyboardActions.Default,
    trailing: (@Composable () -> Unit)? = null,
) {
    val colors = NatkiTheme.colors
    // Starts behind the last letter, a plain string would put the cursor in front of the first
    var typed by remember { mutableStateOf(TextFieldValue(value, TextRange(value.length))) }
    val shown = if (typed.text == value) typed else TextFieldValue(value, TextRange(value.length))
    val shape = if (icon != null) CircleShape else RoundedCornerShape(14.dp)
    BasicTextField(
        value = shown,
        onValueChange = {
            typed = it
            if (it.text != value) onValueChange(it.text)
        },
        singleLine = singleLine,
        textStyle = LocalTextStyle.current.copy(color = colors.textPrimary, fontSize = 15.sp),
        cursorBrush = SolidColor(colors.accent),
        keyboardOptions = keyboardOptions,
        keyboardActions = keyboardActions,
        modifier = modifier.fillMaxWidth(),
        decorationBox = { field ->
            Row(
                modifier = Modifier
                    .clip(shape)
                    .background(colors.surface)
                    .border(1.dp, colors.borderSubtle, shape)
                    .padding(start = 16.dp, end = if (trailing != null) 0.dp else 16.dp),
                verticalAlignment = if (singleLine) Alignment.CenterVertically else Alignment.Top,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                if (icon != null) Glyph(icon, null, colors.textSecondary, 16.dp)
                Box(modifier = Modifier.weight(1f).padding(vertical = 14.dp)) {
                    if (value.isEmpty()) {
                        Text(placeholder, color = colors.textTertiary, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    field()
                }
                trailing?.invoke()
            }
        },
    )
}

@Composable
fun PageTitle(title: String, modifier: Modifier = Modifier, summary: String? = null) {
    val colors = NatkiTheme.colors
    Column(modifier = modifier, verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(title, style = NatkiTypography.display(28f, colors.textPrimary))
        if (summary != null) Text(summary, style = NatkiTypography.mono(12f, colors.textTertiary), maxLines = 1)
    }
}

/** A page opened from one of the tabs, with the way back next to its name. */
@Composable
fun InnerPage(title: String, back: () -> Unit, content: @Composable () -> Unit) {
    Column(Modifier.fillMaxSize().background(NatkiTheme.colors.canvas)) {
        Row(Modifier.padding(start = 8.dp, end = TEXT_EDGE, top = 8.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            GlassDisc(R.drawable.ic_arrow_left, NatkiTheme.strings.back, back, Modifier.padding(end = 6.dp))
            PageTitle(title)
        }
        content()
    }
}

/** The name over a shelf, with its place on the page above it. */
@Composable
fun ShelfTitle(index: Int, title: String, modifier: Modifier = Modifier) {
    val colors = NatkiTheme.colors
    // Room for what stands on a Vietnamese capital
    Column(modifier = modifier, verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Text(String.format(java.util.Locale.US, "%02d", index), style = NatkiTypography.mono(10.5f, colors.accent.copy(alpha = 0.76f)))
        Text(
            text = title,
            style = NatkiTypography.display(20.5f, colors.textPrimary),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
fun ArtworkBox(
    url: String,
    size: Dp,
    cornerRadius: Dp = 10.dp,
    modifier: Modifier = Modifier,
    without: Int = R.drawable.ic_music,
) {
    val colors = NatkiTheme.colors
    Box(
        modifier = modifier
            .isCover()
            .size(size)
            .clip(RoundedCornerShape(cornerRadius))
            .background(colors.surface),
        contentAlignment = Alignment.Center,
    ) {
        // A file on the phone only turns out to have no picture when it is asked for it
        var isMissing by remember(url) { mutableStateOf(url.isBlank()) }
        if (isMissing) Glyph(without, null, colors.textTertiary, size * 0.38f) else CoverPicture(url, Modifier.matchParentSize()) { isMissing = true }
    }
}

@Composable
private fun CoverPicture(url: String, modifier: Modifier, onMissing: () -> Unit = {}) {
    val reduceMotion = NatkiTheme.reduceMotion
    val context = LocalContext.current
    val request = remember(url, reduceMotion) {
        ImageRequest.Builder(context)
            .data(url)
            // The same cover in another size is there at once and only gets sharper
            .placeholderMemoryCacheKey(url)
            .crossfade(if (reduceMotion) 0 else NatkiMotion.PICTURE_MS)
            .build()
    }
    AsyncImage(model = request, contentDescription = null, contentScale = ContentScale.Crop, modifier = modifier, onError = { if (isPhoneCover(url)) onMissing() })
}

/** A cover as sharp as a place [pixels] wide can show it, or as it is when there is no larger one. */
@Composable
fun LargePicture(url: String, pixels: Int, modifier: Modifier, alignment: Alignment = Alignment.Center) {
    var shown by remember(url, pixels) { mutableStateOf(largeCover(url, pixels)) }
    AsyncImage(shown, null, modifier, contentScale = ContentScale.Crop, alignment = alignment, onError = { shown = url })
}

/** An album has its own cover, a playlist without one is known by what is in it. */
@Composable
fun PlaylistCover(playlist: UserPlaylist, size: Dp, cornerRadius: Dp) {
    val own = playlist.saved?.cover ?: playlist.cover
    if (own.isEmpty()) PlaylistCover(playlist.songs, size, cornerRadius) else ArtworkBox(own, size, cornerRadius)
}

/** The line under its name. */
@Composable
fun UserPlaylist.detail(): String = saved?.artist?.takeIf { it.isNotBlank() } ?: NatkiTheme.strings.songsCount(songCount)

/** A playlist of one's own shows its first four covers, like on the desktop. */
@Composable
fun PlaylistCover(songs: List<Track>, size: Dp, cornerRadius: Dp) {
    val covers = remember(songs) { collageCovers(songs) }
    if (covers.size == 1 || covers.isEmpty()) return ArtworkBox(covers.firstOrNull().orEmpty(), size, cornerRadius)
    Column(Modifier.isCover().size(size).clip(RoundedCornerShape(cornerRadius)).background(NatkiTheme.colors.surface)) {
        covers.chunked(2).forEach { pair ->
            Row(Modifier.weight(1f)) { pair.forEach { CoverPicture(it, Modifier.weight(1f).fillMaxHeight()) } }
        }
    }
}

/** Four different covers or a single one: with an album's songs in it all four would be the same picture. */
internal fun collageCovers(songs: List<Track>): List<String> {
    val covers = songs.asSequence().map { it.thumbnail }.filter { it.isNotBlank() }.distinct().take(4).toList()
    return if (covers.size < 4) covers.take(1) else covers
}

/**
 * Standard opaque content-layer card (per Apple HIG Liquid Glass layer separation).
 */
@Composable
fun SurfaceCard(
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    val colors = NatkiTheme.colors
    val shape = RoundedCornerShape(18.dp)
    Box(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.borderSubtle, shape)
            .padding(16.dp),
    ) {
        content()
    }
}


/**
 * Translucent functional-layer surface reserved strictly for floating chrome
 * (unified bottom dock, sticky bars, capsule toasts). Never stack inside another GlassSurface.
 * With a [backdrop] it blurs what is behind it, which lets the tint be thinner.
 */
@Composable
fun GlassSurface(
    modifier: Modifier = Modifier,
    cornerRadius: Dp = 20.dp,
    elevated: Boolean = true,
    backdrop: Backdrop? = null,
    content: @Composable () -> Unit,
) {
    val colors = NatkiTheme.colors
    val shape = RoundedCornerShape(cornerRadius)
    Box(
        modifier = modifier
            .clip(shape)
            .then(if (backdrop != null) Modifier.glassOver(backdrop, cornerRadius) else Modifier)
            .background(if (backdrop != null) colors.glassThin else if (elevated) colors.glassElevated else colors.glassTint)
            .glassRim(shape),
    ) {
        content()
    }
}

/** A cover with two lines next to it: a playlist, an album, or the song a sheet is about. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun CoverRow(
    title: String,
    detail: String,
    modifier: Modifier = Modifier,
    pinned: Boolean = false,
    onClick: (() -> Unit)? = null,
    onLongClick: (() -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
    cover: @Composable () -> Unit,
) {
    val colors = NatkiTheme.colors
    val moreOptions = NatkiTheme.strings.moreOptions
    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .then(
                if (onClick == null) {
                    Modifier
                } else {
                    Modifier.combinedClickable(onLongClick = onLongClick, onLongClickLabel = moreOptions.takeIf { onLongClick != null }, onClick = onClick)
                },
            )
            .padding(horizontal = 8.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        cover()
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Text(title, color = colors.textPrimary, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                if (pinned) Glyph(R.drawable.ic_pin, NatkiTheme.strings.pinnedLabel, colors.textSecondary, 11.dp)
                Text(detail, color = colors.textSecondary, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        trailing?.invoke()
    }
}

/** What the menu of a song needs to know beyond the song. */
data class SongMenu(
    val track: Track,
    val fromPlayer: Boolean = false,
    /** Null where there is no queue to go to, or it is open already. */
    val openQueue: (() -> Unit)? = null,
    /** Takes the song out of the playlist it was opened in. */
    val onRemove: (() -> Unit)? = null,
)

/** Every list of songs needs these, so they travel here rather than through each screen. */
@Immutable
data class SongRowsUi(
    val currentId: String? = null,
    val likedIds: Set<String> = emptySet(),
    val openMenu: (SongMenu) -> Unit = {},
    /** The same for an album, a playlist or an artist. */
    val openCard: (HomeItem) -> Unit = {},
    /** What a row does when it is pulled to the right, and to the left. */
    val playNext: ((Track) -> Unit)? = null,
    val toggleLike: ((Track) -> Unit)? = null,
)

val LocalSongRows = compositionLocalOf { SongRowsUi() }

/** Where the songs being heard came from, so that what would start them can also stop them. */
@Immutable
data class Heard(val source: String? = null, val isPlaying: Boolean = false, val toggle: () -> Unit = {})

val LocalHeard = compositionLocalOf { Heard() }

/** Songs that can be chosen: while [isOn], the whole row is the box to tick, and [detail] is what there is to know about it then. */
class Picking(val isOn: Boolean, val isPicked: Boolean, val detail: String, val toggle: () -> Unit)

/** With a [number] it is a song on its album: the cover and the artist are on top of the page already. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun TrackRow(track: Track, onPlay: () -> Unit, modifier: Modifier = Modifier, number: Int? = null, onRemove: (() -> Unit)? = null, picking: Picking? = null) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val haptics = LocalHapticFeedback.current
    val rows = LocalSongRows.current
    val isCurrent = rows.currentId == track.id
    val openMenu = { rows.openMenu(SongMenu(track, onRemove = onRemove)) }
    val song = track.shown()
    val all = LocalSongPicks.current
    val picking = picking ?: Picking(all.isOn, all.has(track), "") { all.toggle(track) }
    val picks = picking.takeIf { it.isOn }
    val fill by animateColorAsState(
        targetValue = if (isCurrent) colors.pillActive else colors.pillActive.copy(alpha = 0f),
        animationSpec = tween(if (NatkiTheme.reduceMotion) 0 else NatkiMotion.TOGGLE_MS, easing = NatkiMotion.IosEasing),
        label = "trackRow",
    )
    val willPlayNext = rows.playNext?.takeIf { picks == null }?.let { RowPull(R.drawable.ic_playlist_play) { it(track) } }
    val willLike = rows.toggleLike?.takeIf { picks == null }?.let { RowPull(if (track.id in rows.likedIds) R.drawable.ic_heart else R.drawable.ic_heart_filled) { it(track) } }
    PulledRow(right = willPlayNext, left = willLike, modifier) { pulled ->
        Row(
            modifier = pulled
                .fillMaxWidth()
                .clip(RoundedCornerShape(12.dp))
                .background(fill)
                .combinedClickable(
                    onClick = picks?.toggle ?: onPlay,
                    onLongClickLabel = strings.moreOptions.takeIf { picks == null },
                    onLongClick = {
                        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                        openMenu()
                    }.takeIf { picks == null },
                )
                .then(if (picks != null) Modifier.picks(picks.isPicked) else Modifier)
                .padding(start = 8.dp, top = 6.dp, bottom = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(contentAlignment = Alignment.Center) {
                if (number == null) {
                    ArtworkBox(url = song.thumbnail, size = 46.dp, cornerRadius = 8.dp)
                } else {
                    Box(Modifier.size(46.dp), contentAlignment = Alignment.Center) {
                        if (!isCurrent) Text("$number", style = NatkiTypography.mono(13f, colors.textTertiary))
                    }
                }
                if (isCurrent) {
                    Box(
                        modifier = Modifier
                            .size(46.dp)
                            .clip(RoundedCornerShape(8.dp))
                            .background(colors.artworkScrim.copy(alpha = 0.55f)),
                        contentAlignment = Alignment.Center,
                    ) {
                        Glyph(R.drawable.ic_volume, null, colors.textPrimary, 17.dp)
                    }
                }
            }
            Spacer(Modifier.width(12.dp))
            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Text(
                    text = song.title,
                    color = if (isCurrent) colors.accent else colors.textPrimary,
                    fontSize = 14.5.sp,
                    fontWeight = if (isCurrent) FontWeight.Bold else FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (number == null) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                        OfflineBadge(track.id)
                        FormatBadge(track.id)
                        Text(
                            text = song.artist.ifBlank { strings.unknownArtist },
                            color = colors.textSecondary,
                            fontSize = 13.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
            if (number != null) {
                OfflineBadge(track.id)
                FormatBadge(track.id)
            }
            Swap(picking, key = { it.isOn }, align = Alignment.CenterEnd, comes = { slideInHorizontally(NatkiMotion.close()) { it / 3 } }) {
                if (it.isOn) {
                    Row(Modifier.heightIn(min = 48.dp).padding(start = 10.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        if (it.detail.isNotEmpty()) Text(it.detail, style = NatkiTypography.mono(11.5f, colors.textTertiary))
                        PickMark(it.isPicked)
                    }
                } else {
                    TrackEnd(track, openMenu)
                }
            }
        }
    }
}

@Composable
private fun TrackEnd(track: Track, openMenu: () -> Unit) {
    val colors = NatkiTheme.colors
    Row(verticalAlignment = Alignment.CenterVertically) {
        track.durationSecs?.takeIf { it > 0L }?.let {
            Text(
                text = formatDurationMs(it * 1000L),
                style = NatkiTypography.mono(11.5f, colors.textTertiary),
                modifier = Modifier.padding(start = 10.dp),
            )
        }
        GlyphButton(R.drawable.ic_more, NatkiTheme.strings.moreOptions, openMenu, tint = colors.textSecondary, size = 16.dp)
    }
}

/** A song as a card. Touched, it plays, or is chosen while songs are. */
@Composable
fun SongCard(track: Track, side: Dp = 136.dp, play: () -> Unit) {
    val rows = LocalSongRows.current
    val picks = LocalSongPicks.current
    val song = track.shown()
    CoverCard(
        title = song.title,
        detail = song.artist.ifBlank { NatkiTheme.strings.unknownArtist },
        side = side,
        onLongClick = { rows.openMenu(SongMenu(track)) }.takeIf { !picks.isOn },
        onClick = { if (picks.isOn) picks.toggle(track) else play() },
    ) {
        Box(contentAlignment = Alignment.BottomEnd) {
            ArtworkBox(url = song.thumbnail, size = side, cornerRadius = CARD_CORNER)
            if (picks.isOn) {
                Box(Modifier.padding(8.dp).clip(CircleShape).background(NatkiTheme.colors.artworkScrim.copy(alpha = 0.6f)).picks(picks.has(track)).padding(start = 6.dp)) { PickMark(picks.has(track)) }
            }
        }
    }
}

/** A cover with its name below it, as they stand on a shelf or in a grid. */
@Composable
fun CoverCard(title: String, detail: String, cover: String, side: Dp = 136.dp, onLongClick: (() -> Unit)? = null, onClick: () -> Unit) =
    CoverCard(title, detail, side, onLongClick = onLongClick, onClick = onClick) { ArtworkBox(url = cover, size = side, cornerRadius = CARD_CORNER) }

val CARD_CORNER = 14.dp

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun CoverCard(
    title: String,
    detail: String,
    side: Dp,
    pinned: Boolean = false,
    onLongClick: (() -> Unit)? = null,
    onClick: () -> Unit,
    cover: @Composable () -> Unit,
) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    val press = rememberPress(0.96f)
    Column(
        modifier = Modifier
            .width(side)
            .then(press.modifier)
            // Round only around the cover, the last line of text would lose its first letter
            .clip(RoundedCornerShape(topStart = CARD_CORNER, topEnd = CARD_CORNER))
            .combinedClickable(
                interactionSource = press.source,
                indication = LocalIndication.current,
                onClick = onClick,
                onLongClick = onLongClick,
                onLongClickLabel = strings.moreOptions.takeIf { onLongClick != null },
            ),
        verticalArrangement = Arrangement.spacedBy(3.dp),
    ) {
        cover()
        Text(
            text = title,
            color = colors.textPrimary,
            fontSize = 13.5.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(top = 6.dp),
        )
        if (detail.isNotBlank()) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                if (pinned) Glyph(R.drawable.ic_pin, strings.pinnedLabel, colors.textSecondary, 11.dp)
                Text(detail, color = colors.textSecondary, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

val GRID_GAP = 14.dp

/** Covers in as many columns as there is room for, side is how wide one is. */
@Composable
fun CoverGrid(state: LazyGridState, top: Dp = 14.dp, content: LazyGridScope.(side: Dp) -> Unit) {
    BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val room = maxWidth - TEXT_EDGE * 2
        val columns = ((room + GRID_GAP) / (160.dp + GRID_GAP)).toInt().coerceAtLeast(2)
        val side = (room - GRID_GAP * (columns - 1)) / columns
        LazyVerticalGrid(
            columns = GridCells.Fixed(columns),
            state = state,
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(start = TEXT_EDGE, end = TEXT_EDGE, top = top, bottom = DOCK_ROOM),
            horizontalArrangement = Arrangement.spacedBy(GRID_GAP),
        ) { content(side) }
    }
}

fun LazyGridScope.wide(key: String, content: @Composable () -> Unit) =
    item(key = key, span = { GridItemSpan(maxLineSpan) }, contentType = key) { content() }

/** Under a list that isn't complete yet. */
@Composable
fun MoreRow(isLoading: Boolean, error: String, onRetry: () -> Unit) {
    val colors = NatkiTheme.colors
    Column(
        modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (isLoading) {
            CircularProgressIndicator(color = colors.accent, strokeWidth = 2.dp, modifier = Modifier.size(20.dp))
        } else {
            Text(error, color = colors.textSecondary, fontSize = 13.sp)
            NatkiPill(onClick = onRetry, label = NatkiTheme.strings.retry)
        }
    }
}

/** Out over the page's own margins, a shelf runs to the edge of the screen. */
fun Modifier.toTheEdges(margin: Dp) = layout { measurable, constraints ->
    val edge = margin.roundToPx()
    val row = measurable.measure(constraints.copy(minWidth = constraints.maxWidth + edge * 2, maxWidth = constraints.maxWidth + edge * 2))
    layout(constraints.maxWidth, row.height) { row.place(-edge, 0) }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun QuickTile(
    title: String,
    detail: String,
    modifier: Modifier,
    onClick: () -> Unit,
    trailing: (@Composable () -> Unit)? = null,
    onLongClick: (() -> Unit)? = null,
    cover: @Composable () -> Unit,
) {
    val colors = NatkiTheme.colors
    val moreOptions = NatkiTheme.strings.moreOptions
    val shape = RoundedCornerShape(14.dp)
    val press = rememberPress(0.97f)
    Row(
        modifier = modifier
            .then(press.modifier)
            .height(60.dp)
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.borderSubtle, shape)
            .combinedClickable(press.source, LocalIndication.current, onClick = onClick, onLongClick = onLongClick, onLongClickLabel = moreOptions.takeIf { onLongClick != null })
            .padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        cover()
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, color = colors.textPrimary, fontSize = 13.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(detail, style = NatkiTypography.mono(10.5f, colors.textTertiary), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        trailing?.invoke()
    }
}

/** What stands above a list of one's own: its name or nothing, then how it is sorted and the way to change it. */
@Composable
fun ListTools(title: String?, sort: String, arrange: () -> Unit, editLabel: String = NatkiTheme.strings.screens.edit, edit: (() -> Unit)?) {
    val colors = NatkiTheme.colors
    val strings = NatkiTheme.strings
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        if (title != null) {
            Text(title, style = NatkiTypography.display(17f, colors.textPrimary), modifier = Modifier.weight(1f).semantics { heading() })
        }
        ToolChip(R.drawable.ic_swap, sort, strings.screens.sortBy, arrange)
        if (edit == null) return@Row
        if (title == null) Spacer(Modifier.weight(1f)) else Spacer(Modifier.width(8.dp))
        ToolChip(R.drawable.ic_select, editLabel, onClick = edit)
    }
}

/** A tool of a list, quieter than the buttons that play it. [does] says what a touch does when [label] only says how things are. */
@Composable
fun ToolChip(@DrawableRes icon: Int, label: String, does: String? = null, onClick: () -> Unit) {
    val colors = NatkiTheme.colors
    val press = rememberPress()
    Box(
        modifier = Modifier
            .height(48.dp)
            .clickable(press.source, indication = null, onClickLabel = does, role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Row(
            modifier = press.modifier
                .height(32.dp)
                .clip(CircleShape)
                .background(colors.surface)
                .border(1.dp, colors.borderSubtle, CircleShape)
                .indication(press.source, LocalIndication.current)
                .growsWithText()
                .padding(start = 11.dp, end = 13.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Glyph(icon, null, colors.textSecondary, 13.dp)
            Text(label, color = colors.textSecondary, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
        }
    }
}

/** Takes the place of a page's title while something on it is being looked for. */
@Composable
fun FindBar(query: String, type: (String) -> Unit, placeholder: String, leave: () -> Unit) {
    val strings = NatkiTheme.strings
    val focus = remember { FocusRequester() }
    val keyboard = LocalFocusManager.current
    LaunchedEffect(Unit) { if (query.isEmpty()) focus.requestFocus() }
    Row(Modifier.padding(start = 8.dp, end = TEXT_EDGE, top = 8.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        GlassDisc(R.drawable.ic_arrow_left, strings.back, leave, Modifier.padding(end = 4.dp))
        NatkiField(
            value = query,
            onValueChange = type,
            placeholder = placeholder,
            modifier = Modifier.weight(1f).focusRequester(focus),
            icon = R.drawable.ic_search,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { keyboard.clearFocus() }),
            trailing = if (query.isEmpty()) null else ({ GlyphButton(R.drawable.ic_close, strings.clear, { type("") }, tint = NatkiTheme.colors.textSecondary, size = 14.dp) }),
        )
    }
}
