package app.natki.mobile.ui.guide

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import app.natki.mobile.core.LyricsPrefs
import app.natki.mobile.core.PlayerLook
import app.natki.mobile.core.Track
import app.natki.mobile.core.UserPlaylist
import app.natki.mobile.core.VideoUse
import app.natki.mobile.ui.AppTab
import app.natki.mobile.ui.BAR_COVER_CORNER
import app.natki.mobile.ui.DOCK_CORNER
import app.natki.mobile.ui.DOCK_ROOM
import app.natki.mobile.ui.DockActions
import app.natki.mobile.ui.FloatingDock
import app.natki.mobile.ui.FlyingCover
import app.natki.mobile.ui.LocalOfflineUi
import app.natki.mobile.ui.LocalPlayerLook
import app.natki.mobile.ui.LocalSongClock
import app.natki.mobile.ui.LocalSongRows
import app.natki.mobile.ui.PickActions
import app.natki.mobile.ui.LyricsActions
import app.natki.mobile.ui.LyricsUi
import app.natki.mobile.ui.NowPlayingScreen
import app.natki.mobile.ui.OfflineActions
import app.natki.mobile.ui.OfflineUi
import app.natki.mobile.ui.PAGE_EDGE
import app.natki.mobile.ui.PageTitle
import app.natki.mobile.ui.PlayerActions
import app.natki.mobile.ui.PlayerHint
import app.natki.mobile.ui.PlayerPanel
import app.natki.mobile.ui.PlaylistPickerSheet
import app.natki.mobile.ui.SongActions
import app.natki.mobile.ui.SongMenu
import app.natki.mobile.ui.SongMenuSheet
import app.natki.mobile.ui.SongRowsUi
import app.natki.mobile.ui.TEXT_EDGE
import app.natki.mobile.ui.TrackRow
import app.natki.mobile.ui.VideoSource
import app.natki.mobile.ui.components.Island
import app.natki.mobile.ui.components.IslandState
import app.natki.mobile.ui.components.LocalOverlays
import app.natki.mobile.ui.components.OverlayHost
import app.natki.mobile.ui.components.Overlays
import app.natki.mobile.ui.components.backdropSource
import app.natki.mobile.ui.components.rememberBackdrop
import app.natki.mobile.ui.components.rememberIslandState
import app.natki.mobile.ui.theme.NatkiTheme
import kotlinx.coroutines.delay

private const val TICK_MS = 250L

/** From one sheet to the next there is a moment without any. */
private const val BETWEEN_SHEETS_MS = 350L

/** Which song of the list the finger holds, clear of the one that is playing. */
private const val HELD_ROW = 2

/**
 * The app itself with sample songs in it, so what is practised here looks and feels the same later on. It has to start in
 * the upper left corner of the screen, the player measures its way from there.
 */
