package app.natki.mobile.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.DrawableRes
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.Track
import app.natki.mobile.core.offline.PlayRecord
import app.natki.mobile.ui.components.NatkiSheet
import app.natki.mobile.ui.components.SheetGroup
import app.natki.mobile.ui.components.SheetRow
import app.natki.mobile.ui.components.SoftCover
import app.natki.mobile.ui.components.rememberPress
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import coil.compose.AsyncImage
import kotlinx.coroutines.launch
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale

class ProfileActions(
    val setName: (String) -> Unit,
    /** Without a photo the one that is there goes. */
    val setPhoto: (String?) -> Unit,
    val listens: suspend () -> List<PlayRecord>,
    val play: (List<Track>, Int) -> Unit,
)

/** The listener's card, `id_card` in native/src/shell/profiles.rs: the photo in front, itself blurred behind. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ProfileCard(state: NatkiUiState, actions: ProfileActions) {
    val colors = NatkiTheme.colors
    val words = NatkiTheme.strings.screens.profile
    val profile = state.profile
    val shape = RoundedCornerShape(22.dp)
    var naming by remember { mutableStateOf(false) }
    var photoMenu by remember { mutableStateOf(false) }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { if (it != null) actions.setPhoto(it.toString()) }
    val pick = { picker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
    val joined = remember(profile.joinedAtMs, state.language) {
        val date = Instant.ofEpochMilli(profile.joinedAtMs).atZone(ZoneId.systemDefault())
        date.format(DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(Locale.forLanguageTag(state.language.code)))
    }

    Box(
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(Brush.linearGradient(listOf(colors.surfaceHover, colors.surface)))
            .border(1.dp, colors.borderGlass, shape),
    ) {
        if (profile.photo.isNotEmpty()) {
            SoftCover(profile.photo, Modifier.matchParentSize(), strength = 0.88f)
            // The words stay readable over a bright photo
            Box(Modifier.matchParentSize().background(Brush.verticalGradient(listOf(colors.panel.copy(alpha = 0.5f), colors.canvas.copy(alpha = 0.72f)))))
        }
        Column(modifier = Modifier.padding(start = 18.dp, end = 18.dp, top = 14.dp, bottom = 10.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                Image(painterResource(R.drawable.natki_logo), contentDescription = null, modifier = Modifier.size(28.dp))
                Text("NATKI LISTENER", color = colors.textSecondary, fontSize = 10.5.sp, fontWeight = FontWeight.Bold, letterSpacing = 0.1.em)
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                Avatar(profile.photo, words.photo) { if (profile.photo.isEmpty()) pick() else photoMenu = true }
                Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
                    Text(profile.name.ifBlank { words.stranger }, style = NatkiTypography.display(23f, colors.textPrimary), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(words.joined(joined), color = colors.textSecondary, fontSize = 12.sp)
                    FlowRow(
                        modifier = Modifier.padding(top = 4.dp),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        CardChip(R.drawable.ic_heart_filled, words.liked(state.likedSongs.size))
                        CardChip(R.drawable.ic_download, words.offline(state.offlineSongs.size))
                        CardChip(R.drawable.ic_library, words.playlists(state.playlists.size))
                    }
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("ID · ${profile.cardNumber}", style = NatkiTypography.mono(11f, colors.textTertiary), modifier = Modifier.weight(1f))
                NatkiPill(onClick = { naming = true }, icon = R.drawable.ic_edit, label = words.editName)
            }
        }
    }

    if (naming) {
        NameDialog(words.editName, profile.name, NatkiTheme.strings.screens.done, actions.setName, words.namePlaceholder, mayBeEmpty = true) { naming = false }
    }
    if (photoMenu) {
        NatkiSheet({ photoMenu = false }, title = words.photo) { close ->
            SheetGroup {
                SheetRow(R.drawable.ic_album, words.choosePhoto, { close(pick) })
                SheetRow(R.drawable.ic_close, words.removePhoto, { close { actions.setPhoto(null) } }, danger = true)
            }
        }
    }
}

@Composable
private fun Avatar(photo: String, label: String, onClick: () -> Unit) {
    val colors = NatkiTheme.colors
    val press = rememberPress()
    Box(
        modifier = press.modifier
            .size(88.dp)
            .clip(CircleShape)
            .background(colors.surfaceHover)
            .border(2.dp, colors.textPrimary.copy(alpha = 0.24f), CircleShape)
            .clickable(press.source, indication = null, onClickLabel = label, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        if (photo.isEmpty()) {
            Glyph(R.drawable.ic_plus, label, colors.textPrimary, 28.dp)
        } else {
            AsyncImage(photo, contentDescription = label, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize().padding(2.dp).clip(CircleShape))
        }
    }
}

@Composable
private fun CardChip(@DrawableRes icon: Int, text: String) {
    val colors = NatkiTheme.colors
    Row(
        modifier = Modifier.clip(CircleShape).background(colors.canvas.copy(alpha = 0.28f)).padding(horizontal = 9.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Glyph(icon, null, colors.textSecondary, 11.dp)
        Text(text, color = colors.textPrimary, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold)
    }
}
