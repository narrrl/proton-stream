package io.narl.protonstream.playback

import io.narl.protonstream.native.reason
import android.app.Activity
import android.content.pm.ActivityInfo
import android.graphics.PixelFormat
import android.os.SystemClock
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.WindowManager
import android.view.accessibility.AccessibilityManager
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Toc
import androidx.compose.material.icons.automirrored.filled.VolumeOff
import androidx.compose.material.icons.automirrored.filled.VolumeUp
import androidx.compose.material.icons.filled.Audiotrack
import androidx.compose.material.icons.filled.Bedtime
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.LockOpen
import androidx.compose.material.icons.filled.Speed
import androidx.compose.material.icons.filled.Forward30
import androidx.compose.material.icons.filled.Fullscreen
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.FullscreenExit
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Replay10
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material.icons.filled.Subtitles
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.foundation.focusable
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import uniffi.pstr_android.RemoteTrackRecord
import uniffi.pstr_android.RemoteStateRecord
import io.narl.protonstream.remote.NothingPlaying
import io.narl.protonstream.ui.ChoiceText
import io.narl.protonstream.remote.RemotePlayer
import io.narl.protonstream.remote.PhoneRemoteTarget
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import io.narl.protonstream.settings.SettingsStore
import io.narl.protonstream.native.NativeRuntime
import io.narl.protonstream.ui.focusHighlight
import io.narl.protonstream.ui.isTelevision
import io.narl.protonstream.ui.keyDriven
import io.narl.protonstream.ui.shownName
import io.narl.protonstream.ui.tryFocus
import io.narl.protonstream.ui.theme.AccentButton
import io.narl.protonstream.ui.theme.AccentTrack
import io.narl.protonstream.ui.theme.EdgedButton
import io.narl.protonstream.ui.theme.QuietButton
import io.narl.protonstream.ui.theme.TonalButton
import io.narl.protonstream.ui.thumbnailSource
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material.icons.filled.VideoLibrary
import androidx.compose.foundation.layout.PaddingValues
import io.narl.protonstream.ui.theme.AccentProgress
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import io.narl.protonstream.ui.RemoteArtwork
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.ui.draw.clip
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.pstr_android.MpvOptionRecord
import uniffi.pstr_android.SubtitleStyleRecord
import uniffi.pstr_android.ChapterEntry
import uniffi.pstr_android.ChapterKind
import uniffi.pstr_android.EpisodeRecord
import uniffi.pstr_android.TitleRecord
import uniffi.pstr_android.TrackPreferencesRecord
import uniffi.pstr_android.skipOffer
import kotlin.math.ceil
import kotlin.math.roundToInt
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.produceState
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusManager
import androidx.compose.ui.platform.LocalFocusManager

/** How long the controls stay up after a tap. */
private const val CONTROLS_SECONDS = 4L

/** How long the "up next" card counts down before it loads the next episode. */
private const val UP_NEXT_SECONDS = 10

/** How far a double tap on either side of the picture seeks. */
private const val DOUBLE_TAP_SECONDS = 10

/** How often the player reads its decoder line on a TV. */
private const val DECODER_READ_MS = 1_000L

/** How long the double-tap seek mark stays up. */
private const val NUDGE_MS = 700L

/** The keys a locked player swallows: a remote's, not the system's. */
private val REMOTE_KEYS = setOf(
    Key.DirectionLeft, Key.DirectionRight, Key.DirectionUp, Key.DirectionDown,
    Key.DirectionCenter, Key.Enter, Key.NumPadEnter, Key.Spacebar,
    Key.MediaPlayPause, Key.MediaPlay, Key.MediaPause,
    Key.MediaRewind, Key.MediaFastForward, Key.MediaSkipBackward, Key.MediaSkipForward,
    Key.MediaNext, Key.MediaPrevious, Key.MediaStop,
)

/** How long the unlock button stays up after a tap on a locked player. */
private const val UNLOCK_SHOWN_MS = 3_000L

/** How close to the end the next episode's opening blocks are fetched. */
private const val WARM_NEXT_SECONDS = 120.0

/** Past this much of an episode it counts as watched. */
internal const val WATCHED_FRACTION = 0.9

/** The loudest this app plays. Matches `pstr_core::prefs`, which stores it. */
private const val MAX_VOLUME = 100f

/**
 * The narrowest layout the in-app volume slider is worth the room it costs.
 *
 * Below it — a phone held upright — the transport row is already five controls
 * wide, and the device's own volume keys are the better answer.
 */
private val VOLUME_SLIDER_MIN_WIDTH = 720.dp

/** Narrower than this, the pickers past subtitles go behind "More". */
private val INLINE_CONTROLS_MIN_WIDTH = 560.dp

/**
 * The player, as its own screen on the activity's own window.
 *
 * Not a dialog: a dialog window has its own insets and cannot be told to draw
 * into the display cutout. Owning the activity window is what makes
 * "fullscreen" mean the whole panel, notch included.
 *
 * [episodes] is the title's episodes in display order and [index] the one that is
 * open, which is what previous/next and autoplay walk. The index is hoisted so
 * that it survives process recreation with the rest of the navigation state —
 * this screen is destroyed and rebuilt by a dark-mode toggle like any other.
 */
