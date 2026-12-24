package io.narl.protonstream.remote

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.media.AudioManager
import android.view.KeyEvent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import uniffi.pstr_android.PhoneRemote
import uniffi.pstr_android.RemoteCardRecord
import uniffi.pstr_android.RemoteCommand
import uniffi.pstr_android.RemoteFieldRecord
import uniffi.pstr_android.RemoteFoundRecord
import uniffi.pstr_android.RemoteKey
import uniffi.pstr_android.RemoteStateRecord
import uniffi.pstr_android.RemoteVolume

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
    fun previousEpisode()

    /** Take the skip on offer, if there still is one. */
    fun skip()
    fun selectAudio(id: Long)

    /** 0 turns subtitles off. */
    fun selectSubtitle(id: Long)
}

/** The text field that has the focus, for the phone to type into. */
interface RemoteField {
    val label: String

    /** A password, which is never typed on the phone: its page is not encrypted. */
    val secret: Boolean

    fun type(text: String)
}

/** What the phone remote drives besides keys: the open player and the focused field. */
object PhoneRemoteTarget {
    @Volatile
    var player: RemotePlayer? = null

    @Volatile
    var field: RemoteField? = null
}

/** What the phone can start by itself: what there is to go on watching, and what a search found. */
class RemoteOffers(
    val shelf: List<RemoteCardRecord> = emptyList(),
    val found: RemoteFoundRecord? = null,
)

/** What the phone asks of the app's pages. */
class RemotePages(
    val onSearch: (String) -> Unit,
    val onHome: () -> Unit,
    /** Play a title's episode, by the title's key and the episode's link. */
    val onPlay: (title: String, episode: String) -> Unit,
    val onOpen: (title: String) -> Unit,
)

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
    hasPrevious = false,
    skip = null,
    volume = false,
    `field` = null,
    shelf = emptyList(),
    found = null,
)

/**
 * Act on what the phones paired with [remote] ask for, and tell them what is
 * playing, for as long as this is composed.
 *
 * Keys land where the TV remote's own would ([pressFromPhone]), so every
 * screen that works with a remote works with a phone without knowing about it.
 * What a key cannot do well (seek to a point, pick a track, type) goes to the
 * open player, the focused text field or [pages]. Home is the app's home, not
 * the launcher's: an app cannot press the system's Home key.
 */
@Composable
fun PhoneRemoteHost(remote: PhoneRemote, offers: RemoteOffers, pages: RemotePages) {
    val activity = LocalContext.current.findActivity()
    val audio = LocalContext.current.getSystemService(AudioManager::class.java)
    val offered by rememberUpdatedState(offers)
    val app by rememberUpdatedState(pages)
    LaunchedEffect(remote) {
        val acted = Channel<Unit>(Channel.CONFLATED)
        launch {
            while (isActive) {
                val now = PhoneRemoteTarget.player?.remoteState() ?: NothingPlaying
                val field = PhoneRemoteTarget.field?.let { RemoteFieldRecord(it.label, it.secret) }
                remote.setState(
                    now.copy(
                        volume = audio != null && !audio.isVolumeFixed,
                        `field` = field,
                        shelf = offered.shelf,
                        found = offered.found,
                    ),
                )
                // What a command changed is told as soon as it shows here.
                if (withTimeoutOrNull(STATE_INTERVAL_MS) { acted.receive() } != null) delay(SETTLE_MS)
            }
        }
        while (isActive) {
            val command = remote.nextCommand() ?: break
            val player = PhoneRemoteTarget.player
            when (command) {
                is RemoteCommand.Key -> if (command.key == RemoteKey.HOME) {
                    app.onHome()
                } else {
                    activity?.pressFromPhone(keyCode(command.key))
                }
                RemoteCommand.PlayPause -> player?.playPause()
                is RemoteCommand.SeekBy -> player?.seekBy(command.seconds)
                is RemoteCommand.SeekTo -> player?.seekTo(command.seconds)
                RemoteCommand.NextEpisode -> player?.nextEpisode()
                RemoteCommand.PreviousEpisode -> player?.previousEpisode()
                RemoteCommand.Skip -> player?.skip()
                is RemoteCommand.Volume -> audio?.adjustStreamVolume(
                    AudioManager.STREAM_MUSIC,
                    when (command.change) {
                        RemoteVolume.UP -> AudioManager.ADJUST_RAISE
                        RemoteVolume.DOWN -> AudioManager.ADJUST_LOWER
                        RemoteVolume.MUTE -> AudioManager.ADJUST_TOGGLE_MUTE
                    },
                    AudioManager.FLAG_SHOW_UI,
                )
                is RemoteCommand.Audio -> player?.selectAudio(command.id)
                is RemoteCommand.Subtitle -> player?.selectSubtitle(command.id)
                is RemoteCommand.Search -> if (command.text.isNotBlank()) app.onSearch(command.text)
                is RemoteCommand.Type -> PhoneRemoteTarget.field
                    ?.takeIf { it.label == command.`field` && !it.secret }
                    ?.type(command.text)
                is RemoteCommand.Play -> app.onPlay(command.title, command.episode)
                is RemoteCommand.Open -> app.onOpen(command.title)
            }
            acted.trySend(Unit)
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

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}

/** How often the phone's page learns the position: it polls once a second. */
private const val STATE_INTERVAL_MS = 1_000L

/** How long a key takes to show in the player or move the focus. */
private const val SETTLE_MS = 120L
