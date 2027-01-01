package io.narl.protonstream.playback

import android.os.SystemClock
import android.view.Surface
import io.narl.protonstream.settings.VideoDecoder
import io.narl.protonstream.ui.ThumbnailSource
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray
import java.util.concurrent.locks.ReentrantLock
import java.util.concurrent.locks.ReentrantReadWriteLock
import kotlin.concurrent.read
import kotlin.concurrent.withLock
import kotlin.concurrent.write
import uniffi.pstr_android.ChapterPlan
import uniffi.pstr_android.ChapterRecord
import uniffi.pstr_android.MpvOptionRecord
import uniffi.pstr_android.SkipRangeRecord
import uniffi.pstr_android.SubtitleFilesRecord
import uniffi.pstr_android.SubtitleTrackRecord
import uniffi.pstr_android.chapterPlan
import uniffi.pstr_android.fullSubtitlesInstead

/**
 * Why the open file ended, mirroring `pstr_player::EndReason` so both clients
 * agree on what "finished" means.
 *
 * Only [Eof] is an episode watched to the end. Treating the others as one — a
 * stop, a shutdown, a failed demux — is what marks an episode that never played
 * as watched and autoplays past it.
 */
enum class EndReason {
    None,
    Eof,
    Stopped,
    Quit,
    Failed,
    Other,
    ;

    companion object {
        fun of(value: Double): EndReason = entries.getOrElse(value.toInt()) { Other }
    }
}

data class MpvPlaybackState(
    val position: Double = 0.0,
    val duration: Double = 0.0,
    val volume: Double = 100.0,
    val paused: Boolean = true,
    val muted: Boolean = false,
    val ended: Boolean = false,
    /** Meaningful only while [ended]; [EndReason.None] otherwise. */
    val endReason: EndReason = EndReason.None,
    /**
     * Which episode this reading belongs to, or null before the first poll of a
     * newly loaded file. Everything that *writes* per-episode state — resume
     * position above all — must check this: one host serves every episode, and
     * a reading attributed to the wrong one resumes the next episode where the
     * last one stopped.
     */
    val media: String? = null,
    /** The picture's display size, or zero until mpv has decoded enough to know. */
    val videoWidth: Double = 0.0,
    val videoHeight: Double = 0.0,
    /**
     * mpv has run out of buffered data and stopped to refill.
     *
     * Not the same as [paused], which is the viewer's doing. A frozen picture
     * that nothing explains is indistinguishable from a hung app, which is what
     * a network-backed stream looked like before this existed.
     */
    val buffering: Boolean = false,
    /** The connection is gone; the stream asks again until it is back. */
    val reconnecting: Boolean = false,
    /** How full the demuxer cache is while [buffering], 0–100. */
    val cachePercent: Double = 0.0,
    /** A seek has been issued but playback has not resumed at the new position. */
    val seeking: Boolean = false,
    /** How far the demuxer has read ahead, in seconds into the file. */
    val cachedUntil: Double = 0.0,
    /** The file's frame rate from its container, or zero when it names none. */
    val frameRate: Double = 0.0,
    /**
     * Video goes straight from MediaCodec to the screen, which draws no
     * subtitles: the player shows [subtitleText] itself, and sizes the
     * picture to [videoWidth] by [videoHeight], as nothing else letterboxes it.
     */
    val direct: Boolean = false,
    /** The subtitle line on screen now, read only for [direct] output. */
    val subtitleText: String = "",
) {
    /** Whether the picture is stopped for a reason the viewer did not choose. */
    val stalled: Boolean get() = (buffering || seeking) && !paused && !ended
}

/**
 * What is on screen, for the surfaces that are not the player.
 *
 * The media session and its notification have to name the episode, and
 * neither can reach the composition that knows it. The player publishes this
 * once per episode and they read it.
 */
data class NowPlaying(
    val media: String,
    val title: String,
    val show: String?,
    val detail: String?,
    val artworkUrl: String?,
    /** The file to pull a Proton thumbnail from when the provider has no poster. */
    val artworkFile: ThumbnailSource?,
    val hasPrevious: Boolean,
    val hasNext: Boolean,
)

