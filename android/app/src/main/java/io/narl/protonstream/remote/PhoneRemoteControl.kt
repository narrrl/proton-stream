package io.narl.protonstream.remote

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.os.SystemClock
import android.view.KeyEvent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import uniffi.pstr_android.PhoneRemote
import uniffi.pstr_android.RemoteCommand
import uniffi.pstr_android.RemoteKey
import uniffi.pstr_android.RemoteStateRecord

/**
 * What the player lends the phone remote while it is open. Registered in
 * [PhoneRemoteTarget] by the player screen and taken back when it closes.
 */
interface RemotePlayer {
    fun remoteState(): RemoteStateRecord
    fun playPause()
    fun seekBy(seconds: Double)
    fun seekTo(seconds: Double)
    fun nextEpisode()
    fun selectAudio(id: Long)

    /** 0 turns subtitles off. */
    fun selectSubtitle(id: Long)
}

/** The player the phone remote drives, if one is open. */
object PhoneRemoteTarget {
    @Volatile
    var player: RemotePlayer? = null
}

/** What the phone shows when nothing plays. */
val NothingPlaying = RemoteStateRecord(
    title = null,
    subtitle = null,
    paused = true,
    position = 0.0,
    duration = null,
    audio = emptyList(),
    subtitles = emptyList(),
    hasNext = false,
)

/**
 * Act on what the phones paired with [remote] ask for, and tell them what is
 * playing, for as long as this is composed.
 *
 * Keys reach the app as the TV remote's own would, through the activity, so
 * every screen that works with a remote works with a phone without knowing
 * about it. What a key cannot do well (seek to a point, pick a track, type a
 * search) goes to the open player or to [onSearch]. Home is the app's home,
 * not the launcher's: an app cannot press the system's Home key.
 */
@Composable
fun PhoneRemoteHost(remote: PhoneRemote, onSearch: (String) -> Unit, onHome: () -> Unit) {
    val activity = LocalContext.current.findActivity()
    val search by rememberUpdatedState(onSearch)
    val home by rememberUpdatedState(onHome)
    LaunchedEffect(remote) {
        launch {
            while (isActive) {
                remote.setState(PhoneRemoteTarget.player?.remoteState() ?: NothingPlaying)
                delay(STATE_INTERVAL_MS)
            }
        }
        while (isActive) {
            val command = remote.nextCommand() ?: break
            val player = PhoneRemoteTarget.player
            when (command) {
                is RemoteCommand.Key -> if (command.key == RemoteKey.HOME) {
                    home()
                } else {
                    activity?.press(keyCode(command.key))
                }
                RemoteCommand.PlayPause -> player?.playPause()
                is RemoteCommand.SeekBy -> player?.seekBy(command.seconds)
                is RemoteCommand.SeekTo -> player?.seekTo(command.seconds)
                RemoteCommand.NextEpisode -> player?.nextEpisode()
                is RemoteCommand.Audio -> player?.selectAudio(command.id)
                is RemoteCommand.Subtitle -> player?.selectSubtitle(command.id)
                is RemoteCommand.Search -> if (command.text.isNotBlank()) search(command.text)
            }
        }
    }
}

private fun keyCode(key: RemoteKey): Int = when (key) {
    RemoteKey.UP -> KeyEvent.KEYCODE_DPAD_UP
    RemoteKey.DOWN -> KeyEvent.KEYCODE_DPAD_DOWN
    RemoteKey.LEFT -> KeyEvent.KEYCODE_DPAD_LEFT
    RemoteKey.RIGHT -> KeyEvent.KEYCODE_DPAD_RIGHT
    RemoteKey.OK -> KeyEvent.KEYCODE_DPAD_CENTER
    RemoteKey.BACK -> KeyEvent.KEYCODE_BACK
    RemoteKey.MENU -> KeyEvent.KEYCODE_MENU
    RemoteKey.HOME -> KeyEvent.KEYCODE_HOME
}

/** A key pressed and let go, as a remote sends it. */
private fun Activity.press(code: Int) {
    val now = SystemClock.uptimeMillis()
    dispatchKeyEvent(KeyEvent(now, now, KeyEvent.ACTION_DOWN, code, 0))
    dispatchKeyEvent(KeyEvent(now, SystemClock.uptimeMillis(), KeyEvent.ACTION_UP, code, 0))
}

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}

/** How often the phone's page learns the position: it polls once a second. */
private const val STATE_INTERVAL_MS = 1_000L
