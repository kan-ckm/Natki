package app.natki.mobile

import android.graphics.Color
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.ViewModelProvider
import app.natki.mobile.ui.NatkiApp
import app.natki.mobile.ui.NatkiViewModel
import app.natki.mobile.update.GitHubAppUpdater
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // The app's first picture is the one already on the screen, fading between the two would only dim it
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) splashScreen.setOnExitAnimationListener { it.remove() }
        // The app is always dark, so the bars need light icons even when the system theme is light
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
        )

        val app = NatkiApplication.from(this)
        val core = app.core
        val updater = GitHubAppUpdater(applicationContext)
        val playbackController = app.playback

        // Pause 250ms UI progress polling when the app moves off-screen to save battery
        lifecycle.addObserver(
            LifecycleEventObserver { _, event ->
                when (event) {
                    Lifecycle.Event.ON_START -> {
                        playbackController.setAppInForeground(true)
                        app.autoSync.appOpened()
                        app.importFromAccounts()
                        app.lookOnPhone()
                    }
                    Lifecycle.Event.ON_STOP -> playbackController.setAppInForeground(false)
                    else -> Unit
                }
            },
        )

        val viewModel = ViewModelProvider(
            this,
            NatkiViewModel.Factory(
                core = core,
                updater = updater,
                installedVersion = BuildConfig.VERSION_NAME,
                prefsStore = app.prefsStore,
                offline = app.offline,
                importer = app.linkImporter,
                avatars = app.avatars,
                synced = app.librarySync.changes,
                personal = app.personal,
                songCovers = app.songCovers,
                storage = app.storage,
                accountCalls = core,
            ),
        )[NatkiViewModel::class.java]

        setContent {
            NatkiApp(
                viewModel = viewModel,
                playbackController = playbackController,
                link = app.computerLink,
                sync = app.librarySync,
                autoSync = app.autoSync,
            )
        }
    }
}