@Composable
fun PlayerScreen(
    title: TitleRecord,
    episodes: List<EpisodeRecord>,
    index: Int,
    host: LibmpvHost?,
    minimized: Boolean,
    onIndexChange: (Int) -> Unit,
    onSaveProgress: (EpisodeRecord, Double, Double, Boolean) -> Unit,
    onMinimize: () -> Unit,
    onClose: () -> Unit,
    /** The episode left the library while it played; said once, briefly. */
    gone: Boolean = false,
) {
    val context = LocalContext.current
    val haptics = LocalHapticFeedback.current
    val activity = context as? Activity
    val titleKey = title.key
    val episode = episodes.getOrNull(index)

    // Minimised, this screen keeps the stream and the effects that own it, and
    // draws nothing: no surface — mpv plays on without one, exactly as it does
    // while the app is in the background — no immersive window, and no back
    // handler, because back belongs to the page the viewer went to.
    if (!minimized) {
        ImmersiveWindow(activity)
        // Back leaves the video rather than ending it. Stopping is the mini
        // transport's ✕, which is the one place it is unambiguous.
        BackHandler(onBack = onMinimize)
    }

    // The transport reads state only this host publishes, so the interface
    // alone is not enough to draw a player.
    val nativeHost = host as? NativeMpvHost
    if (nativeHost == null || episode == null) {
        if (minimized) return
        Box(Modifier.fillMaxSize().background(Color.Black), contentAlignment = Alignment.Center) {
            Text(
                if (nativeHost == null) "Playback is unavailable: this build does not include libmpv."
                else "This title has no episode to play.",
                color = Color.White,
            )
        }
        return
    }

    val key = mediaKey(episode)
    // Retry opens the episode again from scratch: a new stream, through the
    // bridge's session refresh, from where the failed one stopped.
    var attempt by remember(key) { mutableIntStateOf(0) }
    var retryFrom by remember(key) { mutableStateOf<Double?>(null) }
    val session = remember(key, attempt) { RustStreamSession(episode) }
    var playbackError by remember(key) { mutableStateOf<String?>(null) }
    // From the click until mpv has the file: the share session, the revision
    // and its block list all come first, and on a slow link that is seconds of
    // black screen unless something says so.
    var opening by remember(key, attempt) { mutableStateOf(true) }

    LaunchedEffect(session, host) {
        runCatching {
            val startup = withContext(Dispatchers.IO) {
                session.open()
                val engine = NativeRuntime.engine()
                // A choice made on this title wins; without one, the choice the
                // viewer made anywhere else does. Both are the desktop client's
                // fallback chain, and it is what makes "Japanese with English
                // subtitles" a thing you say once rather than once per show.
                val show = engine.titleTrackPreferences(titleKey)
                val global = engine.playbackPrefs()
                val watch = engine.watchState(episode.shareId, episode.linkId)
                Startup(
                    nativeHandle = session.nativeHandle(),
                    size = session.size(),
                    orderedParts = session.openOrderedParts(),
                    // A finished episode restarts rather than resuming three
                    // seconds from its own credits.
                    startPosition = retryFrom ?: watch?.takeUnless { it.watched }?.positionSecs ?: 0.0,
                    audioLanguage = show?.audioLanguage ?: global.audioLanguage,
                    subtitleLanguage = show?.subtitleLanguage ?: global.subtitleLanguage,
                    subtitles = show?.subtitles ?: global.subtitles,
                    volume = global.volume,
                    muted = global.muted,
                    speed = global.speed,
                    subtitleOptions = runCatching { engine.subtitleOptions() }.getOrDefault(emptyList()),
                )
            }
            // Before the load: these are options of the player, not of the
            // file, and the first line of subtitles is drawn in them.
            nativeHost.setSubtitleOptions(startup.subtitleOptions)
            nativeHost.play(
                key, startup.nativeHandle, startup.size, startup.startPosition,
                startup.audioLanguage, startup.subtitleLanguage, startup.subtitles,
                SettingsStore(context).videoDecoder.mpvValue(context), startup.orderedParts,
            )

            // After the load, because mpv keeps none of the three across one.
            nativeHost.setVolume(startup.volume)
            nativeHost.setMuted(startup.muted)
            nativeHost.setSpeed(startup.speed)
            session.transferToPlayer()
            // While mpv opens the episode, and off the spinner's path: the host
            // holds them until it has the file.
            launch(Dispatchers.IO) {
                val files = NativeRuntime.engine()
                    .openSubtitles(episode.shareId, episode.linkId, startup.subtitleLanguage)
                nativeHost.addSubtitles(key, files, startup.subtitles)
            }
        }.onFailure { playbackError = it.reason ?: "Playback failed" }
        opening = false
    }

    // Per episode: the stream Rust holds open. The surface is the screen's, not
    // this episode's, so detaching it belongs to the effect below and not here.
    DisposableEffect(session) { onDispose { session.close(nativeHost) } }
    DisposableEffect(nativeHost) { onDispose { nativeHost.detachSurface() } }

    val state by nativeHost.state.collectAsState()
    val chapters by nativeHost.chapters.collectAsState()
    val tracks by nativeHost.tracks.collectAsState()
    // Read once: a preference the viewer changes mid-episode applies to the
    // next one, and re-reading the store per frame would not.
    var autoSkip by remember { mutableStateOf(false) }
    var autoplay by remember { mutableStateOf(true) }
    LaunchedEffect(Unit) {
        runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().playbackPrefs() } }
            .onSuccess { autoSkip = it.autoSkip; autoplay = it.autoplayNext }
    }

    // Resume position, written only from readings that carry this episode's
    // name: one host serves every episode, and an unattributed reading is the
    // previous one's clock.
    fun save() {
        val current = nativeHost.state.value
        if (current.media == key && current.duration > 0.0) {
            onSaveProgress(
                episode,
                current.position.coerceIn(0.0, current.duration),
                current.duration,
                // Watched means played to the end. An episode that was stopped,
                // or that mpv could not play at all, also "ended" — recording
                // either as watched retires an episode nobody saw.
                current.endReason == EndReason.Eof ||
                    current.position >= current.duration * WATCHED_FRACTION,
            )
        }
    }
    // The five-second save is PlaybackService's, which outlives this screen;
    // these are the moments only the screen sees.
    DisposableEffect(key) { onDispose { save() } }

    val next = episodes.getOrNull(index + 1)
    // Both walks tell the host they are one, so the foreground service holds
    // through the gap where nothing is loaded — see NativeMpvHost.advancing.
    fun advance() {
        save()
        next?.let { nativeHost.beginTransition(); onIndexChange(index + 1) }
    }
    fun retreat() {
        if (index == 0) return
        save()
        nativeHost.beginTransition()
        onIndexChange(index - 1)
    }
    fun jumpTo(target: Int) {
        if (target == index || target !in episodes.indices) return
        save()
        nativeHost.beginTransition()
        onIndexChange(target)
    }

    // What the media notification and the lock screen show. Neither can reach
    // this composition, and both have to name the episode rather than the app.
    LaunchedEffect(key, index, episodes.size, title.key) {
        nativeHost.publish(
            NowPlaying(
                media = key,
                title = episode.label,
                show = title.displayName,
                detail = episode.detail,
                artworkUrl = title.posterUrl ?: title.backdropUrl,
                artworkFile = episode.thumbnailSource,
                hasPrevious = index > 0,
                hasNext = next != null,
            ),
        )
    }
    // Those same surfaces walk the playlist through here, because this is where
    // the open episode lives. Both callbacks run on the main thread.
    DisposableEffect(nativeHost, index, episodes.size) {
        nativeHost.onSkipNext = { advance() }
        nativeHost.onSkipPrevious = { retreat() }
        onDispose {
            nativeHost.onSkipNext = null
            nativeHost.onSkipPrevious = null
        }
    }

    // Autoplay fires on a clean end of file only, and only for this episode's
    // own reading — never on a failure, and never on the outgoing file's.
    // Cancelled from the end-of-file card: the viewer chose to stay.
    var stay by remember(key) { mutableStateOf(false) }
    // The sleep timer set for the end of this episode stops it there instead.
    val sleep by nativeHost.sleep.collectAsState()
    val stopsAfterThis = (sleep as? SleepTimer.EndOf)?.media == key
    LaunchedEffect(state.endReason, state.media) {
        if (state.endReason != EndReason.Eof || state.media != key) return@LaunchedEffect
        if (stopsAfterThis) {
            nativeHost.setSleepTimer(null)
        } else if (autoplay && !stay && next != null) {
            advance()
        }
    }
    // A timer for the end of an episode the viewer has since moved on from
    // was about that episode.
    LaunchedEffect(key) {
        val timer = nativeHost.sleep.value
        if (timer is SleepTimer.EndOf && timer.media != key) nativeHost.setSleepTimer(null)
    }
    // A file mpv could not play ends like any other. Saying so is the whole
    // difference between a broken episode and an app that silently skipped one.
    LaunchedEffect(state.endReason, state.media) {
        if (state.endReason == EndReason.Failed && state.media == key) {
            playbackError = "This episode could not be played."
        }
    }
    // A stall is not an error: the stream asks again until the connection is
    // back, and the picture goes on by itself. So nothing is asked of the
    // viewer, and nothing stays on screen once it plays; only the words change.
    var slow by remember(key, attempt) { mutableStateOf(false) }
    LaunchedEffect(state.stalled, key, attempt) {
        slow = false
        if (state.stalled) {
            delay(STALL_LIMIT_MS)
            slow = true
        }
    }
    // What mpv itself complained about, which the play call never sees: by the
    // time a header turns out to be unreadable it has long since returned.
    val problem by nativeHost.problem.collectAsState()
    LaunchedEffect(problem) { problem?.let { playbackError = it } }
    // An error over a picture that moves is out of date, once it was up long
    // enough to read.
    val moving = state.media == key && !state.ended && !state.paused && !state.stalled
    LaunchedEffect(playbackError, moving) {
        if (playbackError == null || !moving) return@LaunchedEffect
        val from = nativeHost.state.value.position
        nativeHost.state.first { it.media == key && it.position > from + 4.0 }
        playbackError = null
        nativeHost.clearProblem()
    }

    // Whether mpv's readings are this episode's. Not while the next one opens:
    // the last one's credits play on until it is loaded, and read against the
    // new index they offered the episode after the next as up next.
    val playingThis = state.media == key
    // The picture's Surface while it exists, for the refresh-rate hint below.
    var videoSurface by remember { mutableStateOf<Surface?>(null) }
    // Tell the display the file's frame rate, so a 24 or 30 fps episode gets
    // a refresh rate it divides evenly (60 Hz rather than 90 Hz on a Pixel)
    // and every frame stays on screen equally long. Seamless switches only:
    // no blank screen for a mode change. Cleared when the episode ends.
    val frameRate = if (playingThis && !state.ended) state.frameRate else 0.0
    LaunchedEffect(videoSurface, frameRate) {
        videoSurface?.hintFrameRate(frameRate)
    }
    val offer = remember(chapters, key, playingThis, (state.position * 4).roundToInt()) {
        if (!playingThis) return@remember null
        runCatching { skipOffer(chapters, state.position) }.getOrNull()
    }
    // Near the end, fetch the next episode's opening blocks, so autoplay or
    // "Play now" starts from the cache. The last two minutes or the credits,
    // whichever comes first: late enough that stopping after one episode has
    // not cost a download, early enough to matter.
    val nearEnd = playingThis && state.duration > 0.0 && (
        state.duration - state.position < WARM_NEXT_SECONDS ||
            chapters.creditsStart?.let { state.position >= it } == true
        )
    LaunchedEffect(key, nearEnd) {
        val upcoming = next ?: return@LaunchedEffect
        if (!nearEnd) return@LaunchedEffect
        runCatching {
            NativeRuntime.engine().warmEpisode(upcoming.shareId, upcoming.volumeId, upcoming.linkId)
        }
    }
    // Auto-skip is offered once per chapter: seeking back into an opening on
    // purpose must not be undone by the setting that skipped it.
    val skipped = remember(key) { mutableSetOf<Long>() }
    LaunchedEffect(offer?.target) {
        val target = offer?.target ?: return@LaunchedEffect
        val chapter = chapters.entries.lastOrNull { state.position + 0.001 >= it.start } ?: return@LaunchedEffect
        if (autoSkip && !state.paused && skipped.add(chapter.index)) nativeHost.seek(target)
    }

    // A file whose chapters name no opening or ending asks AniSkip, once, when
    // its length is known. Only with posters and descriptions on: anything
    // else, an error included, leaves the file as its chapters made it.
    val lengthKnown = playingThis && state.duration > 0.0
    LaunchedEffect(key, lengthKnown) {
        if (!lengthKnown) return@LaunchedEffect
        val named = chapters.entries.any { it.kind == ChapterKind.OPENING || it.kind == ChapterKind.ENDING }
        if (named) return@LaunchedEffect
        val ranges = runCatching {
            NativeRuntime.engine().skipTimes(titleKey, episode.shareId, episode.linkId, state.duration)
        }.getOrNull()
        if (!ranges.isNullOrEmpty()) nativeHost.setSkipRanges(key, ranges)
    }

    var landscapeLocked by remember { mutableStateOf(false) }
    // Set by the rotation button: from then on the viewer decides.
    var rotationChosen by remember { mutableStateOf(false) }
    // A wide picture fills a phone only on its side, so it turns there by
    // itself, once per episode, until the viewer picks for themselves.
    LaunchedEffect(key, playingThis, state.videoWidth > state.videoHeight) {
        if (!playingThis || rotationChosen || landscapeLocked) return@LaunchedEffect
        if (state.videoHeight > 0.0 && state.videoWidth > state.videoHeight) {
            landscapeLocked = activity?.lockLandscape() ?: false
        }
    }
    var showControls by remember { mutableStateOf(true) }
    // TalkBack moves between controls by swiping, and a control that fades
    // four seconds after it is reached cannot be found again.
    val exploring = rememberTouchExploration()
    LaunchedEffect(exploring) { if (exploring) showControls = true }
    // A chooser open over the controls. They hold still under it: the
    // choosers live inside the controls, so hiding them closed whatever was
    // being picked from, four seconds after the controls came up.
    var picking by remember { mutableStateOf(false) }
    // A key pressed on a remote is the viewer using the controls, as a touch
    // is: counted, so the controls stay up while the D-pad moves through them
    // rather than fading under it four seconds after they came up.
    var keyPresses by remember { mutableIntStateOf(0) }
    LaunchedEffect(showControls, state.paused, exploring, picking, keyPresses) {
        if (showControls && !state.paused && !exploring && !picking) {
            delay(CONTROLS_SECONDS * 1_000)
            showControls = false
        }
    }
    // Which side was double-tapped, shown for a moment so the seek is seen
    // to have happened; the count makes a second tap on one side show again.
    var nudge by remember { mutableStateOf<Pair<Int, Int>?>(null) }
    LaunchedEffect(nudge) {
        if (nudge != null) {
            delay(NUDGE_MS)
            nudge = null
        }
    }
    val current by rememberUpdatedState(state)
    // Locked, the picture takes no touches but one: the button that unlocks
    // it, which a tap brings up for a moment. For a phone in a pocket, or in
    // a child's hands.
    var locked by remember { mutableStateOf(false) }
    var unlockShown by remember { mutableIntStateOf(0) }
    LaunchedEffect(unlockShown) {
        if (unlockShown > 0) {
            delay(UNLOCK_SHOWN_MS)
            unlockShown = 0
        }
    }
    BackHandler(enabled = locked && !minimized) { unlockShown++ }
    var swipe by remember { mutableStateOf<Swipe?>(null) }
    // Brightness set by a swipe is the player's, not the app's.
    DisposableEffect(activity) { onDispose { activity?.releaseBrightness() } }
    // Where a remote's keys land while the controls are down. Once they are
    // up, the D-pad moves between their buttons as it does anywhere else.
    val keys = remember { FocusRequester() }
    val television = isTelevision()
    val byKeys = keyDriven()
    // What OK should press, in the order it matters: the controls' own play
    // button once they are up, otherwise whichever card is asking something.
    // A card that comes up while the controls are down is otherwise one a
    // remote cannot reach — OK would only bring the controls up over it.
    val playFocus = remember { FocusRequester() }
    val promptFocus = remember { FocusRequester() }
    val unlockFocus = remember { FocusRequester() }
    val tailLeft = (state.duration - state.position).takeIf {
        chapters.creditsStart == null && state.duration > UP_NEXT_SECONDS * 6 && it <= UP_NEXT_SECONDS
    }
    val upNextVisible = autoplay && !stay && !stopsAfterThis && !state.paused && !state.ended && playingThis &&
        (tailLeft != null || chapters.creditsStart?.let { state.position >= it } == true)
    val ended = playingThis && state.endReason == EndReason.Eof &&
        (next == null || !autoplay || stay || stopsAfterThis)
    val skipOffer = offer?.takeIf { !autoSkip }
    // The phone remote drives this player while it is open; see
    // `remote.PhoneRemoteHost`. It reads the state when it polls, so it is
    // handed the latest rather than the one this effect started with.
    val remoteState by rememberUpdatedState(state)
    val remoteTracks by rememberUpdatedState(tracks)
    val remoteSkip = rememberUpdatedState(skipOffer)
    DisposableEffect(nativeHost, index, episodes.size) {
        val player = object : RemotePlayer {
            override fun remoteState(): RemoteStateRecord {
                val now = remoteState
                fun list(type: String) = remoteTracks.filter { it.type == type }.map {
                    RemoteTrackRecord(it.id, it.label.ifBlank { "Track ${it.id}" }, it.selected)
                }
                return NothingPlaying.copy(
                    title = title.displayName,
                    subtitle = episode.label,
                    paused = now.paused,
                    position = now.position,
                    duration = now.duration.takeIf { it > 0.0 },
                    audio = list("audio"),
                    subtitles = list("sub"),
                    hasNext = next != null,
                    hasPrevious = index > 0,
                    skip = remoteSkip.value?.label,
                )
            }
            override fun playPause() = nativeHost.setPaused(!remoteState.paused)
            override fun seekBy(seconds: Double) = nativeHost.seekBy(seconds)
            override fun seekTo(seconds: Double) = nativeHost.seek(seconds)
            override fun nextEpisode() = advance()
            override fun previousEpisode() = retreat()
            override fun skip() {
                remoteSkip.value?.let { nativeHost.seek(it.target) }
            }
            override fun selectAudio(id: Long) {
                remoteTracks.firstOrNull { it.type == "audio" && it.id == id }?.let(nativeHost::selectTrack)
            }
            override fun selectSubtitle(id: Long) {
                nativeHost.selectTrack(remoteTracks.firstOrNull { it.type == "sub" && it.id == id })
            }
        }
        PhoneRemoteTarget.player = player
        onDispose { if (PhoneRemoteTarget.player === player) PhoneRemoteTarget.player = null }
    }
    // Only one card holds the requester at a time, the first of these.
    val prompt = when {
        playbackError != null -> "error"
        ended -> "end"
        upNextVisible && next != null -> "up next"
        skipOffer != null -> "skip"
        else -> null
    }
    fun settleFocus() {
        // An error comes before the controls, which have nothing to control.
        if (prompt == "error" && byKeys && promptFocus.tryFocus()) return
        if (showControls && byKeys && playFocus.tryFocus()) return
        if (!showControls && byKeys && prompt != null && promptFocus.tryFocus()) return
        keys.tryFocus()
    }
    LaunchedEffect(playbackError) { if (playbackError != null && byKeys) showControls = false }
    LaunchedEffect(showControls, prompt, byKeys) { settleFocus() }
    LaunchedEffect(unlockShown) { if (unlockShown > 0 && byKeys) unlockFocus.tryFocus() }
    // Focus that went with a card — dismissed, counted down, skipped — would
    // otherwise go nowhere, and a remote's keys with it.
    var holdsFocus by remember { mutableStateOf(false) }
    LaunchedEffect(holdsFocus) { if (!holdsFocus) settleFocus() }
    // On a remote, Back first puts the controls away, as it does in every
    // other player there; the next Back leaves the video.
    BackHandler(enabled = showControls && byKeys && !locked && !minimized) { showControls = false }
    if (minimized) return

    Box(
        Modifier
            .fillMaxSize()
            .background(Color.Black)
            // A TV remote, a keyboard: left and right seek as a double tap
            // does, the middle button brings the controls up, and play/pause
            // and space do what they say.
            .onPreviewKeyEvent { event ->
                if (event.type == KeyEventType.KeyDown) keyPresses++
                false
            }
            .focusRequester(keys)
            .onFocusChanged { holdsFocus = it.hasFocus }
            .onKeyEvent { event ->
                if (event.type != KeyEventType.KeyDown) return@onKeyEvent false
                // Locked, the remote's keys only bring up the way out, as a
                // touch does. Volume and Back are the system's, locked or not.
                if (locked) {
                    if (event.key !in REMOTE_KEYS) return@onKeyEvent false
                    unlockShown++
                    return@onKeyEvent true
                }
                // Under an error, the remote has its two buttons and nothing
                // else: left and right go between them, Back leaves.
                if (playbackError != null && event.key in REMOTE_KEYS) {
                    return@onKeyEvent event.key != Key.DirectionLeft && event.key != Key.DirectionRight
                }
                // A held key repeats: every repeat jumps again from where mpv is,
                // to a keyframe, so holding scans without a fetch per press.
                when (event.key) {
                    Key.DirectionLeft, Key.DirectionRight -> {
                        if (showControls) return@onKeyEvent false
                        val seconds = if (event.key == Key.DirectionLeft) -DOUBLE_TAP_SECONDS else DOUBLE_TAP_SECONDS
                        host.seekBy(seconds.toDouble(), exact = event.nativeKeyEvent.repeatCount == 0)
                        nudge = seconds to (nudge?.second ?: 0) + 1
                        true
                    }
                    // A remote's own transport keys work whether the controls
                    // are up or not.
                    Key.MediaRewind, Key.MediaFastForward, Key.MediaSkipBackward, Key.MediaSkipForward -> {
                        val back = event.key == Key.MediaRewind || event.key == Key.MediaSkipBackward
                        val seconds = if (back) -DOUBLE_TAP_SECONDS else DOUBLE_TAP_SECONDS
                        host.seekBy(seconds.toDouble(), exact = event.nativeKeyEvent.repeatCount == 0)
                        nudge = seconds to (nudge?.second ?: 0) + 1
                        true
                    }
                    Key.MediaNext -> { if (next != null) advance(); true }
                    Key.MediaPrevious -> { if (index > 0) retreat(); true }
                    Key.MediaStop -> { onClose(); true }
                    Key.DirectionCenter, Key.Enter, Key.NumPadEnter, Key.DirectionUp, Key.DirectionDown -> {
                        if (showControls) return@onKeyEvent false
                        showControls = true
                        true
                    }
                    Key.MediaPlayPause, Key.Spacebar -> {
                        host.setPaused(!current.paused)
                        showControls = true
                        true
                    }
                    Key.MediaPlay -> { host.setPaused(false); true }
                    Key.MediaPause -> { host.setPaused(true); true }
                    else -> false
                }
            }
            .focusable()
            // Double-tap a side to seek ten seconds, as every phone video
            // player has taught; the middle plays or pauses. A single tap
            // waits out the double-tap timeout, which is the price of both.
            .playerSwipes(
                enabled = !locked,
                activity = activity,
                position = { current.position },
                duration = { current.duration },
                onSwipe = { swipe = it },
                onSeek = { target ->
                    haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    host.seek(target)
                },
            )
            .pointerInput(host, locked) {
                if (locked) {
                    detectTapGestures(onTap = { unlockShown++ })
                    return@pointerInput
                }
                detectTapGestures(
                    onTap = { showControls = !showControls },
                    onDoubleTap = { offset ->
                        val third = size.width / 3f
                        val seconds = when {
                            offset.x < third -> -DOUBLE_TAP_SECONDS
                            offset.x > size.width - third -> DOUBLE_TAP_SECONDS
                            else -> 0
                        }
                        // Felt as well as seen: the bubble is under the thumb
                        // that asked for it.
                        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        if (seconds == 0) {
                            host.setPaused(!current.paused)
                        } else {
                            host.seekBy(seconds.toDouble())
                            nudge = seconds to (nudge?.second ?: 0) + 1
                        }
                    },
                )
            }
            .semantics {
                onClick(label = if (showControls) "Hide controls" else "Show controls") {
                    showControls = !showControls
                    true
                }
            },
    ) {
        // Direct output scales the picture to the Surface, so the Surface
        // takes the picture's shape; through OpenGL, mpv letterboxes it.
        // mpv draws no subtitles on the direct path; the line it reads out is
        // drawn here instead, in the viewer's style as far as text can take it.
        val subtitleStyle by produceState<SubtitleStyleRecord?>(null) {
            value = withContext(Dispatchers.IO) { runCatching { NativeRuntime.engine().subtitleStyle() }.getOrNull() }
        }
        val directAspect = (state.videoWidth / state.videoHeight).toFloat()
            .takeIf { state.direct && state.videoWidth > 0.0 && state.videoHeight > 0.0 }
        AndroidView(
            modifier = if (directAspect != null) {
                Modifier.align(Alignment.Center).aspectRatio(directAspect)
            } else {
                Modifier.fillMaxSize()
            },
            factory = { viewContext ->
                SurfaceView(viewContext).apply {
                    holder.addCallback(object : SurfaceHolder.Callback {
                        override fun surfaceCreated(holder: SurfaceHolder) {
                            videoSurface = holder.surface
                            host.attachSurface(holder.surface)
                        }
                        // Same surface, new size: the renderer reads the size
                        // every frame, so only a paused picture needs drawing.
                        override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) =
                            host.redrawSurface()
                        override fun surfaceDestroyed(holder: SurfaceHolder) {
                            videoSurface = null
                            host.detachSurface()
                        }
                    })
                }
            },
        )

        // Styled (ASS) subtitles on direct output: the core renders them with
        // libass into this transparent Surface, laid over the picture at its
        // size. Plain subtitles still arrive as the line drawn below, which
        // is empty while the overlay draws.
        if (directAspect != null) {
            AndroidView(
                modifier = Modifier.align(Alignment.Center).aspectRatio(directAspect),
                factory = { viewContext ->
                    SurfaceView(viewContext).apply {
                        setZOrderMediaOverlay(true)
                        holder.setFormat(PixelFormat.TRANSLUCENT)
                        holder.addCallback(object : SurfaceHolder.Callback {
                            override fun surfaceCreated(holder: SurfaceHolder) =
                                host.attachSubtitleSurface(holder.surface)
                            // Handed over again, so a resized overlay is drawn
                            // at its new size even while nothing changes.
                            override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) =
                                host.attachSubtitleSurface(holder.surface)
                            override fun surfaceDestroyed(holder: SurfaceHolder) =
                                host.attachSubtitleSurface(null)
                        })
                    }
                },
            )
        }

        if (state.direct && state.subtitleText.isNotBlank()) {
            DirectSubtitle(state.subtitleText, subtitleStyle, Modifier.align(Alignment.BottomCenter))
        }

        AnimatedVisibility(
            visible = showControls && !locked,
            modifier = Modifier.align(Alignment.TopStart),
            enter = fadeIn(),
            exit = fadeOut(),
        ) {
            // A gradient rather than a band: dark where the text is, and gone
            // by the time it reaches the picture, so the top of the frame is
            // dimmed rather than cut off by a grey bar.
            Row(
                Modifier
                    .fillMaxWidth()
                    .background(Brush.verticalGradient(listOf(Scrim.copy(alpha = 0.75f), Color.Transparent)))
                    .windowInsetsPadding(WindowInsets.safeDrawing)
                    .padding(start = 8.dp, end = 8.dp, top = 4.dp, bottom = 28.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = onMinimize) {
                    Icon(
                        Icons.AutoMirrored.Filled.ArrowBack,
                        contentDescription = "Leave the video",
                        tint = Color.White,
                    )
                }
                // The episode leads and the show follows it: which episode is
                // the thing a viewer who has just woken the controls is
                // checking, and the show is what they already know.
                Column(Modifier.weight(1f)) {
                    Text(
                        episode.label,
                        color = Color.White,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.titleMedium,
                    )
                    // The episode's name, never its file name: a release
                    // group's tag is no caption, and it is what a screenshot
                    // of the player would carry away.
                    Text(
                        listOfNotNull(title.displayName, episode.shownName())
                            .joinToString("  •  "),
                        color = Color.White.copy(alpha = 0.7f),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.bodySmall,
                    )
                    // On a TV, which decoder the file got. Boxes differ in
                    // what their decoders handle, and this is what a report
                    // of green or stuttering video needs; there is no logcat
                    // to read on a TV.
                    if (isTelevision()) {
                        val decoder by produceState<String?>(null, nativeHost) {
                            while (true) {
                                value = nativeHost.decoder()
                                delay(DECODER_READ_MS)
                            }
                        }
                        decoder?.let {
                            Text(
                                it,
                                color = Color.White.copy(alpha = 0.5f),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                style = MaterialTheme.typography.labelSmall,
                            )
                        }
                    }
                }
                // Two ways out, because they mean different things: back leaves
                // the video and keeps the episode playing, this ends it.
                IconButton(onClick = onClose) {
                    Icon(Icons.Default.Close, contentDescription = "Stop playback", tint = Color.White)
                }
                remaining(state)?.let {
                    Text(
                        it,
                        color = Color.White.copy(alpha = 0.7f),
                        style = MaterialTheme.typography.labelMedium,
                        modifier = Modifier.padding(start = 12.dp, end = 4.dp),
                    )
                }
            }
        }

        AnimatedVisibility(
            visible = showControls && !locked,
            modifier = Modifier.align(Alignment.BottomCenter),
            enter = fadeIn(),
            exit = fadeOut(),
        ) {
            PlayerControls(
                titleKey = titleKey,
                host = nativeHost,
                state = state,
                chapters = chapters.entries,
                tracks = tracks,
                hasPrevious = index > 0,
                hasNext = next != null,
                onPrevious = { retreat() },
                onNext = { advance() },
                episodes = episodes,
                playing = index,
                onEpisode = { jumpTo(it) },
                playFocus = playFocus,
                // A television does not turn, and nobody pockets one.
                onRotate = if (television) null else {
                    {
                        rotationChosen = true
                        landscapeLocked = activity?.toggleLandscape() ?: false
                    }
                },
                landscapeLocked = landscapeLocked,
                media = key,
                sleep = sleep,
                onPicking = { picking = it },
                onLock = if (television) null else {
                    {
                        locked = true
                        showControls = false
                        unlockShown++
                    }
                },
            )
        }

        swipe?.let { SwipeBubble(it, ::formatTime, Modifier.align(Alignment.Center)) }

        AnimatedVisibility(
            visible = locked && unlockShown > 0,
            modifier = Modifier.align(Alignment.Center),
            enter = fadeIn(),
            exit = fadeOut(),
        ) {
            TonalButton(
                onClick = {
                    locked = false
                    unlockShown = 0
                    showControls = true
                },
                modifier = Modifier.focusRequester(unlockFocus),
            ) {
                Icon(Icons.Default.LockOpen, contentDescription = null)
                Text("Unlock", modifier = Modifier.padding(start = 8.dp))
            }
        }

        // Drawn whether or not the rest of the controls are up: an opening lasts
        // ninety seconds, and a button you have to wake with a tap is one nobody
        // reaches in time.
        skipOffer?.let { skip ->
            TonalButton(
                onClick = { nativeHost.seek(skip.target) },
                modifier = Modifier
                    .then(if (prompt == "skip") Modifier.focusRequester(promptFocus) else Modifier)
                    .align(Alignment.BottomEnd)
                    .windowInsetsPadding(WindowInsets.safeDrawing)
                    .padding(end = 16.dp, bottom = if (showControls) 160.dp else 24.dp),
            ) { Text(skip.label) }
        }

        nudge?.let { (seconds, _) ->
            Box(
                Modifier
                    .align(if (seconds < 0) Alignment.CenterStart else Alignment.CenterEnd)
                    .padding(horizontal = 48.dp)
                    .size(72.dp)
                    .clip(CircleShape)
                    .background(MaterialTheme.colorScheme.scrim.copy(alpha = 0.5f)),
                contentAlignment = Alignment.Center,
            ) {
                Text(if (seconds < 0) "−${-seconds} s" else "+$seconds s", color = Color.White)
            }
        }

        // A file with no chapters has no credits to count over, so the card
        // takes its last seconds instead: without it the next episode cut in
        // with no warning and no way to stay. Counted on the file's own clock,
        // so it reaches zero at the end of file, which is what advances.
        UpNextCard(
            next = next,
            visible = upNextVisible,
            focus = promptFocus.takeIf { prompt == "up next" },
            secondsLeft = tailLeft?.let { ceil(it).toInt() },
            onPlayNow = { advance() },
            onStay = { stay = true },
            modifier = Modifier
                .align(Alignment.BottomEnd)
                .windowInsetsPadding(WindowInsets.safeDrawing)
                .padding(end = 16.dp, bottom = if (showControls) 160.dp else 24.dp),
        )

        // Played to the end with nothing starting after it: the last episode,
        // autoplay off, or the viewer stayed. A black screen said none of that.
        if (ended) {
            EndCard(
                finished = episode.label,
                show = title.displayName,
                next = next,
                onPlayNext = { advance() },
                // mpv unloads a file at its end, so this opens it again.
                onReplay = { retryFrom = 0.0; attempt++ },
                onClose = onClose,
                focus = promptFocus.takeIf { prompt == "end" },
                modifier = Modifier.align(Alignment.Center),
            )
        }

        // Only while nothing else explains the still picture: an error is the
        // more useful thing to say, and a spinner over it reads as "still
        // trying".
        if ((opening || state.stalled) && playbackError == null) {
            Column(
                Modifier
                    .align(Alignment.Center)
                    .background(MaterialTheme.colorScheme.surfaceContainerHighest, MaterialTheme.shapes.small)
                    .padding(20.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                CircularProgressIndicator(
                    color = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(36.dp),
                )
                if (opening || state.buffering || state.reconnecting) {
                    Text(
                        when {
                            opening -> "Opening ${episode.label}…"
                            state.reconnecting -> "Connection lost. Trying again…"
                            slow -> "Still loading. The connection is slow."
                            state.cachePercent > 0.0 -> "Buffering… ${state.cachePercent.roundToInt()}%"
                            else -> "Buffering…"
                        },
                        color = MaterialTheme.colorScheme.onSurface,
                        style = MaterialTheme.typography.labelMedium,
                        modifier = Modifier.padding(top = 12.dp),
                    )
                }
            }
        }

        GoneNotice(gone, Modifier.align(Alignment.TopCenter))

        playbackError?.let { message ->
            Column(
                Modifier
                    .align(Alignment.Center)
                    .background(MaterialTheme.colorScheme.errorContainer, MaterialTheme.shapes.small)
                    .padding(16.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(message, color = MaterialTheme.colorScheme.onErrorContainer)
                // Nothing plays behind this, so there is nothing to dismiss it
                // for: again, or out.
                Row {
                    QuietButton(onClick = onClose) {
                        Text("Close", color = MaterialTheme.colorScheme.onErrorContainer)
                    }
                    QuietButton(
                        modifier = if (prompt == "error") Modifier.focusRequester(promptFocus) else Modifier,
                        onClick = {
                            retryFrom = state.position.takeIf { state.media == key && it > 0.0 } ?: retryFrom
                            playbackError = null
                            nativeHost.clearProblem()
                            attempt++
                        },
                    ) {
                        Text("Retry", color = MaterialTheme.colorScheme.onErrorContainer)
                    }
                }
            }
        }
    }
}

