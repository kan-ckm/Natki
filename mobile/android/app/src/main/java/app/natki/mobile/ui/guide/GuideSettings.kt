package app.natki.mobile.ui.guide

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.DrawableRes
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import app.natki.mobile.R
import app.natki.mobile.importer.BackgroundPermission
import app.natki.mobile.ui.Glyph
import app.natki.mobile.ui.ListHeading
import app.natki.mobile.ui.SettingRow
import app.natki.mobile.ui.SettingsGroup
import app.natki.mobile.ui.SettingsPage
import app.natki.mobile.ui.theme.NatkiTheme

/** Every lesson to do again, and the way to what people look for the most. */
@Composable
fun GuideSettings(lessonsDone: Set<String>, open: (Guide) -> Unit, importLink: () -> Unit, goTo: (SettingsPage) -> Unit) {
    val words = NatkiTheme.strings.guide
    val context = LocalContext.current
    var isStopped by remember { mutableStateOf(!BackgroundPermission.isGranted(context)) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { isStopped = !BackgroundPermission.isGranted(context) }
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Column {
            ListHeading(words.practise, isFirst = true)
            val lessons = Lesson.entries.map<Lesson, @Composable () -> Unit> { lesson ->
                { Leads(lesson.icon, words.lesson(lesson), isDone = lesson.name in lessonsDone) { open(Guide.Drill(lesson)) } }
            }
            SettingsGroup(*lessons.toTypedArray())
        }
        Column {
            ListHeading(words.whereIs, isFirst = false)
            val places = buildList<@Composable () -> Unit> {
                add { Leads(R.drawable.ic_link, words.fromLinks, onClick = importLink) }
                add { Leads(R.drawable.ic_computer, words.withComputer) { goTo(SettingsPage.DEVICES) } }
                add { Leads(R.drawable.ic_download, words.offline) { goTo(SettingsPage.DOWNLOADS) } }
                add { Leads(R.drawable.ic_lyrics, words.wrongLyrics) { goTo(SettingsPage.LYRICS) } }
                if (isStopped) add { Leads(R.drawable.ic_pause, words.stopsInBackground) { ask.launch(BackgroundPermission.request(context)) } }
            }
            SettingsGroup(*places.toTypedArray())
        }
        SettingsGroup({ Leads(R.drawable.ic_undo, words.again) { open(Guide.Tour()) } })
    }
}

private val Lesson.icon: Int
    @DrawableRes get() = when (this) {
        Lesson.PLAYER -> R.drawable.ic_play
        Lesson.SONGS -> R.drawable.ic_music
        Lesson.QUEUE -> R.drawable.ic_queue_music
    }

@Composable
private fun Leads(@DrawableRes icon: Int, title: String, isDone: Boolean = false, onClick: () -> Unit) {
    val colors = NatkiTheme.colors
    SettingRow(icon, title, Modifier.clickable(onClick = onClick)) {
        if (isDone) Glyph(R.drawable.ic_check, NatkiTheme.strings.screens.done, colors.accent, 15.dp) else Glyph(R.drawable.ic_chevron, null, colors.textTertiary, 16.dp)
    }
}
