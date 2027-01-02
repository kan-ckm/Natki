package app.natki.mobile.ui

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.media.MediaRouter
import android.media.MediaRouter2
import android.os.Build
import android.provider.Settings

/** Where the music comes out, as the system itself lists it. */
object Speakers {
    /** What is playing it now, in the phone's own language. */
    fun current(context: Context): String? =
        context.getSystemService(MediaRouter::class.java)?.getSelectedRoute(MediaRouter.ROUTE_TYPE_LIVE_AUDIO)?.getName(context)?.toString()?.ifBlank { null }

    /** The system's own list. Every Android has had it somewhere else, and where there is none the Bluetooth settings open. */
    fun choose(context: Context): Boolean {
        if (Build.VERSION.SDK_INT >= 34 && MediaRouter2.getInstance(context).showSystemOutputSwitcher()) return true
        if (Build.VERSION.SDK_INT in 31..33) {
            val dialog = Intent("com.android.systemui.action.LAUNCH_MEDIA_OUTPUT_DIALOG").setPackage("com.android.systemui").putExtra("package_name", context.packageName)
            if (context.packageManager.queryBroadcastReceivers(dialog, 0).isNotEmpty()) {
                context.sendBroadcast(dialog)
                return true
            }
        }
        val panel = Intent("com.android.settings.panel.action.MEDIA_OUTPUT").putExtra("com.android.settings.panel.extra.PACKAGE_NAME", context.packageName)
        return (Build.VERSION.SDK_INT >= 29 && open(context, panel)) || open(context, Intent(Settings.ACTION_BLUETOOTH_SETTINGS))
    }

    private fun open(context: Context, intent: Intent): Boolean = try {
        context.startActivity(intent)
        true
    } catch (_: ActivityNotFoundException) {
        false
    } catch (_: SecurityException) {
        false
    }
}