/**
 * Says that the playing episode is no longer in the library, for a few
 * seconds after it left. It keeps playing, but with no neighbours: without
 * this, the missing next and previous look like a broken player.
 */
@Composable
private fun GoneNotice(gone: Boolean, modifier: Modifier = Modifier) {
    var showing by remember { mutableStateOf(false) }
    LaunchedEffect(gone) {
        showing = gone
        if (gone) {
            delay(GONE_NOTICE_MS)
            showing = false
        }
    }
    AnimatedVisibility(showing, modifier = modifier.padding(top = 24.dp), enter = fadeIn(), exit = fadeOut()) {
        Text(
            "No longer in the library. It plays on its own.",
            color = MaterialTheme.colorScheme.onSurface,
            style = MaterialTheme.typography.labelLarge,
            modifier = Modifier
                .background(MaterialTheme.colorScheme.surface.copy(alpha = 0.85f), MaterialTheme.shapes.small)
                .padding(horizontal = 16.dp, vertical = 8.dp),
        )
    }
}

private const val GONE_NOTICE_MS = 5_000L

/** How long a stall lasts before the player says that it is the connection. */
private const val STALL_LIMIT_MS = 20_000L

/**
 * One subtitle line over a picture mpv sends straight to the display, which
 * leaves mpv no layer of its own to draw text on. Size, colour, weight, box
 * and height follow [style]; an outline is drawn as a soft shadow.
 */