/** A sleep timer that is running. */
sealed interface SleepTimer {
    /** Stop when [media] ends, rather than going on to the next episode. */
    data class EndOf(val media: String) : SleepTimer

    /** Pause at [at], on the [SystemClock.elapsedRealtime] clock. */
    data class At(val at: Long) : SleepTimer
}

data class MpvTrack(
    val id: Long,
    val type: String,
    val language: String,
    val title: String,
    val selected: Boolean,
    /** The container marks it as the default choice. */
    val isDefault: Boolean = false,
    /** The container marks it as forced: on-screen text only, by convention. */
    val forced: Boolean = false,
) {
    val label: String get() = listOf(language, title).filter(String::isNotBlank)
        .joinToString(" — ").ifBlank { "${type.replaceFirstChar(Char::uppercase)} $id" }
}

/** Process-local owner of the libmpv core. PlaybackService owns its lifetime. */
class NativeMpvHost private constructor(private val nativeHandle: Long) : LibmpvHost, AutoCloseable {
    private val lifecycle = ReentrantLock()

    /**
     * Held shared by the poller's reads, exclusively by destruction.
     *
     * The poller's reads (`nativeState`, `nativeTracks`, `nativeChapters`)
     * are synchronous property gets that wait on mpv's core lock while the
     * demuxer fetches a block. Under [lifecycle] they made every pause, seek
     * and volume step from the UI wait behind that fetch. They only read, and
     * the native side guards its own state, so they need no more than a
     * promise that the Player is not destroyed under them: this lock.
     */
    private val teardown = ReentrantReadWriteLock()
    @Volatile private var closed = false
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val mutableState = MutableStateFlow(MpvPlaybackState())

    /** The open file plays through direct output; see [MpvPlaybackState.direct]. */
    @Volatile private var direct = false
    private val mutableTracks = MutableStateFlow(emptyList<MpvTrack>())
    private val mutableChapters = MutableStateFlow(ChapterPlan(emptyList(), null))
    private val mutableNowPlaying = MutableStateFlow<NowPlaying?>(null)
    private val mutableAdvancing = MutableStateFlow(false)
    private val mutableProblem = MutableStateFlow<String?>(null)
    private val mutableSleep = MutableStateFlow<SleepTimer?>(null)
    private var sleepJob: Job? = null
    private var poller: Job? = null
    /** Cuts the poller's wait short, so a pause or seek shows at once when idle. */
    private val wake = Channel<Unit>(Channel.CONFLATED)
    /** The native `tracks_version` the track list was last read at. */
    @Volatile private var tracksReadAt: Double = -1.0
    /** The episode key and load generation the native player currently holds. */
    @Volatile private var currentMedia: String? = null
    @Volatile private var currentGeneration: Double = -1.0
    @Volatile private var plannedFor: Pair<Double, Long>? = null
    /** What AniSkip said about the open episode, keyed by that episode. */
    @Volatile private var skipRanges: Pair<String, List<SkipRangeRecord>>? = null
    /** The load generation whose subtitle pick has been looked at. */
    @Volatile private var subtitlesCheckedFor: Double = -1.0
    var onPlaybackStarted: (() -> Unit)? = null
    var onStateChanged: ((MpvPlaybackState) -> Unit)? = null
    var onExplicitStop: (() -> Unit)? = null
    /**
     * Where a transport outside the player sends previous/next.
     *
     * The player owns which episode is open, so the notification and the lock
     * screen cannot walk the playlist themselves. Both
     * run on the main thread, which is where the player's state lives.
     */
    var onSkipPrevious: (() -> Unit)? = null
    var onSkipNext: (() -> Unit)? = null