@Composable
internal fun PracticeApp(practice: Practice, look: PlayerLook, learn: (PlayerHint) -> Unit, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val app = remember { SampleApp(sampleSongs(context)) }
    val island = rememberIslandState()
    var panel by remember { mutableStateOf(PlayerPanel.COVER) }
    var menu by remember { mutableStateOf<SongMenu?>(null) }
    var adding by remember { mutableStateOf<Track?>(null) }
    // The next lesson starts from the list, wherever the one before was left
    var begun by rememberSaveable { mutableStateOf(practice.lesson) }
    LaunchedEffect(practice) {
        if (begun == practice.lesson) return@LaunchedEffect
        begun = practice.lesson
        menu = null
        adding = null
        island.close()
    }
    val place = when {
        island.isOpen -> panel.place
        menu != null || adding != null -> Place.MENU
        else -> Place.LIST
    }
    LaunchedEffect(place, practice) {
        if (place == Place.LIST && practice.place == Place.MENU) delay(BETWEEN_SHEETS_MS)
        practice.wentTo(place)
    }
    LaunchedEffect(app) {
        while (true) {
            delay(TICK_MS)
            app.passes(TICK_MS)
        }
    }

    val underDock = rememberBackdrop()
    val behind = rememberBackdrop()
    val overlays = remember(behind) { Overlays(behind) }
    var heldRow by remember { mutableStateOf(Rect.Zero) }
    var size by remember { mutableStateOf(IntSize.Zero) }
    var isTouched by remember { mutableStateOf(false) }
    val watches = Modifier.pointerInput(Unit) {
        awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            isTouched = true
            while (awaitPointerEvent(PointerEventPass.Initial).changes.any { it.pressed }) Unit
            isTouched = false
        }
    }
    val clock = remember(app) { { app.placeMs } }
    val progress: State<Map<String, Float>> = remember(app) { derivedStateOf { app.downloaded } }
    val offline = OfflineUi(
        songs = app.downloads,
        progress = progress,
        isPaused = false,
        actions = remember(app, practice) {
            OfflineActions(
                onDownload = {
                    app.download(it)
                    practice.did(Task.DOWNLOAD)
                },
                onRemove = app::forget,
                onKeep = {},
                onPause = {},
            )
        },
    )
    val rows = SongRowsUi(
        currentId = app.playback.currentTrack?.id,
        likedIds = app.liked,
        openMenu = { menu = it },
        playNext = {
            app.playNext(it)
            practice.did(Task.PULL_SONG)
        },
        toggleLike = app::toggleLike,
    )

    CompositionLocalProvider(
        LocalOfflineUi provides offline,
        LocalSongClock provides clock,
        LocalSongRows provides rows,
        LocalOverlays provides overlays,
        LocalPlayerLook provides look,
    ) {
        Box(modifier.onSizeChanged { size = it }.then(watches)) {
            Box(Modifier.fillMaxSize().backdropSource(behind, NatkiTheme.colors.canvas)) {
                Box(Modifier.fillMaxSize().backdropSource(underDock, NatkiTheme.colors.canvas)) { SongList(app) { heldRow = it } }
                Box(Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(start = 12.dp, end = 12.dp, bottom = 10.dp)) {
                    FloatingDock(
                        island = island,
                        backdrop = underDock,
                        selectedTab = AppTab.LIBRARY,
                        playback = app.playback,
                        isLiked = app.playback.currentTrack?.id in app.liked,
                        toast = null,
                        actions = remember(app, practice) { DockActions(selectTab = {}, app::togglePlaying, next = { app.skip(1) }, app::seek, app::toggleLike, dismissToast = {}) },
                        pickActions = PickActions({}, {}, {}, {}),
                    )
                }
                Player(app, practice, island, look, learn, onPanel = { panel = it }, openMenu = { menu = it })
            }
            menu?.let { SongMenuSheet(it, it.track.id in app.liked, app.playback, remember(app) { songActions(app) { song -> adding = song } }, onDismiss = { menu = null }) }
            adding?.let {
                val name = NatkiTheme.strings.guide.samplePlaylist
                val lists = remember(name) { listOf(UserPlaylist("sample", name, app.songs.size, app.songs)) }
                val added = { practice.did(Task.ADD_TO_PLAYLIST) }
                PlaylistPickerSheet(lists, onPick = { added() }, onNew = added, onDismiss = { adding = null })
            }
            OverlayHost(overlays)
            Finger(practice.ask, isTouched) { practice.ask?.let { aim(it, island, heldRow, size) } }
        }
    }
}

private val PlayerPanel.place: Place
    get() = when (this) {
        PlayerPanel.COVER -> Place.COVER
        PlayerPanel.LYRICS -> Place.LYRICS
        PlayerPanel.QUEUE -> Place.QUEUE
    }

private fun songActions(app: SampleApp, add: (Track) -> Unit) = SongActions(
    toggleLike = app::toggleLike,
    playNext = {},
    addToQueue = {},
    addToPlaylist = add,
    openSleepTimer = {},
    openFocus = {},
    openLyricsOptions = {},
)

@Composable
private fun SongList(app: SampleApp, heldAt: (Rect) -> Unit) {
    Column(Modifier.fillMaxSize().background(NatkiTheme.colors.canvas).statusBarsPadding().verticalScroll(rememberScrollState()).padding(bottom = DOCK_ROOM)) {
        PageTitle(NatkiTheme.strings.navLibrary, Modifier.padding(horizontal = TEXT_EDGE).padding(top = 20.dp, bottom = 12.dp))
        Column(Modifier.padding(horizontal = PAGE_EDGE), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            app.songs.forEachIndexed { index, song ->
                val at = if (index == HELD_ROW) Modifier.onGloballyPositioned { heldAt(it.boundsInRoot()) } else Modifier
                TrackRow(song, onPlay = { app.play(app.playback.queue.indexOf(song)) }, modifier = at)
            }
        }
    }
}