@Composable
private fun DirectSubtitle(text: String, style: SubtitleStyleRecord?, modifier: Modifier = Modifier) {
    val scale = (style?.scale ?: 1.0).toFloat()
    val colour = style?.colour?.let(::rgbaColor) ?: Color.White
    val boxed = style?.boxed ?: false
    val box = style?.boxColour?.let(::rgbaColor) ?: Color.Black.copy(alpha = 0.7f)
    val fromBottom = (100.0 - (style?.position ?: 100.0)).coerceIn(0.0, 100.0) / 100.0
    val height = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.height.toDp() }
    val base = MaterialTheme.typography.headlineSmall
    Text(
        text = text,
        modifier = modifier
            .padding(start = 48.dp, end = 48.dp, bottom = 32.dp + height * fromBottom.toFloat())
            .then(if (boxed) Modifier.background(box, RoundedCornerShape(4.dp)) else Modifier)
            .padding(horizontal = 10.dp, vertical = 4.dp),
        color = colour,
        style = base.copy(
            fontSize = base.fontSize * scale,
            lineHeight = base.lineHeight * scale,
            fontWeight = if (style?.bold == true) FontWeight.Bold else base.fontWeight,
            fontStyle = if (style?.italic == true) FontStyle.Italic else FontStyle.Normal,
            shadow = if (boxed) null else Shadow(Color.Black, Offset.Zero, blurRadius = 6f),
        ),
        textAlign = TextAlign.Center,
    )
}