    val state: StateFlow<MpvPlaybackState> = mutableState.asStateFlow()
    val tracks: StateFlow<List<MpvTrack>> = mutableTracks.asStateFlow()
    /** The open file's chapters, already resolved into openings and endings. */
    val chapters: StateFlow<ChapterPlan> = mutableChapters.asStateFlow()
    /** The episode the player has open, for every surface that has to name it. */
    val nowPlaying: StateFlow<NowPlaying?> = mutableNowPlaying.asStateFlow()
    /**
     * True while the player is between episodes.
     *
     * The end of one episode and the start of the next are separated by a
     * network round trip — opening the next revision's stream. The foreground
     * service must not retire in that gap: with no foreground state left, the
     * `startForeground` on the other side is a background start, which API 31+
     * refuses outright.
     */
    val advancing: StateFlow<Boolean> = mutableAdvancing.asStateFlow()
    /**
     * The first thing mpv complained about in a file that then failed, until
     * the viewer dismisses it. A complaint about a file that plays on is not one.
     *
     * Errors mpv reports are about the *file* — an unreadable header, a codec it
     * has no decoder for — and reach nothing else: the play call has already
     * returned successfully by the time they happen.
     */
    val problem: StateFlow<String?> = mutableProblem.asStateFlow()

    /**
     * The sleep timer. Kept here rather than on the screen, because the
     * episode it is about keeps playing with the screen off.
     */
    val sleep: StateFlow<SleepTimer?> = mutableSleep.asStateFlow()

    /** Start a sleep timer, replacing any running one, or turn it off. */
    fun setSleepTimer(timer: SleepTimer?) {
        sleepJob?.cancel()
        mutableSleep.value = timer
        if (timer is SleepTimer.At) {
            sleepJob = scope.launch {
                delay((timer.at - SystemClock.elapsedRealtime()).coerceAtLeast(0))
                mutableSleep.value = null
                setPaused(true)
            }
        }
    }

    /** Dismiss the current [problem]. */
    fun clearProblem() { mutableProblem.value = null }
    val hasActivePlayback: Boolean get() = mutableState.value.duration > 0.0 && !mutableState.value.ended

    override fun attachSurface(surface: Surface) {
        withOpenHandle { nativeAttachSurface(it, surface) }
    }

    override fun detachSurface() {
        withOpenHandle { nativeDetachSurface(it) }
    }

    override fun redrawSurface() {
        withOpenHandle { nativeRedraw(it) }
    }

    override fun attachSubtitleSurface(surface: Surface?) {
        withOpenHandle { nativeAttachSubtitleSurface(it, surface) }
    }

    override suspend fun play(
        media: String,
        nativeHandle: ULong,
        size: ULong,
        startPosition: Double,
        audioLanguage: String?,
        subtitleLanguage: String?,
        subtitles: Boolean,
        hwdec: String,
        orderedParts: List<ULong>,
    ) {
        check(size > 0uL) { "Cannot play an empty stream" }
        try {
            withContext(Dispatchers.IO) {
                val loaded = withOpenHandle {
                    // Before the load: mpv looks for an ordered-chapters
                    // episode's opening and ending while it opens the file.
                    nativeSetOrderedParts(it, LongArray(orderedParts.size) { index -> orderedParts[index].toLong() })
                    nativeLoad(
                        it, nativeHandle.toLong(), startPosition, audioLanguage, subtitleLanguage, subtitles,
                        hwdec,
                    ).also { loaded ->
                        if (loaded) {
                            direct = hwdec == VideoDecoder.DIRECT
                            // The outgoing stream is released by mpv closing it,
                            // not from here: `loadfile` is asynchronous and its
                            // demuxer may still be reading. `stream_close` in
                            // `pstr_mpv.cpp` owns that release.
                            //
                            // The outgoing file's readings describe an episode
                            // that is no longer open. Retire them here as well
                            // as natively, so nothing observes them even once.
                            currentMedia = media
                            currentGeneration = withOpenHandle(::nativeState)?.generation() ?: -1.0
                            mutableState.value = MpvPlaybackState(
                                position = startPosition,
                                volume = mutableState.value.volume,
                                muted = mutableState.value.muted,
                                media = media,
                                direct = direct,
                            )
                            mutableProblem.value = null
                            mutableTracks.value = emptyList()
                            mutableChapters.value = ChapterPlan(emptyList(), null)
                            plannedFor = null
                            skipRanges = null
                        }
                    }
                } ?: run {
                    // Closed before mpv was told of them: nothing else will.
                    orderedParts.forEach(::releaseNativeStream)
                    false
                }
                check(loaded) {
                    "libmpv rejected the stream or no video surface was available"
                }
            }
            withOpenHandle {
                onPlaybackStarted?.invoke()
                startPolling()
            }
            wake.trySend(Unit)
        } finally {
            // Whether the next episode arrived or failed to, the gap the
            // foreground service was holding open is over.
            mutableAdvancing.value = false
        }
    }

