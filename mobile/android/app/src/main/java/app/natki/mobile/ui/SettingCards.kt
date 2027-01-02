package app.natki.mobile.ui

import androidx.annotation.DrawableRes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.MusicService
import app.natki.mobile.core.IpFamilyMode
import app.natki.mobile.core.LyricSize
import app.natki.mobile.core.Track
import app.natki.mobile.core.link.LinkState
import app.natki.mobile.core.link.Presence
import app.natki.mobile.core.offline.OfflineStatus
import app.natki.mobile.ui.components.PlanetMark
import app.natki.mobile.ui.components.glassButton
import app.natki.mobile.ui.components.rememberPress
import app.natki.mobile.ui.theme.NatkiTheme
import coil.compose.AsyncImage

private val PICTURE = 38.dp

/** One page of settings: its name, how it is set now, and a small picture of that. */
@Composable
fun SettingCard(
    @DrawableRes icon: Int,
    title: String,
    note: String,
    noteColor: Color,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    picture: @Composable () -> Unit,
) {
    val colors = NatkiTheme.colors
    val press = rememberPress(0.97f)
    val shape = RoundedCornerShape(20.dp)
    Column(
        modifier = modifier
            .then(press.modifier)
            .height(110.dp)
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.borderSubtle, shape)
            .clickable(press.source, indication = null, role = Role.Button, onClick = onClick)
            .padding(14.dp),
        verticalArrangement = Arrangement.SpaceBetween,
    ) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
            Box(Modifier.size(34.dp).clip(CircleShape).background(colors.surfaceHover), contentAlignment = Alignment.Center) {
                Glyph(icon, null, colors.textPrimary, 15.dp)
            }
            Box(Modifier.height(PICTURE).clearAndSetSemantics {}, contentAlignment = Alignment.CenterEnd) { picture() }
        }
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, color = colors.textPrimary, fontSize = 15.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(note, color = noteColor, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** Small, but of what is really chosen. */
@Composable
fun CardPicture(page: SettingsPage, state: NatkiUiState, link: LinkState, accounts: AccountsUi, playing: Track?) {
    when (page) {
        SettingsPage.PLAYBACK -> PlaybackBars(state.playbackPrefs, Modifier.size(92.dp, 34.dp), bars = 4)
        SettingsPage.LYRICS -> LyricBars(state.lyricsPrefs.size)
        SettingsPage.SOUND -> EqPicture(state.playbackPrefs.sound.eq, null, Modifier.size(92.dp, PICTURE))
        SettingsPage.LOOK -> CoverAndAccent(playing ?: state.recentSongs.firstOrNull() ?: state.likedSongs.firstOrNull())
        SettingsPage.HOME -> {
            val covers = remember(state.recentSongs, state.likedSongs) { coversOf(state.recentSongs + state.likedSongs, 2) }
            Covers(covers)
        }
        SettingsPage.ACCOUNTS -> Row(horizontalArrangement = Arrangement.spacedBy(9.dp), verticalAlignment = Alignment.CenterVertically) {
            val colors = NatkiTheme.colors
            MusicService.entries.forEach { Glyph(it.icon, null, if (accounts.account(it).isConnected) colors.textPrimary else colors.textTertiary, 20.dp) }
        }
        SettingsPage.DOWNLOADS -> {
            val covers = remember(state.offlineSongs) { coversOf(state.offlineSongs.filter { it.status == OfflineStatus.READY }.map { it.track }, 5) }
            Covers(covers)
        }
        SettingsPage.DEVICES -> LinkPicture(if (link.computer == null) Presence.UNKNOWN else Presence.NEAR, Modifier.size(width = 92.dp, height = 25.dp))
        SettingsPage.CONNECTION -> Route(isChosen = state.ipFamily != IpFamilyMode.AUTO)
        SettingsPage.ABOUT -> PlanetMark(46.dp)
        SettingsPage.GUIDE -> Swipe()
        SettingsPage.PROFILE -> Unit
    }
}

private fun coversOf(songs: List<Track>, most: Int): List<String> = songs.asSequence().map { it.thumbnail }.filter { it.isNotBlank() }.distinct().take(most).toList()

@Composable
private fun Covers(covers: List<String>) {
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) { covers.forEach { ArtworkBox(it, PICTURE, 9.dp) } }
}