/** `0xRRGGBBAA`, as the bridge packs a colour, as Compose's. */
private fun rgbaColor(rgba: UInt): Color = Color(
    red = ((rgba shr 24) and 0xFFu).toInt(),
    green = ((rgba shr 16) and 0xFFu).toInt(),
    blue = ((rgba shr 8) and 0xFFu).toInt(),
    alpha = (rgba and 0xFFu).toInt(),
)

private data class Startup(
    val nativeHandle: ULong,
    val size: ULong,
    val orderedParts: List<ULong>,
    val startPosition: Double,
    val audioLanguage: String?,
    val subtitleLanguage: String?,
    val subtitles: Boolean,
    val volume: Double,
    val muted: Boolean,
    val speed: Double,
    val subtitleOptions: List<MpvOptionRecord>,
)

/**
 * Immersive for as long as this screen is up, and only that long.
 *
 * Hiding the bars is not enough on its own: without `setDecorFitsSystemWindows`
 * and a cutout mode the picture stops at the notch and at the gesture bar, which
 * is the "not really fullscreen" everyone notices.
 */
/** A refresh-rate hint for this surface, or none for a zero [fps]. */
private fun Surface.hintFrameRate(fps: Double) {
    if (!isValid) return
    // A surface released between the check and the call throws; the hint is
    // only a hint.
    runCatching {
        if (fps > 0.0) {
            setFrameRate(fps.toFloat(), Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE)
        } else {
            setFrameRate(0f, Surface.FRAME_RATE_COMPATIBILITY_DEFAULT)
        }
    }
}

@Composable
private fun ImmersiveWindow(activity: Activity?) {
    DisposableEffect(activity) {
        val window = activity?.window
        if (window == null) return@DisposableEffect onDispose {}
        val controller = WindowInsetsControllerCompat(window, window.decorView)
        val previousCutout = window.attributes.layoutInDisplayCutoutMode
        WindowCompat.setDecorFitsSystemWindows(window, false)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        window.attributes = window.attributes.also {
            it.layoutInDisplayCutoutMode =
                WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
        }
        controller.hide(WindowInsetsCompat.Type.systemBars())
        controller.systemBarsBehavior =
            WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        onDispose {
            controller.show(WindowInsetsCompat.Type.systemBars())
            window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            window.attributes = window.attributes.also { it.layoutInDisplayCutoutMode = previousCutout }
            activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        }
    }
}

/** Lock to landscape. Reports whether it is. */
private fun Activity.lockLandscape(): Boolean {
    requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
    return true
}

/** Whether TalkBack, or anything else that explores by touch, is on. */
@Composable
internal fun rememberTouchExploration(): Boolean {
    val context = LocalContext.current
    val manager = remember(context) { context.getSystemService(AccessibilityManager::class.java) }
    var exploring by remember { mutableStateOf(manager?.isTouchExplorationEnabled == true) }
    DisposableEffect(manager) {
        val listener = AccessibilityManager.TouchExplorationStateChangeListener { exploring = it }
        manager?.addTouchExplorationStateChangeListener(listener)
        onDispose { manager?.removeTouchExplorationStateChangeListener(listener) }
    }
    return exploring
}