    /**
     * Declare that the player is walking to another episode.
     *
     * Called before the stream for the next one is opened, and cleared when
     * [play] returns either way — the window this covers is the one in which
     * nothing is loaded and the service would otherwise conclude playback is
     * finished.
     */
    fun beginTransition() { mutableAdvancing.value = true }

    /** Names the open episode for the media session and its notification. */
    fun publish(playing: NowPlaying?) { mutableNowPlaying.value = playing }

    fun setPaused(paused: Boolean) {
        // The native side writes the flag through, so every transport can flip
        // now instead of on the next poll a quarter second from here.
        val next = withOpenHandle {
            nativePause(it, paused)
            mutableState.value.copy(paused = paused).also { state -> mutableState.value = state }
        } ?: return
        onStateChanged?.invoke(next)
        wake.trySend(Unit)
    }

    fun seek(position: Double) {
        withOpenHandle { nativeSeek(it, position) }
        wake.trySend(Unit)
    }

    /**
     * Jump [seconds] from where mpv is now.
     *
     * For the ten-second taps, keys and buttons. Unlike [seek] with a position
     * read here, it needs no fresh reading: mpv adds the jump to its own
     * position, or to a seek still queued, so ten presses are one jump of a
     * hundred seconds. [exact] false lands on a keyframe, for a key held down.
     */
    fun seekBy(seconds: Double, exact: Boolean = true) {
        withOpenHandle { nativeSeekBy(it, seconds, exact) }
        wake.trySend(Unit)
    }

    /**
     * Take AniSkip's answer for [media], and plan the chapters again with it.
     * Dropped when another episode has opened since it was asked for.
     */
    fun setSkipRanges(media: String, ranges: List<SkipRangeRecord>) {
        if (media != currentMedia) return
        skipRanges = media to ranges
        plannedFor = null
        refreshChapters(mutableState.value)
    }
    fun setVolume(volume: Double) { withOpenHandle { nativeVolume(it, volume) } }
    fun setMuted(muted: Boolean) { withOpenHandle { nativeMute(it, muted) } }

    /**
     * How subtitles look, as the bridge's `subtitleOptions` lists them, in
     * order. A refused border style ends the run: what follows it only makes
     * sense on top of it.
     */
    fun setSubtitleOptions(options: List<MpvOptionRecord>) {
        withOpenHandle { handle ->
            for (option in options) {
                if (!nativeSetOption(handle, option.name, option.value) && option.name == BORDER_STYLE) break
            }
        }
    }

    /** Playback rate, 1.0 being the file's own. Clamped native-side. */
    fun setSpeed(speed: Double) { withOpenHandle { nativeSpeed(it, speed) } }
    fun selectTrack(track: MpvTrack?) {
        val audio = track?.type == "audio"
        withOpenHandle { nativeSelectTrack(it, audio, track?.id ?: -1) }
        // mpv makes the switch on its own thread and lists it a moment later,
        // so a track list read back now still ticks the old track. The tick
        // moves here, and a read shortly after confirms it.
        val type = if (audio) "audio" else "sub"
        mutableTracks.value = mutableTracks.value.map {
            if (it.type == type) it.copy(selected = it.id == track?.id) else it
        }
        scope.launch(Dispatchers.Default) {
            delay(TRACK_SETTLE_MS)
            refreshTracks()
        }
    }

    /**
     * Explicit user stop: stop media and retire the foreground service.
     *
     * The stream behind the open file is released by mpv closing it, which
     * `stop` causes; releasing it from here would race that close.
     */
    fun stop() {
        val callback = withOpenHandle {
            nativeStop(it)
            // Nothing loaded means nothing to attribute a reading to: a save
            // issued after this must not land on the episode just stopped.
            currentMedia = null
            mutableAdvancing.value = false
            mutableChapters.value = ChapterPlan(emptyList(), null)
            mutableNowPlaying.value = null
            onExplicitStop
        }
        callback?.invoke()
    }