@Composable
private fun Player(
    app: SampleApp,
    practice: Practice,
    island: IslandState,
    look: PlayerLook,
    learn: (PlayerHint) -> Unit,
    onPanel: (PlayerPanel) -> Unit,
    openMenu: (SongMenu) -> Unit,
) {
    val playing = app.playback.currentTrack ?: return
    val lyrics = remember { LyricsUi(SampleLyrics, isLoading = false, sources = emptyList(), preferredSource = null, prefs = LyricsPrefs()) }
    val lyricsActions = remember { LyricsActions({}, {}, { _, _ -> }, { _, _ -> }, { _, _ -> }, { _, _ -> }, {}, {}) }
    val actions = remember(app, practice, island) {
        val turned = { change: () -> Unit ->
            val before = app.playback.currentIndex
            change()
            if (app.playback.currentIndex > before) practice.did(Task.NEXT_SONG)
        }
        PlayerActions(
            close = island::close,
            togglePlayPause = app::togglePlaying,
            seek = app::seek,
            previous = { app.skip(-1) },
            next = { turned { app.skip(1) } },
            cycleRepeat = app::cycleRepeat,
            toggleShuffle = app::toggleShuffle,
            hurry = { isOn ->
                app.hurry(isOn)
                if (!isOn) practice.did(Task.HURRY)
            },
            jumpTo = { turned { app.play(it) } },
            moveInQueue = { from, to ->
                app.move(from, to)
                practice.did(Task.MOVE_SONG)
            },
            removeFromQueue = app::remove,
            clearUpcoming = app::clearUpcoming,
            saveQueue = { _, _ -> },
            openSleepTimer = {},
            openFocus = {},
            video = VideoSource(VideoUse.OFF, VideoUse.OFF, { _, _ -> null }, { _, _ -> null }, {}, { app.placeMs }),
            toggleLike = app::toggleLike,
            learn = learn,
            openMenu = { song, openQueue -> openMenu(SongMenu(song, fromPlayer = true, openQueue = openQueue)) },
            openArtist = {},
        )
    }
    Island(island, DOCK_CORNER, BAR_COVER_CORNER, cover = { side -> FlyingCover(playing, side, island, look) }) {
        NowPlayingScreen(island, app.playback, playing.id in app.liked, lyrics, actions, lyricsActions, hint = null, onPanel = onPanel)
    }
}

/** Where a finger would do it, null where there is nothing to point at or the words say enough. */
private fun aim(ask: Task, island: IslandState, heldRow: Rect, size: IntSize): Move? {
    val cover = island.cover
    val (wide, high) = size.width.toFloat() to size.height.toFloat()
    return when (ask) {
        Task.OPEN_PLAYER -> Move(Offset(island.bar.left + island.bar.width * 0.35f, island.barCover.center.y))
        Task.SHOW_LYRICS, Task.BACK_TO_COVER -> cover?.let { Move(it.center) }
        Task.NEXT_SONG -> cover?.let { Move(Offset(wide * 0.76f, it.center.y), Offset(wide * 0.24f, it.center.y)) }
        Task.SHOW_QUEUE -> Move(Offset(wide / 2, high * 0.58f), Offset(wide / 2, high * 0.24f))
        Task.CLOSE_PLAYER -> Move(Offset(wide / 2, high * 0.22f), Offset(wide / 2, high * 0.62f))
        Task.HOLD_SONG -> Move(Offset(heldRow.left + heldRow.width * 0.4f, heldRow.center.y), stays = true)
        Task.PULL_SONG -> Move(Offset(heldRow.left + heldRow.width * 0.25f, heldRow.center.y), Offset(heldRow.left + heldRow.width * 0.6f, heldRow.center.y))
        Task.HURRY, Task.DOWNLOAD, Task.ADD_TO_PLAYLIST, Task.MOVE_SONG -> null
    }
}
