package app.natki.mobile.playback

import android.os.Bundle
import androidx.annotation.OptIn
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.CommandButton
import androidx.media3.session.SessionCommand
import app.natki.mobile.R
import app.natki.mobile.i18n.NatkiStrings

/** The heart and repeat, which the notification, the lock screen and a watch show beside previous, play and next. */
@OptIn(UnstableApi::class)
object SessionButtons {
    private const val ACTION_LIKE = "app.natki.mobile.LIKE"
    private const val ACTION_REPEAT = "app.natki.mobile.REPEAT"

    val commands = listOf(ACTION_LIKE, ACTION_REPEAT).map { SessionCommand(it, Bundle.EMPTY) }

    fun of(isLiked: Boolean, repeat: RepeatUiMode, strings: NatkiStrings): List<CommandButton> {
        val (repeatIcon, repeatLabel) = when (repeat) {
            RepeatUiMode.OFF -> R.drawable.ic_repeat_off to strings.repeatOff
            RepeatUiMode.ALL -> R.drawable.ic_repeat to strings.repeat
            RepeatUiMode.ONE -> R.drawable.ic_repeat_one to strings.repeatOne
        }
        return listOf(
            button(ACTION_LIKE, if (isLiked) R.drawable.ic_heart_filled else R.drawable.ic_heart, if (isLiked) strings.unlike else strings.like),
            button(ACTION_REPEAT, repeatIcon, repeatLabel),
        )
    }

    /** False when the press was not on one of these. */
    fun press(action: String, playback: PlaybackController): Boolean {
        when (action) {
            ACTION_LIKE -> playback.toggleLike()
            ACTION_REPEAT -> playback.cycleRepeatMode()
            else -> return false
        }
        return true
    }

    private fun button(action: String, icon: Int, label: String): CommandButton =
        CommandButton.Builder(CommandButton.ICON_UNDEFINED).setCustomIconResId(icon).setDisplayName(label).setSessionCommand(SessionCommand(action, Bundle.EMPTY)).build()
}