@Composable
private fun LyricBars(size: LyricSize) {
    val colors = NatkiTheme.colors
    Canvas(Modifier.size(70.dp, PICTURE)) {
        val sung = (size.sp * 0.5f).dp.toPx()
        val other = sung * 0.6f
        val gap = 5.dp.toPx()
        var y = (this.size.height - sung - other * 2 - gap * 2) / 2f
        listOf(0.6f, 1f, 0.75f).forEachIndexed { line, share ->
            val high = if (line == 1) sung else other
            val wide = this.size.width * share
            drawRoundRect(colors.textPrimary, Offset(this.size.width - wide, y), Size(wide, high), CornerRadius(high / 2f), alpha = if (line == 1) 0.95f else 0.28f)
            y += high + gap
        }
    }
}

@Composable
private fun CoverAndAccent(song: Track?) {
    val colors = NatkiTheme.colors
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        if (song != null) ArtworkBox(song.thumbnail, PICTURE, 9.dp)
        Box(Modifier.size(28.dp).clip(CircleShape).background(colors.accent), contentAlignment = Alignment.Center) {
            Glyph(R.drawable.ic_play, null, colors.accentInk, 11.dp)
        }
    }
}

/** A finger and the way it came. */
@Composable
private fun Swipe() {
    val colors = NatkiTheme.colors
    Canvas(Modifier.size(70.dp, PICTURE)) {
        val tip = 10.dp.toPx()
        val end = Offset(size.width - tip, center.y)
        drawLine(Brush.horizontalGradient(listOf(colors.textPrimary.copy(alpha = 0f), colors.textPrimary.copy(alpha = 0.4f))), Offset(0f, end.y), Offset(end.x - tip, end.y), tip, StrokeCap.Round)
        drawCircle(colors.textPrimary, tip, end, alpha = 0.3f)
        drawCircle(colors.textPrimary, tip, end, alpha = 0.95f, style = Stroke(2.dp.toPx()))
    }
}

/** From here to there: dotted while the app may choose the way, a line once it is set. */
@Composable
private fun Route(isChosen: Boolean) {
    val colors = NatkiTheme.colors
    Canvas(Modifier.size(70.dp, PICTURE)) {
        val end = 4.5.dp.toPx()
        val y = center.y
        drawCircle(colors.textPrimary, end, Offset(end, y))
        drawCircle(colors.textPrimary, end, Offset(size.width - end, y))
        val from = end * 2 + 5.dp.toPx()
        val to = size.width - from
        if (isChosen) {
            drawLine(colors.textSecondary, Offset(from, y), Offset(to, y), 2.dp.toPx())
        } else {
            repeat(5) { drawCircle(colors.textTertiary, 1.5.dp.toPx(), Offset(from + (to - from) * it / 4f, y)) }
        }
    }
}

/** The listener, where the profile opens from. */
@Composable
fun ProfileButton(photo: String, label: String, onClick: () -> Unit) {
    if (photo.isEmpty()) {
        GlassDisc(R.drawable.ic_profile, label, onClick)
        return
    }
    val press = rememberPress(0.88f)
    Box(Modifier.size(48.dp).clickable(press.source, indication = null, role = Role.Button, onClickLabel = label, onClick = onClick), contentAlignment = Alignment.Center) {
        Box(press.modifier.size(40.dp).glassButton(CircleShape).clip(CircleShape)) {
            AsyncImage(photo, label, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize().padding(2.dp).clip(CircleShape))
        }
    }
}