/** Lock to landscape, or hand rotation back to the sensor. Reports which. */
private fun Activity.toggleLandscape(): Boolean {
    val lock = requestedOrientation != ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
    requestedOrientation = if (lock) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
    else ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    return lock
}

/**
 * Everything the transport offers, in two rows.
 *
 * A phone in landscape has one thumb's worth of room, so the second row is
 * icons: the transport cluster on the left, where a thumb already is, and the
 * pickers on the right. Only the seek bar gets a full row of its own.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun PlayerControls(
    titleKey: String,
    host: NativeMpvHost,
    state: MpvPlaybackState,
    chapters: List<ChapterEntry>,
    tracks: List<MpvTrack>,
    hasPrevious: Boolean,
    hasNext: Boolean,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    episodes: List<EpisodeRecord>,
    playing: Int,
    onEpisode: (Int) -> Unit,
    playFocus: FocusRequester,
    /** Nothing where the screen does not turn: a television. */
    onRotate: (() -> Unit)?,
    landscapeLocked: Boolean,
    media: String,
    sleep: SleepTimer?,
    onPicking: (Boolean) -> Unit,
    /** Nothing where there is no touch to lock out. */
    onLock: (() -> Unit)?,
) {
    val scope = rememberCoroutineScope()
    var showSleep by remember { mutableStateOf(false) }
    var choosing by remember { mutableStateOf<String?>(null) }
    var showEpisodes by remember { mutableStateOf(false) }
    var showChapters by remember { mutableStateOf(false) }
    var showSpeeds by remember { mutableStateOf(false) }
    var more by remember { mutableStateOf(false) }
    val picking = more || showSleep || choosing != null || showEpisodes || showChapters || showSpeeds
    LaunchedEffect(picking) { onPicking(picking) }
    DisposableEffect(Unit) { onDispose { onPicking(false) } }
    // What the store says, so the dialog opens on the rate that is playing.
    var speed by remember { mutableStateOf(1.0) }
    LaunchedEffect(Unit) {
        runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().playbackPrefs() } }
            .onSuccess { speed = it.speed }
    }
    val duration = state.duration.toFloat().coerceAtLeast(1f)
    val density = LocalDensity.current
    val width = with(density) { LocalWindowInfo.current.containerSize.width.toDp() }
    // Never on a television: the TV's own volume is the one a viewer there
    // reaches for.
    val television = isTelevision()
    val focusManager = LocalFocusManager.current
    val roomForVolume = width >= VOLUME_SLIDER_MIN_WIDTH && !television
    // A phone in portrait has room for the transport and two more buttons at
    // a thumb's size. The rest go behind "More" there rather than off the edge.
    val roomForAll = width >= INLINE_CONTROLS_MIN_WIDTH
    val toggleMute = {
        host.setMuted(!state.muted)
        scope.launch(Dispatchers.IO) { rememberVolume(muted = !state.muted) }
        Unit
    }

    Column(
        Modifier
            .fillMaxWidth()
            .background(Brush.verticalGradient(listOf(Color.Transparent, Scrim.copy(alpha = 0.85f))))
            .windowInsetsPadding(WindowInsets.safeDrawing)
            .padding(start = 12.dp, end = 12.dp, top = 32.dp, bottom = 4.dp),
    ) {
        // Where the thumb is while a finger is on it. A seek per touch-move
        // aborts every outstanding prefetch, so a one-second drag used to issue
        // dozens of seeks and throw away every in-flight block — and the thumb
        // snapped backwards under the finger, because it was drawn from a
        // position that only updates four times a second.
        var scrubbing by remember { mutableStateOf<Float?>(null) }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                formatTime(scrubbing?.toDouble() ?: state.position),
                color = Color.White,
                style = MaterialTheme.typography.labelMedium,
            )
            Box(Modifier.weight(1f)) {
                Slider(
                    modifier = if (television) {
                        Modifier
                            .focusHighlight(RoundedCornerShape(50))
                            .remoteSeekKeys(focusManager) { seconds, exact -> host.seekBy(seconds, exact) }
                    } else {
                        Modifier
                    },
                    value = scrubbing ?: state.position.toFloat().coerceIn(0f, duration),
                    onValueChange = { scrubbing = it },
                    onValueChangeFinished = {
                        scrubbing?.let { host.seek(it.toDouble()) }
                        scrubbing = null
                    },
                    valueRange = 0f..duration,
                    track = {
                        AccentTrack(
                            it,
                            buffered = if (state.duration > 0) (state.cachedUntil / state.duration).toFloat() else 0f,
                        )
                    },
                )
                ChapterMarks(chapters, state.duration, Modifier.matchParentSize())
            }
            Text(formatTime(state.duration), color = Color.White, style = MaterialTheme.typography.labelMedium)
        }
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                CompactIcon(Icons.Default.SkipPrevious, "Previous episode", enabled = hasPrevious, onClick = onPrevious)
                CompactIcon(Icons.Default.Replay10, "Back ten seconds") { host.seekBy(-10.0) }
                IconButton(
                    onClick = { host.setPaused(!state.paused) },
                    modifier = Modifier.focusHighlight(CircleShape).focusRequester(playFocus),
                ) {
                    Icon(
                        if (state.paused) Icons.Default.PlayArrow else Icons.Default.Pause,
                        contentDescription = if (state.paused) "Play" else "Pause",
                        tint = Color.White,
                        modifier = Modifier.size(32.dp),
                    )
                }
                CompactIcon(Icons.Default.Forward30, "Forward thirty seconds") { host.seekBy(30.0) }
                CompactIcon(Icons.Default.SkipNext, "Next episode", enabled = hasNext, onClick = onNext)
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (!roomForAll) {
                    CompactIcon(Icons.Default.Subtitles, "Subtitles") { choosing = "sub" }
                    Box {
                        CompactIcon(Icons.Default.MoreVert, "More") { more = true }
                        DropdownMenu(expanded = more, onDismissRequest = { more = false }) {
                            val entries = buildList {
                                if (episodes.size > 1) add(Triple(Icons.Default.VideoLibrary, "Episodes") { showEpisodes = true })
                                if (chapters.size > 1) add(Triple(Icons.AutoMirrored.Filled.Toc, "Chapters") { showChapters = true })
                                add(Triple(Icons.Default.Speed, "Playback speed") { showSpeeds = true })
                                add(Triple(Icons.Default.Audiotrack, "Audio track") { choosing = "audio" })
                                if (!television) {
                                    add(
                                        Triple(
                                            if (state.muted) Icons.AutoMirrored.Filled.VolumeUp else Icons.AutoMirrored.Filled.VolumeOff,
                                            if (state.muted) "Unmute" else "Mute",
                                            toggleMute,
                                        ),
                                    )
                                }
                                if (onRotate != null) {
                                    add(
                                        Triple(
                                            if (landscapeLocked) Icons.Default.FullscreenExit else Icons.Default.Fullscreen,
                                            if (landscapeLocked) "Unlock rotation" else "Lock to landscape",
                                            onRotate,
                                        ),
                                    )
                                }
                                add(Triple(Icons.Default.Bedtime, sleepLabel(sleep)) { showSleep = true })
                                if (onLock != null) add(Triple(Icons.Default.Lock, "Lock touch", onLock))
                            }
                            entries.forEach { (icon, label, action) ->
                                DropdownMenuItem(
                                    text = { Text(label) },
                                    leadingIcon = { Icon(icon, contentDescription = null) },
                                    onClick = { more = false; action() },
                                )
                            }
                        }
                    }
                } else {
                    if (episodes.size > 1) {
                        CompactIcon(Icons.Default.VideoLibrary, "Episodes") { showEpisodes = true }
                    }
                    if (chapters.size > 1) {
                        CompactIcon(Icons.AutoMirrored.Filled.Toc, "Chapters") { showChapters = true }
                    }
                    CompactIcon(Icons.Default.Speed, "Playback speed") { showSpeeds = true }
                    CompactIcon(Icons.Default.Audiotrack, "Audio track") { choosing = "audio" }
                    CompactIcon(Icons.Default.Subtitles, "Subtitles") { choosing = "sub" }
                    // Not on a television: its remote has a mute key of its own.
                    if (!television) {
                        CompactIcon(
                            if (state.muted) Icons.AutoMirrored.Filled.VolumeOff else Icons.AutoMirrored.Filled.VolumeUp,
                            if (state.muted) "Unmute" else "Mute",
                            onClick = toggleMute,
                        )
                    }
                    // The app's own volume, which is not the device's: a file
                    // mastered quiet is turned up here and stays up for the next
                    // one. Only where there is room for it — a phone in portrait
                    // has the system volume keys and no width to spare.
                    if (roomForVolume) {
                        var dragging by remember { mutableStateOf<Float?>(null) }
                        Slider(
                            value = dragging ?: state.volume.toFloat().coerceIn(0f, MAX_VOLUME),
                            onValueChange = { dragging = it; host.setVolume(it.toDouble()) },
                            onValueChangeFinished = {
                                val chosen = dragging?.toDouble()
                                dragging = null
                                chosen?.let { scope.launch(Dispatchers.IO) { rememberVolume(volume = it) } }
                            },
                            valueRange = 0f..MAX_VOLUME,
                            modifier = Modifier.width(96.dp),
                        )
                    }
                    if (onRotate != null) {
                        CompactIcon(
                            if (landscapeLocked) Icons.Default.FullscreenExit else Icons.Default.Fullscreen,
                            if (landscapeLocked) "Unlock rotation" else "Lock to landscape",
                            onClick = onRotate,
                        )
                    }
                    CompactIcon(Icons.Default.Bedtime, sleepLabel(sleep)) { showSleep = true }
                    if (onLock != null) CompactIcon(Icons.Default.Lock, "Lock touch", onClick = onLock)
                }
            }
        }
    }

    if (showSleep) {
        SleepChooser(
            current = sleep,
            onDismiss = { showSleep = false },
            onSelect = { minutes ->
                showSleep = false
                host.setSleepTimer(
                    when (minutes) {
                        null -> null
                        0 -> SleepTimer.EndOf(media)
                        else -> SleepTimer.At(SystemClock.elapsedRealtime() + minutes * 60_000L)
                    },
                )
            },
        )
    }
    if (showSpeeds) {
        SpeedChooser(
            current = speed,
            onDismiss = { showSpeeds = false },
            onSelect = { chosen ->
                speed = chosen
                host.setSpeed(chosen)
                showSpeeds = false
                scope.launch(Dispatchers.IO) { rememberSpeed(chosen) }
            },
        )
    }
    if (showEpisodes) {
        EpisodeChooser(
            episodes = episodes,
            playing = playing,
            onDismiss = { showEpisodes = false },
            onSelect = { showEpisodes = false; onEpisode(it) },
        )
    }
    if (showChapters) {
        ChapterChooser(
            chapters = chapters,
            position = state.position,
            onDismiss = { showChapters = false },
            onSelect = { host.seek(it.start); showChapters = false },
        )
    }
    choosing?.let { type ->
        TrackChooser(
            type = type,
            tracks = tracks.filter { it.type == type },
            onDismiss = { choosing = null },
            onSelect = { selected ->
                host.selectTrack(selected)
                choosing = null
                scope.launch(Dispatchers.IO) {
                    val engine = NativeRuntime.engine()
                    // No per-title choice yet: start from what plays everywhere
                    // else, so choosing an audio track does not silently drop
                    // the subtitle preference this episode started with.
                    val global = engine.playbackPrefs()
                    val old = engine.titleTrackPreferences(titleKey) ?: TrackPreferencesRecord(
                        audioLanguage = global.audioLanguage,
                        subtitleLanguage = global.subtitleLanguage,
                        subtitles = global.subtitles,
                    )
                    engine.setTitleTrackPreferences(
                        titleKey,
                        if (type == "audio") {
                            old.copy(audioLanguage = selected?.language?.takeIf(String::isNotBlank))
                        } else {
                            // Turning subtitles off keeps the language it was
                            // off *from*, so turning them back on does not have
                            // to be told the language again — as on desktop.
                            old.copy(
                                subtitleLanguage = selected?.language?.takeIf(String::isNotBlank)
                                    ?: old.subtitleLanguage,
                                subtitles = selected != null,
                            )
                        },
                    )
                }
            },
        )
    }
}

