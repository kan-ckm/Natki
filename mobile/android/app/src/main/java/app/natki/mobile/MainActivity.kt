package app.natki.mobile

import android.Manifest
import android.content.pm.PackageManager
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.ViewModelProvider
import app.natki.mobile.ui.NatkiApp
import app.natki.mobile.ui.NatkiViewModel
import app.natki.mobile.update.GitHubAppUpdater
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    private val requestNotifications = registerForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { /* Media controls still work even if permission is declined */ }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // The app's first picture is the one already on the screen, fading between the two would only dim it
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) splashScreen.setOnExitAnimationListener { it.remove() }
        // The app is always dark, so the bars need light icons even when the system theme is light
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
        )

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            requestNotifications.launch(Manifest.permission.POST_NOTIFICATIONS)
        }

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