    override fun releaseNativeStream(nativeHandle: ULong) = pstrAndroidStreamRelease(nativeHandle.toLong())

    /**
     * Hand mpv the subtitle files beside [media], the episode [play] loaded.
     *
     * Native code holds them until mpv has the file loaded, since an external
     * track belongs to the file open at the time, and releases them instead
     * if another episode has been loaded since. [SubtitleFilesRecord.preferred]
     * is turned on only when the file has no subtitle of its own playing;
     * pass [subtitles] false to turn none on.
     */
    fun addSubtitles(media: String, files: SubtitleFilesRecord, subtitles: Boolean) {
        val generation = currentGeneration.toLong()
        val added = withOpenHandle { handle ->
            files.files.forEachIndexed { index, file ->
                if (currentMedia == media) {
                    val select = subtitles && files.preferred == index.toUInt()
                    nativeAddSubtitle(handle, generation, file.handle.toLong(), file.title, file.language, select)
                } else {
                    pstrAndroidStreamRelease(file.handle.toLong())
                }
            }
        }
        if (added == null) files.files.forEach { pstrAndroidStreamRelease(it.handle.toLong()) }
    }

    private fun startPolling() {
        if (poller?.isActive == true) return
        // Off the main thread deliberately: `nativeState` and `nativeTracks`
        // are synchronous `mpv_get_property` calls — five per track for the
        // latter — that contend on the core lock the demuxer holds during a
        // fetch. A poll that blocks there blocks the UI thread with it.
        poller = scope.launch(Dispatchers.Default) {
            var idle = false
            while (isActive) {
                val values = readOpenHandle(::nativeState) ?: break
                if (values.size >= FIELDS) {
                    val next = MpvPlaybackState(
                        values[0], values[1], values[2],
                        values[3] != 0.0, values[4] != 0.0, values[5] != 0.0,
                        // Only a reading of the file this host was last asked
                        // to load carries its episode's name.
                        media = currentMedia.takeIf { values.generation() == currentGeneration },
                        videoWidth = values[WIDTH],
                        videoHeight = values[HEIGHT],
                        endReason = EndReason.of(values[END_REASON]),
                        buffering = values[BUFFERING] != 0.0,
                        reconnecting = values[RECONNECTING] != 0.0,
                        cachePercent = values[CACHE_PERCENT],
                        seeking = values[SEEKING] != 0.0,
                        cachedUntil = values[CACHED_UNTIL],
                        frameRate = values[FRAME_RATE],
                        direct = direct,
                        subtitleText = if (direct) readOpenHandle(::nativeSubtitleText).orEmpty() else "",
                    )
                    // Nothing moves while paused, stopped or ended, so the
                    // listeners hear only of a change then, and the loop wakes
                    // less often. A transport call wakes it at once.
                    idle = (next.paused || next.ended || next.media == null) && !next.seeking && !next.buffering
                    val changed = next != mutableState.value
                    mutableState.value = next
                    // The listeners drive the media session and the player UI,
                    // both of which are the main thread's.
                    if (changed || !idle) withContext(Dispatchers.Main) { onStateChanged?.invoke(next) }
                    refreshChapters(next)
                    if (values[LOADED] != 0.0 && values.generation() == currentGeneration &&
                        subtitlesCheckedFor != currentGeneration
                    ) {
                        subtitlesCheckedFor = currentGeneration
                        preferFullSubtitles()
                    }
                    // The list costs several property reads per track, so it is
                    // read only when mpv said it, or the pick in it, changed.
                    val version = values[TRACKS_VERSION]
                    if (version != tracksReadAt) {
                        tracksReadAt = version
                        refreshTracks()
                    }
                }
                withOpenHandle(::nativeTakeError)?.let { mutableProblem.value = it }
                withTimeoutOrNull(if (idle) IDLE_POLL_MS else POLL_MS) { wake.receive() }
            }
        }
    }

