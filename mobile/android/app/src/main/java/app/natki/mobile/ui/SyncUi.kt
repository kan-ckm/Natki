package app.natki.mobile.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.indication
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.core.link.Brought
import app.natki.mobile.core.link.ComputerLink
import app.natki.mobile.core.link.LibrarySync
import app.natki.mobile.core.link.Removals
import app.natki.mobile.ui.components.LikedCover
import app.natki.mobile.ui.components.NatkiDialog
import app.natki.mobile.ui.components.glassButton
import app.natki.mobile.ui.components.rememberPress
import app.natki.mobile.ui.theme.NatkiTheme

/** Syncs from the library itself, and is a wave for as long as that takes. Only there with a computer to sync with. */
@Composable
internal fun SyncButton(link: ComputerLink, sync: LibrarySync) {
    val paired by link.state.collectAsState()
    if (paired.computer == null) return
    val state by sync.state.collectAsState()
    val colors = NatkiTheme.colors
    val words = NatkiTheme.strings.devices
    val label = if (state.isRunning) words.syncing else words.syncNow
    val press = rememberPress(0.88f)
    Box(
        modifier = Modifier
            .size(48.dp)
            .clickable(press.source, indication = null, enabled = !state.isRunning, role = Role.Button, onClick = sync::sync)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = press.modifier
                .size(38.dp)
                .glassButton(CircleShape)
                .indication(press.source, LocalIndication.current),
            contentAlignment = Alignment.Center,
        ) {
            if (state.isRunning) {
                val turn = waveTurn(isMoving = true)
                Canvas(Modifier.size(width = 20.dp, height = 38.dp)) { drawWave(0f, size.width, colors.accent, 5, turn) }
            } else {
                Glyph(R.drawable.ic_update, null, colors.textPrimary, 16.dp)
            }
        }
    }
}

/** Says how a sync went to someone who started it where nothing else would. */
@Composable
internal fun SyncNews(sync: LibrarySync, isShown: Boolean, tell: (String) -> Unit) {
    val strings = NatkiTheme.strings
    LaunchedEffect(sync, isShown, strings) {
        if (!isShown) return@LaunchedEffect
        var wasRunning = false
        sync.state.collect {
            val hasNews = !it.isQuiet || it.brought?.isEmpty == false
            if (wasRunning && !it.isRunning && it.hold == null && hasNews) tell(syncNote(it, it.problem, strings))
            wasRunning = it.isRunning
        }
    }
}

/** Asked wherever someone is: much would go because of the other device. Closing it only puts the question off. */
@Composable
internal fun HoldQuestion(sync: LibrarySync) {
    val state by sync.state.collectAsState()
    val hold = state.hold ?: return
    val words = NatkiTheme.strings.devices
    NatkiDialog(
        title = words.holdTitle(hold.onComputer),
        onDismiss = { sync.answer(Removals.ASK) },
        buttons = {
            NatkiPill({ sync.answer(Removals.APPLY) }, label = words.removeThem, tone = PillTone.DANGER)
            NatkiPill({ sync.answer(Removals.KEEP) }, label = words.keepThem, tone = PillTone.MAIN)
        },
    ) {
        Text(words.holdWhat(hold), color = NatkiTheme.colors.textSecondary, fontSize = 15.sp, lineHeight = 23.sp)
    }
}

/** On the cover of a playlist that came from the computer and wasn't opened yet. */
@Composable
internal fun BoxScope.NewMark() {
    val colors = NatkiTheme.colors
    val label = NatkiTheme.strings.devices.isNew
    Box(
        Modifier
            .align(Alignment.TopEnd)
            .padding(5.dp)
            .clip(CircleShape)
            .background(colors.canvas)
            .padding(2.5.dp)
            .size(9.dp)
            .clip(CircleShape)
            .background(colors.accent)
            .semantics { contentDescription = label },
    )
}

/** What the last sync added here, by its covers. */
@Composable
internal fun JustCame(brought: Brought, playlists: List<UserPlaylist>, openLiked: () -> Unit, open: (UserPlaylist) -> Unit) {
    val strings = NatkiTheme.strings
    val came = remember(brought, playlists) { playlists.filter { it.id in brought.playlists } }
    if (brought.likes.isEmpty() && came.isEmpty()) return
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(strings.devices.justCame, color = NatkiTheme.colors.textPrimary, fontSize = 15.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 4.dp))
        LazyRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            if (brought.likes.isNotEmpty()) {
                item(key = "liked") {
                    CoverCard(strings.filterLiked, "+${brought.likes.size}", CAME_SIDE, onClick = openLiked) { LikedCover(brought.likes, CAME_SIDE, CARD_CORNER) }
                }
            }
            items(came, key = { it.id }) { playlist ->
                CoverCard(playlist.name, playlist.detail(), CAME_SIDE, onClick = { open(playlist) }) { PlaylistCover(playlist, CAME_SIDE, CARD_CORNER) }
            }
        }
    }
}

private val CAME_SIDE = 104.dp