/**
 * Persist a volume or a mute, leaving whichever was not given as it was.
 *
 * Written when the thumb is released rather than while it moves: a drag emits
 * dozens of values a second and every one of them would be a file rewrite. A
 * failure is dropped — the volume is already applied, and the cost of not
 * storing it is that the next launch starts where the last one was stored.
 */
private suspend fun rememberVolume(volume: Double? = null, muted: Boolean? = null) {
    runCatching {
        val engine = NativeRuntime.engine()
        val prefs = engine.playbackPrefs()
        engine.setPlaybackPrefs(prefs.copy(volume = volume ?: prefs.volume, muted = muted ?: prefs.muted))
    }
}

/** Persist a playback rate, so the next episode starts at it. */
private suspend fun rememberSpeed(speed: Double) {
    runCatching {
        val engine = NativeRuntime.engine()
        engine.setPlaybackPrefs(engine.playbackPrefs().copy(speed = speed))
    }
}

/**
 * The rates worth offering.
 *
 * A short list rather than a slider: the useful rates are a handful of ratios,
 * and a slider on a phone lands on 1.07 as often as on 1.0.
 */
private val SPEEDS = listOf(0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0)

@Composable
private fun SpeedChooser(current: Double, onDismiss: () -> Unit, onSelect: (Double) -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Playback speed") },
        text = {
            Column(Modifier.fillMaxWidth()) {
                SPEEDS.forEach { rate ->
                    EdgedButton(
                        onClick = { onSelect(rate) },
                        modifier = Modifier.fillMaxWidth().padding(vertical = 2.dp),
                    ) {
                        ChoiceText(
                            if (rate == 1.0) "Normal" else "${rate}×",
                            chosen = kotlin.math.abs(rate - current) < 0.001,
                        )
                    }
                }
            }
        },
        confirmButton = { AccentButton(onClick = onDismiss) { Text("Close") } },
    )
}

/** What the sleep timer button says: whether one is running, and how long it has. */
private fun sleepLabel(sleep: SleepTimer?): String = when (sleep) {
    null -> "Sleep timer"
    is SleepTimer.EndOf -> "Sleep timer: end of episode"
    is SleepTimer.At -> {
        val left = ((sleep.at - SystemClock.elapsedRealtime()) / 60_000L + 1).coerceAtLeast(1)
        "Sleep timer: $left min"
    }
}

/**
 * Off, the end of this episode, or a number of minutes. [onSelect] gets
 * `null` for off, `0` for the end of the episode, and the minutes otherwise.
 */
@Composable
private fun SleepChooser(current: SleepTimer?, onDismiss: () -> Unit, onSelect: (Int?) -> Unit) {
    val choices = listOf<Pair<Int?, String>>(
        null to "Off",
        0 to "End of this episode",
        30 to "30 minutes",
        60 to "60 minutes",
    )
    val chosen: Int? = when (current) {
        null -> null
        is SleepTimer.EndOf -> 0
        is SleepTimer.At -> -1
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Sleep timer") },
        text = {
            Column(Modifier.fillMaxWidth()) {
                if (current is SleepTimer.At) {
                    Text(
                        sleepLabel(current).removePrefix("Sleep timer: ") + " left",
                        style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.padding(bottom = 8.dp),
                    )
                }
                choices.forEach { (minutes, label) ->
                    EdgedButton(
                        onClick = { onSelect(minutes) },
                        modifier = Modifier.fillMaxWidth().padding(vertical = 2.dp),
                    ) {
                        ChoiceText(label, chosen = minutes == chosen)
                    }
                }
            }
        },
        confirmButton = { AccentButton(onClick = onDismiss) { Text("Close") } },
    )
}

/** Where each chapter begins, ticked onto the seek bar. */
@Composable
private fun ChapterMarks(chapters: List<ChapterEntry>, duration: Double, modifier: Modifier) {
    if (chapters.size < 2 || duration <= 0.0) return
    Canvas(modifier.padding(horizontal = 10.dp)) {
        val width = 2.dp.toPx()
        val height = 8.dp.toPx()
        chapters.drop(1).forEach { chapter ->
            val fraction = (chapter.start / duration).coerceIn(0.0, 1.0).toFloat()
            drawRect(
                color = Color.White.copy(alpha = 0.75f),
                topLeft = Offset(fraction * size.width - width / 2, (size.height - height) / 2),
                size = Size(width, height),
            )
        }
    }
}

@Composable
private fun ChapterChooser(
    chapters: List<ChapterEntry>,
    position: Double,
    onDismiss: () -> Unit,
    onSelect: (ChapterEntry) -> Unit,
) {
    val current = chapters.indexOfLast { position + 0.001 >= it.start }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Chapters") },
        text = {
            LazyColumn(Modifier.fillMaxWidth().heightIn(max = 420.dp)) {
                items(chapters, key = ChapterEntry::index) { chapter ->
                    EdgedButton(
                        onClick = { onSelect(chapter) },
                        modifier = Modifier.fillMaxWidth().padding(vertical = 2.dp),
                    ) {
                        ChoiceText(
                            "${formatTime(chapter.start)}  ${chapter.label}",
                            chosen = chapters.getOrNull(current) === chapter,
                        )
                    }
                }
            }
        },
        confirmButton = { AccentButton(onClick = onDismiss) { Text("Close") } },
    )
}