    /**
     * The open file's video and decoder, such as `video: hevc 1920x1080
     * yuv420p10, decoder mediacodec-copy`. Null until its first frame is
     * decoded. A read-only native call: the player reads it once a second
     * while its controls show on a TV.
     */
    fun decoder(): String? = readOpenHandle(::nativeDecoder)?.takeIf { it.isNotEmpty() }

    /**
     * Re-read the chapters when there is a reason to: a different file, or a
     * duration that has only just arrived. Both change the answer — the length
     * of a chapter is what settles whether `Intro` is an opening or ten minutes
     * of story — and neither changes again after that, so this settles quickly
     * and then costs one comparison per poll.
     */
    private fun refreshChapters(state: MpvPlaybackState) {
        val generation = currentGeneration
        val wanted = state.duration to generation.toRawBits()
        if (plannedFor == wanted) return
        runCatching {
            val encoded = readOpenHandle(::nativeChapters) ?: return
            val values = JSONArray(encoded)
            List(values.length()) { index ->
                values.getJSONObject(index).run {
                    ChapterRecord(
                        index = getLong("index"),
                        title = optString("title").takeIf(String::isNotBlank),
                        start = getDouble("start"),
                    )
                }
            }
        }.onSuccess { chapters ->
            plannedFor = wanted
            val skips = skipRanges?.takeIf { it.first == currentMedia }?.second.orEmpty()
            mutableChapters.value = chapterPlan(chapters, state.duration.takeIf { it > 0.0 }, skips)
        }
    }

    /**
     * Play the dialogue rather than the signs and songs mpv picked by language
     * (`pstr_core::subtitles`). Not remembered: it is the choice mpv should
     * have made, not the viewer's.
     */
    private fun preferFullSubtitles() {
        refreshTracks()
        val subtitles = mutableTracks.value.filter { it.type == "sub" }
        val id = fullSubtitlesInstead(
            subtitles.map {
                SubtitleTrackRecord(it.id, it.language, it.title, it.isDefault, it.forced, it.selected)
            },
        ) ?: return
        subtitles.firstOrNull { it.id == id }?.let(::selectTrack)
    }

    private fun refreshTracks() {
        runCatching {
            val encoded = readOpenHandle(::nativeTracks) ?: return
            val values = JSONArray(encoded)
            List(values.length()) { index ->
                values.getJSONObject(index).run {
                    MpvTrack(
                        getLong("id"), getString("type"), getString("language"), getString("title"),
                        getBoolean("selected"), optBoolean("default"), optBoolean("forced"),
                    )
                }
            }
        }.onSuccess { mutableTracks.value = it }
    }

    override fun close() {
        scope.cancel()
        val destroy = lifecycle.withLock {
            if (closed) return@withLock false
            closed = true
            onPlaybackStarted = null
            onStateChanged = null
            onExplicitStop = null
            onSkipPrevious = null
            onSkipNext = null
            mutableNowPlaying.value = null
            mutableAdvancing.value = false
            true
        }
        if (!destroy) return
        // `mpv_terminate_destroy` joins mpv's demuxer thread, which may be
        // parked in a block fetch over a degraded connection. This is called
        // from Service.onDestroy — on the main thread — so waiting for it there
        // is an ANR. `closed` is already set, so nothing new enters the handle;
        // the lock is only to let a call that is already inside finish.
        //
        // Terminating the core closes the open file, and closing it releases the
        // stream — after mpv's last read rather than during it.
        Thread({
            lifecycle.withLock { teardown.write { nativeDestroy(nativeHandle) } }
        }, "pstr-mpv-teardown").start()
    }

    /** Serializes destruction against every JNI use of the raw Player pointer. */
    private inline fun <T> withOpenHandle(block: (Long) -> T): T? = lifecycle.withLock {
        if (closed) null else block(nativeHandle)
    }

    /**
     * A read-only native call that does not wait for [lifecycle].
     *
     * Only for calls that change nothing, Kotlin-side or native. [closed] is
     * checked under the shared [teardown] lock, which destruction takes
     * exclusively after setting it, so a reader either sees it set or holds
     * the Player alive until it returns.
     */
    private inline fun <T> readOpenHandle(block: (Long) -> T): T? = teardown.read {
        if (closed) null else block(nativeHandle)
    }

    private external fun nativeDestroy(handle: Long)
    private external fun nativeAttachSurface(handle: Long, surface: Surface)
    private external fun nativeDetachSurface(handle: Long)
    private external fun nativeRedraw(handle: Long)
    private external fun nativeAttachSubtitleSurface(handle: Long, surface: Surface?)
    private external fun nativeLoad(
        handle: Long,
        stream: Long,
        start: Double,
        audio: String?,
        subtitle: String?,
        subtitles: Boolean,
        hwdec: String,
    ): Boolean
    private external fun nativeSetOrderedParts(handle: Long, parts: LongArray)
    private external fun nativeAddSubtitle(
        handle: Long,
        generation: Long,
        stream: Long,
        title: String,
        language: String?,
        select: Boolean,
    )
    private external fun nativePause(handle: Long, paused: Boolean)
    private external fun nativeSeek(handle: Long, position: Double)
    private external fun nativeSeekBy(handle: Long, seconds: Double, exact: Boolean)
    private external fun nativeVolume(handle: Long, volume: Double)
    private external fun nativeSpeed(handle: Long, speed: Double)
    private external fun nativeMute(handle: Long, muted: Boolean)
    private external fun nativeSetOption(handle: Long, name: String, value: String): Boolean
    private external fun nativeSelectTrack(handle: Long, audio: Boolean, track: Long)
    private external fun nativeStop(handle: Long)
    private external fun nativeState(handle: Long): DoubleArray
    private external fun nativeTakeError(handle: Long): String?
    // Nullable: `NewStringUTF` returns null when the string cannot be built,
    // and a non-null declaration turns that into an NPE that `runCatching`
    // swallows into a silently empty track list.
    private external fun nativeTracks(handle: Long): String?
    private external fun nativeChapters(handle: Long): String?
    private external fun nativeDecoder(handle: Long): String?
    private external fun nativeSubtitleText(handle: Long): String?
    private external fun pstrAndroidStreamRelease(handle: Long)

    private fun DoubleArray.generation(): Double = getOrElse(GENERATION) { -1.0 }

    companion object {
        /** Fields `nativeState` fills, in the order `pstr_mpv.cpp` writes them. */
        private const val FIELDS = 18

        /** The subtitle option the rest of a style is drawn on top of. */
        private const val BORDER_STYLE = "sub-border-style"
        private const val GENERATION = 6
        private const val WIDTH = 7
        private const val HEIGHT = 8
        private const val END_REASON = 9
        private const val BUFFERING = 10
        private const val CACHE_PERCENT = 11
        private const val SEEKING = 12
        private const val CACHED_UNTIL = 13
        private const val LOADED = 14
        private const val TRACKS_VERSION = 15
        private const val FRAME_RATE = 16
        private const val RECONNECTING = 17

        /** How often the native state is read while something plays. */
        private const val POLL_MS = 250L

        /** How often while paused, stopped or ended. */
        private const val IDLE_POLL_MS = 1_000L

        /** How long after a track switch mpv's track list is read again. */
        private const val TRACK_SETTLE_MS = 300L

        init {
            System.loadLibrary("pstr_android")
            System.loadLibrary("pstr_mpv")
        }

        /**
         * A host over a live libmpv core, or null if libmpv would not start.
         *
         * Null rather than an exception: the service that owns this is created
         * by the system, so a throw out of the constructor takes the process
         * with it — and the app has a graceful "this build does not include
         * libmpv" screen that a crash makes unreachable.
         *
         * [demuxerBytes] is how far mpv may read ahead: [demuxerBudgetBytes].
         */
        fun createOrNull(demuxerBytes: Long): NativeMpvHost? =
            nativeCreate(demuxerBytes).takeIf { it != 0L }?.let(::NativeMpvHost)

        @JvmStatic private external fun nativeCreate(demuxerBytes: Long): Long
    }
}