/**
 * The title's episodes, from the player: a sheet rather than a dialog, opened
 * scrolled to the one playing so the next few are in view without a search.
 * Each row has its still, its name, and whether it is playing, watched or
 * part way.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun EpisodeChooser(
    episodes: List<EpisodeRecord>,
    playing: Int,
    onDismiss: () -> Unit,
    onSelect: (Int) -> Unit,
) {
    val list = rememberLazyListState(initialFirstVisibleItemIndex = (playing - 1).coerceAtLeast(0))
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Text(
            "Episodes",
            style = MaterialTheme.typography.titleMedium,
            modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
        )
        LazyColumn(state = list, contentPadding = PaddingValues(bottom = 24.dp)) {
            itemsIndexed(episodes, key = { _, it -> it.linkId }) { position, episode ->
                val current = position == playing
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clickable { onSelect(position) }
                        .background(
                            if (current) MaterialTheme.colorScheme.secondaryContainer else Color.Transparent,
                        )
                        .padding(horizontal = 16.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(Modifier.width(112.dp).aspectRatio(16f / 9f).clip(MaterialTheme.shapes.small)) {
                        RemoteArtwork(
                            episode.stillUrl,
                            episode.label,
                            Modifier.fillMaxSize(),
                            fallback = episode.thumbnailSource,
                            labelled = false,
                        )
                        episode.progress?.takeIf { !episode.watched && !current }?.let { progress ->
                            AccentProgress(
                                progress = { progress.toFloat().coerceIn(0f, 1f) },
                                modifier = Modifier.fillMaxWidth().align(Alignment.BottomCenter),
                            )
                        }
                    }
                    Column(Modifier.weight(1f).padding(start = 12.dp)) {
                        Text(
                            episode.providerName ?: episode.label,
                            style = MaterialTheme.typography.titleSmall,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            when {
                                current -> "Playing"
                                episode.watched -> "${episode.label} · Watched"
                                episode.resumeAt != null -> "${episode.label} · Part way"
                                else -> episode.label
                            },
                            style = MaterialTheme.typography.bodySmall,
                            color = if (current) {
                                MaterialTheme.colorScheme.primary
                            } else {
                                MaterialTheme.colorScheme.onSurfaceVariant
                            },
                        )
                    }
                }
            }
        }
    }
}

/**
 * The countdown into the next episode, shown once the credits run starts.
 *
 * "Watch till the end" holds for the rest of the file: someone who wants the
 * post-credits scene should have to say so once, not once every ten seconds.
 *
 * With [secondsLeft] the card counts down the end of a file that has no credits
 * chapter, on the file's own clock; the end of file is what advances, and the
 * second button is "Cancel", since there are no credits to watch.
 */
@Composable
private fun UpNextCard(
    next: EpisodeRecord?,
    visible: Boolean,
    secondsLeft: Int?,
    onPlayNow: () -> Unit,
    onStay: () -> Unit,
    /** Where OK lands while this is up and the controls are not. */
    focus: FocusRequester?,
    modifier: Modifier = Modifier,
) {
    var held by remember(next?.linkId) { mutableStateOf(false) }
    var counted by remember(next?.linkId) { mutableStateOf(UP_NEXT_SECONDS) }
    val remaining = secondsLeft ?: counted
    val upNext = next
    val showing = visible && upNext != null && !held
    LaunchedEffect(showing, secondsLeft == null) {
        if (!showing || secondsLeft != null) return@LaunchedEffect
        counted = UP_NEXT_SECONDS
        while (counted > 0) {
            delay(1_000)
            counted -= 1
        }
        onPlayNow()
    }
    // `showing` already implies a non-null episode, and the compiler knows it.
    if (!showing) return
    // Eased between ticks, so the ring runs down rather than stepping once a
    // second.
    val ring by animateFloatAsState(
        targetValue = remaining.toFloat() / UP_NEXT_SECONDS,
        animationSpec = tween(durationMillis = 1_000, easing = LinearEasing),
        label = "up-next countdown",
    )
    Column(
        modifier
            .width(280.dp)
            .background(MaterialTheme.colorScheme.surfaceContainerHighest, MaterialTheme.shapes.medium)
            .padding(12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            // The next episode's still, so the card says which episode
            // without being read; the ring over it is both the countdown and
            // the button that skips it.
            Box(
                Modifier
                    .width(112.dp)
                    .aspectRatio(16f / 9f)
                    .clip(MaterialTheme.shapes.small)
                    .then(if (focus != null) Modifier.focusRequester(focus) else Modifier)
                    .focusHighlight(MaterialTheme.shapes.small)
                    .clickable(onClick = onPlayNow),
                contentAlignment = Alignment.Center,
            ) {
                RemoteArtwork(
                    upNext.stillUrl,
                    upNext.label,
                    Modifier.fillMaxSize(),
                    fallback = upNext.thumbnailSource,
                    labelled = false,
                )
                Box(Modifier.size(40.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.5f)))
                CircularProgressIndicator(
                    progress = { ring },
                    modifier = Modifier.size(40.dp),
                    color = Color.White,
                    trackColor = Color.White.copy(alpha = 0.25f),
                    strokeWidth = 3.dp,
                )
                Icon(Icons.Default.PlayArrow, contentDescription = "Play now", tint = Color.White)
            }
            Column(Modifier.weight(1f).padding(start = 12.dp)) {
                Text(
                    "Up next in ${remaining}s",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.labelMedium,
                )
                Text(
                    upNext.providerName ?: upNext.label,
                    color = MaterialTheme.colorScheme.onSurface,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.titleSmall,
                )
            }
        }
        if (secondsLeft != null) {
            QuietButton(onClick = { held = true; onStay() }, modifier = Modifier.padding(top = 4.dp)) {
                Text("Cancel")
            }
        } else {
            QuietButton(onClick = { held = true }, modifier = Modifier.padding(top = 4.dp)) {
                Text("Watch till the end")
            }
        }
    }
}

/** What the player says once an episode ends and nothing starts after it. */
@Composable
private fun EndCard(
    finished: String,
    show: String,
    next: EpisodeRecord?,
    onPlayNext: () -> Unit,
    onReplay: () -> Unit,
    onClose: () -> Unit,
    focus: FocusRequester?,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier
            .widthIn(max = 360.dp)
            .background(MaterialTheme.colorScheme.surfaceContainerHighest, MaterialTheme.shapes.medium)
            .padding(20.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(
            if (next == null) "That was the last episode of $show" else "Finished $finished",
            color = MaterialTheme.colorScheme.onSurface,
            style = MaterialTheme.typography.titleMedium,
            textAlign = TextAlign.Center,
        )
        Row(Modifier.padding(top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            val first = if (focus != null) Modifier.focusRequester(focus) else Modifier
            if (next != null) {
                AccentButton(onClick = onPlayNext, modifier = first) { Text("Play next") }
            } else {
                QuietButton(onClick = onReplay, modifier = first) { Text("Watch again") }
            }
            QuietButton(onClick = onClose, modifier = Modifier.padding(start = 8.dp)) { Text("Close") }
        }
    }
}

@Composable
private fun TrackChooser(
    type: String,
    tracks: List<MpvTrack>,
    onDismiss: () -> Unit,
    onSelect: (MpvTrack?) -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(if (type == "audio") "Audio track" else "Subtitle track") },
        text = {
            LazyColumn(Modifier.fillMaxWidth().heightIn(max = 420.dp)) {
                if (type == "sub") {
                    item {
                        EdgedButton(onClick = { onSelect(null) }, Modifier.fillMaxWidth()) {
                            ChoiceText("Off", chosen = tracks.none(MpvTrack::selected))
                        }
                    }
                }
                items(tracks, key = MpvTrack::id) { track ->
                    EdgedButton(onClick = { onSelect(track) }, Modifier.fillMaxWidth()) {
                        ChoiceText(track.label, chosen = track.selected)
                    }
                }
            }
        },
        confirmButton = { AccentButton(onClick = onDismiss) { Text("Close") } },
    )
}

@Composable
private fun CompactIcon(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    description: String,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    // 48dp: the smallest target Android's accessibility guidance allows, and
    // the size a thumb on a moving train actually hits.
    IconButton(
        onClick = onClick,
        enabled = enabled,
        modifier = Modifier.focusHighlight(CircleShape).size(48.dp),
    ) {
        Icon(
            icon,
            contentDescription = description,
            tint = if (enabled) Color.White else Color.White.copy(alpha = 0.35f),
            modifier = Modifier.size(24.dp),
        )
    }
}

private fun ((Double) -> Unit).asFloat(): (Float) -> Unit = { this(it.toDouble()) }

/** How much of the episode is left, or nothing before the duration is known. */
private fun remaining(state: MpvPlaybackState): String? = (state.duration - state.position)
    .takeIf { state.duration > 0.0 && it >= 1.0 }
    ?.let { "${formatTime(it)} left" }

private fun formatTime(seconds: Double): String {
    val total = seconds.coerceAtLeast(0.0).roundToInt()
    val hours = total / 3_600
    return if (hours > 0) "%d:%02d:%02d".format(hours, (total % 3_600) / 60, total % 60)
    else "%d:%02d".format(total / 60, total % 60)
}

/**
 * The player's scrims are black whatever the theme: what is under them is a
 * video frame, not the page, and a light theme's scrim would wash it out.
 */
private val Scrim = Color.Black

/**
 * The seek bar on a remote.
 *
 * Material's slider takes all four arrow keys: up and down moved it as well,
 * so focus that reached the bar could not get back to the buttons below it,
 * and pressing down there rewound the video. Here left and right jump
 * [DOUBLE_TAP_SECONDS], as they do with the controls hidden, and up and down
 * move the focus on. A held key jumps to keyframes, as it does there.
 */
private fun Modifier.remoteSeekKeys(
    focusManager: FocusManager,
    onSeek: (seconds: Double, exact: Boolean) -> Unit,
): Modifier = onPreviewKeyEvent { event ->
    val direction = when (event.key) {
        Key.DirectionUp -> FocusDirection.Up
        Key.DirectionDown -> FocusDirection.Down
        Key.DirectionLeft, Key.DirectionRight -> null
        else -> return@onPreviewKeyEvent false
    }
    if (event.type == KeyEventType.KeyDown) {
        if (direction != null) {
            focusManager.moveFocus(direction)
        } else {
            val seconds = if (event.key == Key.DirectionLeft) -DOUBLE_TAP_SECONDS else DOUBLE_TAP_SECONDS
            onSeek(seconds.toDouble(), event.nativeKeyEvent.repeatCount == 0)
        }
    }
    true
}
