#include "pstr_mpv.h"

#include "ass_overlay.h"
#include "pstr_frame.h"

#include <EGL/egl.h>
#include <android/log.h>
#include <android/native_window.h>
#include <android/native_window_jni.h>
#include <jni.h>
#include <sys/system_properties.h>
#include <mpv/client.h>
#include <mpv/render_gl.h>
#include <mpv/stream_cb.h>

extern "C" {
#include <libavcodec/jni.h>
}

#include <atomic>
#include <algorithm>
#include <charconv>
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <cstring>
#include <cstdint>
#include <memory>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>
#include <thread>
#include <utility>
#include <vector>

namespace {

/// The VM this library was loaded into, for JNI work on threads of ours.
JavaVM *g_vm = nullptr;

constexpr const char *kProtocol = "pstr";
/// mpv's `hwdec` until the first `load`, which sets the viewer's choice
/// (`VideoDecoder.kt`). Why this value: `Player()`.
constexpr const char *kHardwareDecoding = "mediacodec,mediacodec-copy";

#ifdef PSTR_DEBUG_KNOBS
/// A debug build's mpv option override, from `debug.pstr.mpv.<name>`.
///
/// Set with `adb shell setprop debug.pstr.mpv.hwdec mediacodec` and read when
/// the player is created, so a decoder or buffer experiment on a phone needs
/// no rebuild. Empty when unset. Release builds have none of this.
std::string debug_knob(const char *name) {
    char key[96];
    std::snprintf(key, sizeof key, "debug.pstr.mpv.%s", name);
    char value[PROP_VALUE_MAX] = {};
    __system_property_get(key, value);
    return value;
}
#endif

/// What `pstr_android_stream_read` returns while the connection is gone.
constexpr int64_t kReadAgain = -2;

struct StreamCookie {
    uint64_t handle;
    int64_t size;
    int64_t position = 0;
    std::atomic<bool> cancelled{false};
};

template <typename Result, typename Function>
Result c_boundary(Result failure, Function &&function) noexcept {
    try {
        return std::forward<Function>(function)();
    } catch (...) {
        return failure;
    }
}

template <typename Function>
void c_boundary(Function &&function) noexcept {
    try {
        std::forward<Function>(function)();
    } catch (...) {
        // C and JNI callers cannot receive C++ exceptions.
    }
}

int64_t stream_read(void *opaque, char *buffer, uint64_t length) noexcept {
    return c_boundary<int64_t>(-1, [=] {
        auto *stream = static_cast<StreamCookie *>(opaque);
        if (!stream || !buffer) return int64_t{-1};
        if (stream->cancelled.load(std::memory_order_relaxed)) return int64_t{-1};
        const auto remaining = stream->size - stream->position;
        if (remaining <= 0) return int64_t{0};
        const auto requested = static_cast<size_t>(std::min<uint64_t>(length, remaining));
        // libmpv takes a failed read for the end of the file, so a lost
        // connection is waited for here. The flag is asked every time: a cancel
        // that comes between two reads interrupts neither.
        int64_t read = kReadAgain;
        while (read == kReadAgain) {
            if (stream->cancelled.load(std::memory_order_relaxed)) return int64_t{-1};
            read = pstr_android_stream_read(
                stream->handle, static_cast<uint64_t>(stream->position), buffer, requested);
        }
        if (read > 0) stream->position += read;
        return read;
    });
}

int64_t stream_seek(void *opaque, int64_t offset) noexcept {
    return c_boundary<int64_t>(MPV_ERROR_GENERIC, [=] {
        auto *stream = static_cast<StreamCookie *>(opaque);
        if (!stream || offset < 0 || offset > stream->size) {
            return int64_t{MPV_ERROR_GENERIC};
        }
        stream->position = offset;
        stream->cancelled.store(false, std::memory_order_relaxed);
        return offset;
    });
}

int64_t stream_size(void *opaque) noexcept {
    return c_boundary<int64_t>(MPV_ERROR_GENERIC, [=] {
        auto *stream = static_cast<StreamCookie *>(opaque);
        return stream ? stream->size : int64_t{MPV_ERROR_GENERIC};
    });
}

/// mpv wants its request slot back — a seek, or a teardown.
///
/// The flag alone only stops the *next* read; the one already parked in a 4 MiB
/// block fetch has to be interrupted in Rust, or `mpv_terminate_destroy` waits
/// out the whole fetch while joining the demuxer thread.
void stream_cancel(void *opaque) noexcept {
    c_boundary([=] {
        if (auto *stream = static_cast<StreamCookie *>(opaque)) {
            stream->cancelled.store(true, std::memory_order_relaxed);
            pstr_android_stream_cancel(stream->handle);
        }
    });
}

/// Releases the Rust stream behind the file mpv has finished with.
///
/// Ownership sits here rather than in Kotlin because this is the one moment
/// that is *defined* to be after mpv's last read: `loadfile` is asynchronous, so
/// a Kotlin-side release issued when the next load returns can land while the
/// outgoing demuxer is still reading — and, if the release names the handle the
/// registry has already swapped, takes the incoming episode's stream with it.
void stream_close(void *opaque) noexcept {
    c_boundary([=] {
        std::unique_ptr<StreamCookie> cookie(static_cast<StreamCookie *>(opaque));
        if (cookie) pstr_android_stream_release(cookie->handle);
    });
}

int stream_open(void *, char *uri, mpv_stream_cb_info *info) noexcept {
    return c_boundary<int>(MPV_ERROR_LOADING_FAILED, [=]() -> int {
        if (!info) return MPV_ERROR_LOADING_FAILED;
        constexpr std::string_view prefix = "pstr://";
        const std::string_view value(uri == nullptr ? "" : uri);
        if (!value.starts_with(prefix)) return MPV_ERROR_LOADING_FAILED;
        uint64_t handle = 0;
        const auto token = value.substr(prefix.size());
        const auto result = std::from_chars(token.data(), token.data() + token.size(), handle);
        if (result.ec != std::errc{} || result.ptr != token.data() + token.size()) {
            return MPV_ERROR_LOADING_FAILED;
        }
        const int64_t size = pstr_android_stream_open(handle);
        if (size < 0) return MPV_ERROR_LOADING_FAILED;
        std::unique_ptr<StreamCookie> cookie(new StreamCookie{handle, size});
        info->cookie = cookie.get();
        info->read_fn = stream_read;
        info->seek_fn = stream_seek;
        info->size_fn = stream_size;
        info->close_fn = stream_close;
        info->cancel_fn = stream_cancel;
        cookie.release();
        return 0;
    });
}

void *resolve_gl(void *, const char *name) noexcept {
    return c_boundary<void *>(nullptr, [=] {
        return reinterpret_cast<void *>(eglGetProcAddress(name));
    });
}

/// Why the open file ended, mirroring `pstr_player::EndReason` so that the two
/// clients agree on what "finished" means. Only [Eof] is an episode the viewer
/// watched to the end; the rest are a stop, a shutdown or a failure, and none of
/// them may mark anything watched or advance to the next episode.
enum class EndReason : int {
    None = 0,
    Eof = 1,
    Stopped = 2,
    Quit = 3,
    Failed = 4,
    Other = 5,
};

EndReason end_reason_of(int reason) {
    switch (reason) {
        case MPV_END_FILE_REASON_EOF: return EndReason::Eof;
        case MPV_END_FILE_REASON_STOP: return EndReason::Stopped;
        case MPV_END_FILE_REASON_QUIT: return EndReason::Quit;
        case MPV_END_FILE_REASON_ERROR: return EndReason::Failed;
        default: return EndReason::Other;
    }
}

struct PlaybackState {
    double position = 0.0;
    double duration = 0.0;
    double volume = 100.0;
    bool paused = true;
    bool muted = false;
    bool ended = false;
    EndReason end_reason = EndReason::None;
    /// mpv has run out of buffered data and stopped to refill. Distinct from
    /// [paused], which is the viewer's doing: a frozen picture that nothing
    /// explains is indistinguishable from a hung app.
    bool buffering = false;
    /// How full the demuxer cache is while [buffering], 0–100.
    double cache_percent = 0.0;
    /// Between a seek being issued and playback actually resuming. The seek bar
    /// has moved but the picture has not.
    bool seeking = false;
    /// How far into the file the demuxer has read ahead, in seconds; what the
    /// seek bar shades, so a jump into it is known to cost no fetch.
    double cached_until = 0.0;
    /// True between `loadfile` being issued and mpv acknowledging it with
    /// `START_FILE`. Everything mpv reports in that window still describes the
    /// *outgoing* file — including the `END_FILE(STOP)` that stopping it emits —
    /// and must not be attributed to the file being loaded.
    bool loading = false;
    /// The picture's display size, once mpv has decoded enough to know it.
    /// Zero until then.
    double video_width = 0.0;
    double video_height = 0.0;
    /// The file's frame rate from its container, or zero when it names none.
    /// The player hands it to the display as a refresh-rate hint.
    double frame_rate = 0.0;
    /// Which loaded file this state describes. Bumped by every load, so a
    /// reader can tell "episode two, second zero" from a leftover reading of
    /// episode one — which is the difference between resuming an episode where
    /// the viewer left it and resuming it where the *previous* one ended.
    int64_t generation = 0;
    /// mpv has loaded this generation's file and made its own track pick,
    /// which is the first moment the pick can be second-guessed.
    bool loaded = false;
    /// Bumped whenever the track list or the audio or subtitle pick changes, so
    /// a reader re-reads the tracks only when there is something new in them.
    int64_t tracks_version = 0;
    /// The connection is gone, and the stream waits for it to come back.
    bool waiting = false;
};

/// The hwdec value the app passes for direct output (`VideoDecoder.Direct`).
constexpr const char *kDirect = "direct";

/// A subtitle file published for mpv, and what to call it.
struct Subtitle {
    uint64_t handle = 0;
    std::string title;
    std::string language;
    bool select = false;
};

class Player {
  public:
    /// `demuxer_bytes` is how much the demuxer may read ahead, sized by the
    /// app from the device's RAM (`BufferBudget.kt`).
    explicit Player(int64_t demuxer_bytes) {
        mpv_ = mpv_create();
        if (!mpv_) return;
        option("config", "no");
        option("vo", "libmpv");
        option("force-window", "no");
        option("video-timing-offset", "0");
        // The default; `load` sets it per file from the viewer's setting.
        // Zero-copy first. `mediacodec` needs no window of ours: mpv's
        // `aimagereader` interop, loaded with the render context, gives the
        // decoder the Surface of its own AImageReader and samples each frame as
        // an EGLImage. No frame crosses the CPU, so 4K stays cheap, and the
        // picture keeps working with no SurfaceView (background audio).
        // `mediacodec-copy` is the fallback for a device whose interop fails to
        // load. All codecs, AV1 included: `guard_av1_copy` keeps AV1 off the
        // copy path, which leaks (B80).
        option("hwdec", kHardwareDecoding);
        option("hwdec-codecs", "all");
        // A box that cannot keep up must drop frames, not slow the picture:
        // with the default (`vo` only) a late decoder falls further behind
        // the audio and the video plays in slow motion beside it.
        option("framedrop", "decoder+vo");
        option("cache", "yes");
        option("cache-secs", "30");
        option("demuxer-readahead-secs", "30");
        // Sized to the device: 30 s of 4K at 40 Mbps is 150 MB, and a fixed
        // 48 MiB held only 10 s of it. Seeking back keeps a quarter as much,
        // below mpv's own 50 MiB, so a small phone holds less than before.
        option("demuxer-max-bytes", std::to_string(demuxer_bytes).c_str());
        option("demuxer-max-back-bytes", std::to_string(demuxer_bytes / 4).c_str());
        option("audio-focus", "no"); // Android AudioManager owns focus.
        const char *log_level = "warn";
#ifdef PSTR_DEBUG_KNOBS
        apply_debug_knobs();
        if (!debug_log_level_.empty()) log_level = debug_log_level_.c_str();
#endif
        if (mpv_stream_cb_add_ro(mpv_, kProtocol, nullptr, stream_open) < 0 ||
            mpv_initialize(mpv_) < 0) {
            mpv_terminate_destroy(mpv_);
            mpv_ = nullptr;
            return;
        }
        observe("time-pos", 1, MPV_FORMAT_DOUBLE);
        observe("duration", 2, MPV_FORMAT_DOUBLE);
        observe("pause", 3, MPV_FORMAT_FLAG);
        observe("volume", 4, MPV_FORMAT_DOUBLE);
        observe("mute", 5, MPV_FORMAT_FLAG);
        observe("video-params/dw", 6, MPV_FORMAT_INT64);
        observe("video-params/dh", 7, MPV_FORMAT_INT64);
        observe("paused-for-cache", 8, MPV_FORMAT_FLAG);
        observe("cache-buffering-state", 9, MPV_FORMAT_INT64);
        observe("demuxer-cache-time", 10, MPV_FORMAT_DOUBLE);
        observe("container-fps", 15, MPV_FORMAT_DOUBLE);
        // Change notices only: the reader fetches the list itself, and only
        // when one of these has moved (`tracks_version`).
        observe("track-list/count", 11, MPV_FORMAT_NONE);
        observe("aid", 12, MPV_FORMAT_NONE);
        observe("sid", 13, MPV_FORMAT_NONE);
        // Which decoder the open file got: logged, and shown on a TV. See `log_decoder`.
        observe("hwdec-current", kDecoderChanged, MPV_FORMAT_NONE);
        // The line on screen, for direct output, which draws no subtitles.
        observe("sub-text", kSubtitleChanged, MPV_FORMAT_STRING);
        // The same events in full, for the styled overlay; see `refresh_ass`.
        observe("sub-text/ass-full", kAssChanged, MPV_FORMAT_STRING);
        overlay_ = std::make_unique<AssOverlay>([this] {
            double position = 0.0;
            mpv_get_property(mpv_, "time-pos", MPV_FORMAT_DOUBLE, &position);
            return static_cast<int64_t>(position * 1000.0 + 0.5);
        });
        // Errors mpv reports about the file itself, rather than about the
        // request that opened it. Without these a failed demux is silent.
        // Warnings too, for logcat: what mpv complained about is the first thing
        // a playback report needs, and the viewer only ever sees one line.
        mpv_request_log_messages(mpv_, log_level);
        events_ = std::thread([this] { event_loop(); });
        renderer_ = std::thread([this] { render_loop(); });
    }

    ~Player() noexcept {
        // Destruction runs from JNI. Keep failures from std::thread primitives
        // inside C++, even on runtimes that report a join error.
        c_boundary([this] {
            running_.store(false);
            render_cv_.notify_all();
            if (mpv_) mpv_wakeup(mpv_);
        });
        c_boundary([this] { if (events_.joinable()) events_.join(); });
        c_boundary([this] { if (renderer_.joinable()) renderer_.join(); });
        c_boundary([this] { stop_fonts(); });
        // Before mpv goes: the overlay's thread reads the playback position.
        c_boundary([this] { overlay_.reset(); });
        c_boundary([this] { if (mpv_) mpv_terminate_destroy(mpv_); });
        c_boundary([this] { for (const uint64_t part : parts_) pstr_android_stream_release_unopened(part); });
        c_boundary([this] { release_surface_ref(nullptr); });
    }

    bool valid() const { return mpv_ != nullptr; }

    bool attach(JNIEnv *env, jobject surface) {
        if (!env || !surface) return false;
        {
            std::lock_guard surface_lock(surface_mutex_);
            release_surface_ref(env);
            surface_ref_ = env->NewGlobalRef(surface);
            if (direct_) {
                show_direct();
            } else {
                ANativeWindow *window = ANativeWindow_fromSurface(env, surface);
                if (!window) return false;
                hand_window(window, false);
            }
        }
        // Decoding comes back with the picture. mpv re-selects the track and
        // seeks the video to where the audio is.
        if (video_off_.exchange(false)) set_string("vid", "auto");
        return true;
    }

    /// Draw the current picture again, for a surface that changed size: while
    /// paused, mpv offers no new frame that would draw it.
    void redraw() {
        {
            std::lock_guard lock(render_mutex_);
            redraw_ = true;
        }
        render_cv_.notify_one();
    }

    void detach(JNIEnv *env) {
        {
            std::lock_guard surface_lock(surface_mutex_);
            if (direct_) {
                // mpv lets go of the Surface before its reference is deleted.
                set_string("vo", "null");
                set_wid(nullptr);
            } else {
                hand_window(nullptr, false);
            }
            release_surface_ref(env);
        }
        // No surface, nothing to show: stop decoding video rather than decode
        // every frame to throw it away. Audio plays on, and the next file loads
        // without video too until a surface is back. iOS does the same.
        if (!video_off_.exchange(true)) set_string("vid", "no");
    }

    /// The files the next file takes its ordered chapters from — an opening
    /// and an ending kept once beside every episode — as `pstr://` streams.
    /// Before `load`: mpv looks for them while it opens the file, and without
    /// them searches a directory a stream does not have. Empty for none.
    ///
    /// The last file's parts that mpv never opened are handed back here; the
    /// ones it did are released by their close, like any stream.
    void set_ordered_parts(std::vector<uint64_t> parts) {
        for (const uint64_t part : parts_) pstr_android_stream_release_unopened(part);
        parts_ = std::move(parts);
        if (!mpv_) return;
        std::string value;
        for (size_t i = 0; i < parts_.size(); ++i) {
            value += i == 0 ? "memory://" : "\n";
            value += "pstr://" + std::to_string(parts_[i]);
        }
        set_string("ordered-chapters-files", value);
    }

    bool load(JNIEnv *env, uint64_t handle, double start, const std::string &audio,
              const std::string &subtitle, bool subtitles,
              std::string hwdec) {
        if (!mpv_) return false;
        // Per file, before `loadfile`: a device whose decoder shows green
        // frames is fixed from the next episode without restarting the core.
        // The app picks the value (`VideoDecoder.mpvValue`); empty is software.
        if (hwdec.empty()) hwdec = "no";
#ifdef PSTR_DEBUG_KNOBS
        if (!debug_hwdec_.empty()) hwdec = debug_hwdec_;
#endif
        const bool direct = hwdec == kDirect;
        set_direct(env, direct);
        set_string("hwdec", direct ? "mediacodec" : hwdec.c_str());
        // No wait for a render context. It is created with the render thread and
        // needs no window, and a load that cannot get one plays audio anyway —
        // waiting for a surface here is what made background playback fail after
        // a five-second stall.
        //
        // Set even when empty: mpv keeps both across `loadfile`, so a file
        // with no language preference used to inherit the last one's.
        set_string("alang", audio);
        set_string("slang", subtitle);
        set_string("sid", subtitles ? "auto" : "no");
        // Where to start, before `loadfile`: mpv opens the file there instead of
        // reading the head and then seeking. Set every time, since mpv keeps it
        // for the next file.
        set_string("start", start > 0.0 ? std::to_string(start) : "none");
        // Retire the outgoing file's position, duration and end flag *before*
        // the new one loads. mpv only republishes them once it has demuxed
        // enough of the stream, and until then every reader would otherwise see
        // the last episode's clock under the new episode's name.
        {
            std::lock_guard lock(state_mutex_);
            const double volume = state_.volume;
            const bool muted = state_.muted;
            // `pause` is a property of the core, not of the file: mpv carries it
            // across `loadfile` unchanged and therefore never re-publishes it.
            // Resetting it to the struct's default would leave every reader
            // believing a playing file is paused for as long as it is open, and
            // every "play" they then send is a no-op against a core that never
            // paused — which is a play/pause button that does nothing.
            const bool paused = state_.paused;
            const int64_t generation = state_.generation + 1;
            state_ = PlaybackState{};
            state_.volume = volume;
            state_.muted = muted;
            state_.paused = paused;
            state_.generation = generation;
            state_.loading = true;
            error_.clear();
            for (const auto &subtitle : pending_subtitles_) released_.push_back(subtitle.handle);
            pending_subtitles_.clear();
        }
        flush_released();
        const std::string url = "pstr://" + std::to_string(handle);
        const char *command[] = {"loadfile", url.c_str(), nullptr};
        if (mpv_command(mpv_, command) < 0) {
            // Nothing was issued, so no START_FILE will arrive to clear this.
            std::lock_guard lock(state_mutex_);
            state_.loading = false;
            return false;
        }
        handle_.store(handle);
        return true;
    }

    /// Written through rather than left to the observer: the transport is drawn
    /// from this state, and a tap that only shows its effect on mpv's next
    /// property event reads as a button that missed.
    void pause(bool value) {
        set_flag("pause", value);
        std::lock_guard lock(state_mutex_);
        state_.paused = value;
    }
    void seek(double seconds) { set_double("time-pos", std::max(0.0, seconds)); }
    /// A jump of `seconds` from where mpv is, not from where the app last read.
    ///
    /// mpv merges a relative seek into one still queued, so held keys or fast
    /// taps add up to one jump instead of a seek per press, each cancelling the
    /// block the last one was fetching. Async: the caller is the UI thread, and
    /// a synchronous call waits on the core lock the demuxer holds through a
    /// fetch. `exact` lands on the frame; without it, on the nearest keyframe,
    /// which is what a held key wants while it is still moving.
    void seek_by(double seconds, bool exact) {
        const std::string amount = std::to_string(seconds);
        const char *command[] = {"seek", amount.c_str(), exact ? "relative+exact" : "relative+keyframes", nullptr};
        mpv_command_async(mpv_, 0, command);
    }
    void volume(double value) { set_double("volume", std::clamp(value, 0.0, 100.0)); }
    void speed(double value) { set_double("speed", std::clamp(value, 0.25, 4.0)); }
    void mute(bool value) { set_flag("mute", value); }
    /// Set one option by name, as text. False when mpv refuses it.
    bool set_option(const std::string &name, const std::string &value) {
        if (!mpv_) return false;
        const int status = mpv_set_property_string(mpv_, name.c_str(), value.c_str());
        if (status < 0) {
            __android_log_print(ANDROID_LOG_WARN, "pstr-mpv", "option %s=%s: %s", name.c_str(), value.c_str(), mpv_error_string(status));
        }
        if (name == "sub-ass-override") refresh_ass();
        return status >= 0;
    }
    void select_track(bool audio, int64_t id) {
        const char *property = audio ? "aid" : "sid";
        if (id <= 0) set_string(property, "no"); else mpv_set_property(mpv_, property, MPV_FORMAT_INT64, &id);
    }
    void stop() {
        if (!mpv_) return;
        const char *command[] = {"stop", nullptr};
        mpv_command(mpv_, command);
    }

    /// A subtitle file beside the file of load `generation`, added once mpv
    /// has that file loaded: an external track belongs to the file open at
    /// the time. Handed over for a file already replaced, it is released
    /// instead. `select` turns it on, but only when the file has no subtitle
    /// of its own playing.
    void add_subtitle(int64_t generation, Subtitle subtitle) {
        bool now = false;
        {
            std::lock_guard lock(state_mutex_);
            if (generation != state_.generation) {
                released_.push_back(subtitle.handle);
            } else if (loaded_generation_ == generation) {
                now = true;
            } else {
                pending_subtitles_.push_back(std::move(subtitle));
            }
        }
        flush_released();
        if (now) attach_subtitle(subtitle);
    }

    PlaybackState state() const {
        const bool waiting = pstr_android_stream_waiting(handle_.load());
        std::lock_guard lock(state_mutex_);
        PlaybackState state = state_;
        state.waiting = waiting && !state.loading;
        return state;
    }

    /// The pending error, consumed by reading it — once the file has failed.
    ///
    /// Held back until then: most of what mpv logs at error level is something
    /// it recovers from, and the file plays on. An ordered-chapters episode
    /// whose opening and ending are not beside it says "There are … seconds
    /// missing from the timeline!" and plays the episode without them; shown
    /// at once, that line sat over a playing episode as if it had failed. The
    /// same rule as iOS's `MpvPlayer.firstError`.
    std::string take_error() {
        std::lock_guard lock(state_mutex_);
        if (!state_.ended || state_.end_reason != EndReason::Failed) return {};
        return std::exchange(error_, std::string());
    }

    std::string tracks_json() const {
        if (!mpv_) return "[]";
        int64_t count = 0;
        if (mpv_get_property(mpv_, "track-list/count", MPV_FORMAT_INT64, &count) < 0) return "[]";
        std::string json = "[";
        for (int64_t i = 0; i < count; ++i) {
            const std::string base = "track-list/" + std::to_string(i) + "/";
            int64_t id = 0;
            char *type_raw = nullptr;
            char *lang_raw = nullptr;
            char *title_raw = nullptr;
            int selected = 0;
            int is_default = 0;
            int forced = 0;
            mpv_get_property(mpv_, (base + "id").c_str(), MPV_FORMAT_INT64, &id);
            mpv_get_property(mpv_, (base + "type").c_str(), MPV_FORMAT_STRING, &type_raw);
            MpvString type(type_raw);
            mpv_get_property(mpv_, (base + "lang").c_str(), MPV_FORMAT_STRING, &lang_raw);
            MpvString lang(lang_raw);
            mpv_get_property(mpv_, (base + "title").c_str(), MPV_FORMAT_STRING, &title_raw);
            MpvString title(title_raw);
            mpv_get_property(mpv_, (base + "selected").c_str(), MPV_FORMAT_FLAG, &selected);
            mpv_get_property(mpv_, (base + "default").c_str(), MPV_FORMAT_FLAG, &is_default);
            mpv_get_property(mpv_, (base + "forced").c_str(), MPV_FORMAT_FLAG, &forced);
            if (i) json += ',';
            json += "{\"id\":" + std::to_string(id) + ",\"type\":\"" + escape(type.get()) +
                    "\",\"language\":\"" + escape(lang.get()) + "\",\"title\":\"" +
                    escape(title.get()) + "\",\"selected\":" + (selected ? "true" : "false") +
                    ",\"default\":" + (is_default ? "true" : "false") +
                    ",\"forced\":" + (forced ? "true" : "false") + "}";
        }
        return json + ']';
    }

    /// The file's chapters, read one sub-property at a time like the tracks.
    /// What they *mean* is decided in Rust (`pstr_core::chapters`), so the
    /// desktop and this client offer the same skips.
    /// The open file's decoder line, as `log_decoder` last logged it. Empty
    /// until the file's first frame is decoded.
    std::string decoder() {
        std::lock_guard lock(state_mutex_);
        return shown_decoder_;
    }

    /// The subtitle line mpv would show now, for direct output to draw. Empty
    /// when there is none.
    std::string subtitle_text() {
        // Through OpenGL mpv draws the subtitles itself, also for a file that
        // left direct output (`leave_direct`).
        if (ass_shown_.load() || !direct_mode_.load()) return {};
        std::lock_guard lock(state_mutex_);
        return subtitle_text_;
    }

    /// The Surface above the video that styled subtitles are drawn into, on
    /// direct output. Null to let it go.
    void attach_subtitles(JNIEnv *env, jobject surface) {
        if (!overlay_) return;
        overlay_->set_window(surface ? ANativeWindow_fromSurface(env, surface) : nullptr);
    }

    std::string chapters_json() const {
        if (!mpv_) return "[]";
        int64_t count = 0;
        if (mpv_get_property(mpv_, "chapter-list/count", MPV_FORMAT_INT64, &count) < 0) return "[]";
        std::string json = "[";
        for (int64_t i = 0; i < count; ++i) {
            const std::string base = "chapter-list/" + std::to_string(i) + "/";
            char *title_raw = nullptr;
            double start = 0.0;
            mpv_get_property(mpv_, (base + "title").c_str(), MPV_FORMAT_STRING, &title_raw);
            MpvString title(title_raw);
            mpv_get_property(mpv_, (base + "time").c_str(), MPV_FORMAT_DOUBLE, &start);
            if (i) json += ',';
            json += "{\"index\":" + std::to_string(i) + ",\"title\":\"" + escape(title.get()) +
                    "\",\"start\":" + std::to_string(start) + '}';
        }
        return json + ']';
    }

  private:
    static constexpr uint64_t kDecoderChanged = 14;
    static constexpr uint64_t kSubtitleChanged = 16;
    static constexpr uint64_t kAssChanged = 17;
    static constexpr uint64_t kSubtitleTrackChanged = 13;

    /// Whether the overlay draws the subtitles, and with what header.
    ///
    /// It does on direct output, for an ASS or SSA track, unless the viewer
    /// restyles styled tracks too (`sub-ass-override=force`): their own style
    /// then wins, and that is the plain line the app draws. Everything else
    /// (SRT, WebVTT, bitmap subtitles) stays on the plain line as before.
    ///
    /// Called on the event thread when the track or file changes, and when
    /// the overlay is still waiting for a header that the decoder had not
    /// made yet; and from JNI when an option it depends on changes.
    void refresh_ass() {
        if (!overlay_ || !mpv_) return;
        const std::string codec = get_string("current-tracks/sub/codec");
        const bool styled = codec == "ass" || codec == "ssa";
        const bool wanted = direct_mode_.load() && styled && get_string("sub-ass-override") != "force";
        const std::string header = wanted ? get_string("sub-ass-extradata") : std::string();
        const bool shown = wanted && !header.empty();
        if (shown) {
            int64_t width = 0, height = 0;
            mpv_get_property(mpv_, "video-params/w", MPV_FORMAT_INT64, &width);
            mpv_get_property(mpv_, "video-params/h", MPV_FORMAT_INT64, &height);
            overlay_->set_video_size(static_cast<int>(width), static_cast<int>(height));
            overlay_->set_events(get_string("sub-text/ass-full"));
            read_fonts();
        }
        overlay_->set_header(header);
        overlay_->set_active(shown);
        ass_shown_.store(shown);
    }

    /// Have the overlay draw with the fonts attached to the open file.
    ///
    /// Styled subtitles come with their own fonts, and mpv does not say what
    /// is attached, so they are read from the file here, once per file, on a
    /// thread of their own. mpv has read them itself by now, which leaves most
    /// of it to the block cache.
    void read_fonts() {
        const std::string path = get_string("path");
        constexpr std::string_view scheme = "pstr://";
        uint64_t handle = 0;
        if (path.starts_with(scheme)) {
            std::from_chars(path.data() + scheme.size(), path.data() + path.size(), handle);
        }
        std::lock_guard lock(fonts_mutex_);
        if (handle == fonts_handle_) return;
        end_fonts_thread();
        fonts_handle_ = handle;
        overlay_->expect_fonts();
        fonts_thread_ = std::thread([overlay = overlay_.get(), handle] {
            yield_to_playback();
            std::vector<AssFont> fonts;
            const auto take = [](void *context, const char *name, const uint8_t *bytes, size_t size) {
                c_boundary([=] {
                    static_cast<std::vector<AssFont> *>(context)->push_back(
                        {name, std::string(reinterpret_cast<const char *>(bytes), size)});
                });
            };
            const bool all = handle && pstr_android_stream_fonts(handle, take, &fonts);
            __android_log_print(ANDROID_LOG_INFO, "pstr-ass", "%zu fonts from the file%s", fonts.size(),
                                all ? "" : ", not all could be read");
            c_boundary([&] { overlay->set_fonts(std::move(fonts)); });
        });
    }

    /// Under `fonts_mutex_`.
    void end_fonts_thread() {
        if (!fonts_thread_.joinable()) return;
        pstr_android_stream_fonts_cancel(fonts_handle_);
        fonts_thread_.join();
    }

    void stop_fonts() {
        std::lock_guard lock(fonts_mutex_);
        end_fonts_thread();
    }

    /// Direct output: MediaCodec decodes straight into the app's Surface
    /// (`vo=mediacodec_embed`), and no frame passes through OpenGL.
    ///
    /// For GPUs with OpenGL ES 2.0 only, such as the Mali-470 of many Android
    /// TVs. There mpv's renderer runs in a reduced mode that has no path for
    /// hardware-decoded 10-bit frames, so HEVC Main 10 fell back to software
    /// decoding (too slow for 1080p on such a box) and drew green. The cost:
    /// mpv draws neither subtitles nor its OSD here, so the app draws the
    /// subtitle text itself (`subtitle_text`).
    ///
    /// The render thread keeps its EGL context either way, but gives up the
    /// window: a Surface takes only one producer, and here that is MediaCodec.
    /// Called with `surface_mutex_` free; takes it.
    void set_direct(JNIEnv *env, bool direct) {
        std::lock_guard surface_lock(surface_mutex_);
        if (direct_ == direct) return;
        direct_ = direct;
        direct_mode_.store(direct);
        if (direct) {
            hand_window(nullptr, true);
            if (surface_ref_) show_direct();
            else set_string("vo", "null");
        } else {
            set_string("vo", "libmpv");
            set_wid(nullptr);
            if (surface_ref_ && env) {
                if (ANativeWindow *window = ANativeWindow_fromSurface(env, surface_ref_)) hand_window(window, false);
            }
        }
        __android_log_print(ANDROID_LOG_INFO, "pstr-mpv", "video output: %s", direct ? "direct (mediacodec_embed)" : "OpenGL (libmpv)");
    }

    /// Under `surface_mutex_`, with `surface_ref_` set.
    void show_direct() {
        set_wid(surface_ref_);
        set_string("vo", "mediacodec_embed");
    }

    /// mpv's `wid` on Android is a JNI global reference to the Surface.
    void set_wid(jobject surface) {
        int64_t wid = static_cast<int64_t>(reinterpret_cast<intptr_t>(surface));
        mpv_set_option(mpv_, "wid", MPV_FORMAT_INT64, &wid);
    }

    /// Under `surface_mutex_`. `env` is null only on destruction, from a
    /// thread that may not be attached to the VM: the reference then goes
    /// through the VM the library was loaded with.
    void release_surface_ref(JNIEnv *env) {
        if (!surface_ref_) return;
        if (!env && g_vm) {
            void *attached = nullptr;
            if (g_vm->GetEnv(&attached, JNI_VERSION_1_6) == JNI_OK) env = static_cast<JNIEnv *>(attached);
        }
        if (env) env->DeleteGlobalRef(surface_ref_);
        surface_ref_ = nullptr;
    }

    /// Give the render thread a window to draw into, or none. With `wait`,
    /// return only once it has let go of the old one (at most two seconds).
    void hand_window(ANativeWindow *window, bool wait) {
        uint64_t epoch = 0;
        {
            std::lock_guard lock(render_mutex_);
            if (pending_window_) ANativeWindow_release(pending_window_);
            pending_window_ = window;
            surface_changed_ = true;
            epoch = ++window_requested_;
        }
        render_cv_.notify_one();
        if (!wait) return;
        std::unique_lock lock(render_mutex_);
        window_applied_cv_.wait_for(lock, std::chrono::seconds(2), [&] { return window_applied_ >= epoch || !running_.load(); });
    }

#ifdef PSTR_DEBUG_KNOBS
    /// Debug builds only: mpv options from `debug.pstr.mpv.*` system properties.
    ///
    /// Named keys for the options that come up in every playback report, and
    /// `debug.pstr.mpv.extra` as `name=value,name=value` for anything else.
    /// `debug.pstr.mpv.log` is the level mpv's log reaches logcat at (`v`,
    /// `debug`), and `debug.pstr.mpv.stats` set to anything logs drops and the
    /// cache every ten seconds.
    void apply_debug_knobs() {
        for (const char *name : {"hwdec", "hwdec-codecs", "gpu-hwdec-interop", "demuxer-max-bytes",
                                 "demuxer-max-back-bytes", "vd-lavc-threads", "video-sync"}) {
            const std::string value = debug_knob(name);
            if (value.empty()) continue;
            option(name, value.c_str());
            __android_log_print(ANDROID_LOG_INFO, "pstr-mpv", "debug knob %s=%s", name, value.c_str());
        }
        debug_hwdec_ = debug_knob("hwdec");
        debug_log_level_ = debug_knob("log");
        debug_stats_ = !debug_knob("stats").empty();
        const std::string extra = debug_knob("extra");
        size_t start = 0;
        while (start < extra.size()) {
            size_t end = extra.find(',', start);
            if (end == std::string::npos) end = extra.size();
            const std::string pair = extra.substr(start, end - start);
            const size_t equals = pair.find('=');
            if (equals != std::string::npos) {
                const std::string name = pair.substr(0, equals), value = pair.substr(equals + 1);
                option(name.c_str(), value.c_str());
                __android_log_print(ANDROID_LOG_INFO, "pstr-mpv", "debug knob %s=%s", name.c_str(), value.c_str());
            }
            start = end + 1;
        }
    }

    /// Drops and cache, every ten seconds while a file is open.
    void log_stats() {
        const auto now = std::chrono::steady_clock::now();
        if (now - last_stats_ < std::chrono::seconds(10)) return;
        last_stats_ = now;
        int64_t frame_drops = 0, decoder_drops = 0, buffering = 0;
        double cached = 0;
        if (mpv_get_property(mpv_, "frame-drop-count", MPV_FORMAT_INT64, &frame_drops) < 0) return;
        mpv_get_property(mpv_, "decoder-frame-drop-count", MPV_FORMAT_INT64, &decoder_drops);
        mpv_get_property(mpv_, "demuxer-cache-duration", MPV_FORMAT_DOUBLE, &cached);
        mpv_get_property(mpv_, "cache-buffering-state", MPV_FORMAT_INT64, &buffering);
        __android_log_print(ANDROID_LOG_INFO, "pstr-mpv",
                            "stats: vo drops %lld, decoder drops %lld, cache %.1f s, buffering %lld%%",
                            static_cast<long long>(frame_drops), static_cast<long long>(decoder_drops), cached,
                            static_cast<long long>(buffering));
    }

    std::string debug_hwdec_;
    std::string debug_log_level_;
    bool debug_stats_ = false;
    std::chrono::steady_clock::time_point last_stats_{};
#endif

    std::string last_decoder_line_;
    /// `last_decoder_line_` for the app to show, under `state_mutex_`: the
    /// event thread writes it and the UI thread reads it.
    std::string shown_decoder_;

    std::string get_string(const char *name) {
        char *value = mpv_get_property_string(mpv_, name);
        if (!value) return {};
        std::string out(value);
        mpv_free(value);
        return out;
    }

    /// One line per decoder choice, in release builds too.
    ///
    /// Which decoder a file got, and in which mode, is the first thing a
    /// playback report needs, and mpv logs it only at verbose level. B80 took a
    /// phone restart to find because no line said `mediacodec-copy`.
    ///
    /// `hwdec-current` changes several times while MediaCodec starts, and again
    /// on every surface re-attach, so the line is only logged when it differs
    /// from the last one. A new file logs it again.
    void log_decoder() {
        const std::string codec = get_string("video-codec");
        if (codec.empty()) return;
        const std::string hwdec = get_string("hwdec-current");
        std::string format = get_string("video-params/hw-pixelformat");
        if (format.empty()) format = get_string("video-params/pixelformat");
        const std::string line = "video: " + codec + " " + get_string("video-params/w") + "x" +
                                 get_string("video-params/h") + " " + format + ", decoder " +
                                 (hwdec.empty() || hwdec == "no" ? "software" : hwdec);
        if (line != last_decoder_line_) {
            __android_log_print(ANDROID_LOG_INFO, "pstr-mpv", "%s", line.c_str());
            last_decoder_line_ = line;
            std::lock_guard lock(state_mutex_);
            shown_decoder_ = line;
        }
        guard_av1_copy(hwdec);
    }

    /// AV1 never decodes through MediaCodec's copy path: software instead.
    ///
    /// On a Pixel 6, 4K AV1 with `c2.google.av1.decoder` in copy mode
    /// (ByteBuffer output) loses one frame-sized buffer per frame below any
    /// process, about 250 MB/s at 24 fps. Within 20 seconds the phone is out of
    /// memory, the system server dies and the phone restarts, and the copy
    /// path also draws a green line along the bottom edge. mpv-android tracks
    /// the same leak as issue 1213. Zero-copy decoding of the same file has a
    /// flat footprint, so the copy path is only reached on a device whose
    /// zero-copy interop failed; dav1d plays the file there. See B80.
    void guard_av1_copy(const std::string &hwdec) {
        if (hwdec != "mediacodec-copy" || get_string("video-format") != "av1") return;
        __android_log_print(ANDROID_LOG_WARN, "pstr-mpv", "AV1 on the MediaCodec copy path leaks (B80), decoding in software");
        mpv_set_property_string(mpv_, "hwdec", "no");
    }

    void attach_subtitle(const Subtitle &subtitle) {
        bool showing = false;
        if (char *sid = mpv_get_property_string(mpv_, "sid")) {
            showing = std::strcmp(sid, "no") != 0;
            mpv_free(sid);
        }
        const std::string url = "pstr://" + std::to_string(subtitle.handle);
        std::vector<const char *> command{
            "sub-add", url.c_str(), subtitle.select && !showing ? "select" : "auto",
            subtitle.title.c_str()};
        if (!subtitle.language.empty()) command.push_back(subtitle.language.c_str());
        command.push_back(nullptr);
        // On failure mpv may never have opened it, so nothing will close it.
        // Releasing one it did open and close is a no-op.
        if (mpv_command(mpv_, command.data()) < 0) pstr_android_stream_release(subtitle.handle);
    }

    /// Release the subtitle streams queued under `state_mutex_`, outside it:
    /// a release runs Rust destructors, which must not run under a lock a
    /// reader of the state may be waiting on.
    void flush_released() {
        std::vector<uint64_t> handles;
        {
            std::lock_guard lock(state_mutex_);
            handles.swap(released_);
        }
        for (const uint64_t handle : handles) pstr_android_stream_release(handle);
    }

    struct MpvFree {
        void operator()(char *value) const noexcept { if (value) mpv_free(value); }
    };
    using MpvString = std::unique_ptr<char, MpvFree>;

    /// JSON-escape `text`, and re-encode it as Modified UTF-8.
    ///
    /// The result of this ends up in `NewStringUTF`, which does not take UTF-8:
    /// it takes Modified UTF-8, where a character outside the basic plane is a
    /// surrogate *pair* of three-byte sequences rather than one four-byte
    /// sequence. Handing it real UTF-8 renders an emoji in a track title as
    /// mojibake, and aborts the process under CheckJNI.
    ///
    /// Anything that is not well-formed UTF-8 is dropped rather than passed
    /// through, for the same reason: a truncated sequence is what CheckJNI
    /// rejects, and a track title is not worth a crash.
    static std::string escape(const char *text) {
        std::string out;
        if (!text) return out;
        const std::string_view input(text);
        for (size_t i = 0; i < input.size();) {
            const auto lead = static_cast<unsigned char>(input[i]);
            size_t length = 0;
            uint32_t code = 0;
            if (lead < 0x80) {
                length = 1;
                code = lead;
            } else if ((lead & 0xE0) == 0xC0) {
                length = 2;
                code = lead & 0x1Fu;
            } else if ((lead & 0xF0) == 0xE0) {
                length = 3;
                code = lead & 0x0Fu;
            } else if ((lead & 0xF8) == 0xF0) {
                length = 4;
                code = lead & 0x07u;
            } else {
                ++i; // A stray continuation or invalid lead byte.
                continue;
            }
            if (i + length > input.size()) break;
            bool valid = true;
            for (size_t k = 1; k < length; ++k) {
                const auto next = static_cast<unsigned char>(input[i + k]);
                if ((next & 0xC0) != 0x80) {
                    valid = false;
                    break;
                }
                code = (code << 6) | (next & 0x3Fu);
            }
            if (!valid) {
                ++i;
                continue;
            }
            i += length;

            if (code < 0x20) continue; // Control characters, including NUL.
            if (code == '"' || code == '\\') {
                out += '\\';
                out += static_cast<char>(code);
                continue;
            }
            if (code < 0x80) {
                out += static_cast<char>(code);
            } else if (code < 0x800) {
                out += static_cast<char>(0xC0 | (code >> 6));
                out += static_cast<char>(0x80 | (code & 0x3F));
            } else if (code < 0x10000) {
                append_three(out, code);
            } else {
                // The surrogate pair Modified UTF-8 wants, each half written as
                // its own three-byte sequence.
                const uint32_t rest = code - 0x10000;
                append_three(out, 0xD800 + (rest >> 10));
                append_three(out, 0xDC00 + (rest & 0x3FF));
            }
        }
        return out;
    }

    static void append_three(std::string &out, uint32_t code) {
        out += static_cast<char>(0xE0 | (code >> 12));
        out += static_cast<char>(0x80 | ((code >> 6) & 0x3F));
        out += static_cast<char>(0x80 | (code & 0x3F));
    }

    void option(const char *name, const char *value) { mpv_set_option_string(mpv_, name, value); }
    void observe(const char *name, uint64_t id, mpv_format format) { mpv_observe_property(mpv_, id, name, format); }
    void set_string(const char *name, const std::string &value) { mpv_set_property_string(mpv_, name, value.c_str()); }
    void set_double(const char *name, double value) { if (mpv_) mpv_set_property(mpv_, name, MPV_FORMAT_DOUBLE, &value); }
    void set_flag(const char *name, bool value) { int flag = value; if (mpv_) mpv_set_property(mpv_, name, MPV_FORMAT_FLAG, &flag); }

    void event_loop() {
        while (running_.load()) {
            mpv_event *event = mpv_wait_event(mpv_, 0.25);
#ifdef PSTR_DEBUG_KNOBS
            if (debug_stats_) log_stats();
#endif
            if (event->event_id == MPV_EVENT_NONE) continue;
            if (event->event_id == MPV_EVENT_SHUTDOWN) break;
            if (event->event_id == MPV_EVENT_FILE_LOADED) refresh_ass();
            if (event->event_id == MPV_EVENT_FILE_LOADED) {
                std::vector<Subtitle> ready;
                {
                    std::lock_guard lock(state_mutex_);
                    // Mid-load, this is the outgoing file finishing its load.
                    if (!state_.loading) {
                        loaded_generation_ = state_.generation;
                        state_.loaded = true;
                        ready.swap(pending_subtitles_);
                    }
                }
                for (const auto &subtitle : ready) attach_subtitle(subtitle);
            }
            if (event->event_id == MPV_EVENT_END_FILE) {
                const auto *end = static_cast<mpv_event_end_file *>(event->data);
                std::lock_guard lock(state_mutex_);
                // The end of the file `loadfile` is replacing, not of the one it
                // is loading. Reporting it would hand every reader an episode
                // that ended before it started.
                if (state_.loading) continue;
                state_.ended = true;
                state_.end_reason = end ? end_reason_of(end->reason) : EndReason::Other;
                if (state_.end_reason == EndReason::Eof && pstr_android_stream_failed(handle_.load())) {
                    state_.end_reason = EndReason::Failed;
                }
            } else if (event->event_id == MPV_EVENT_START_FILE) {
                last_decoder_line_.clear();
                std::lock_guard lock(state_mutex_);
                shown_decoder_.clear();
                state_.loading = false;
                state_.ended = false;
                state_.end_reason = EndReason::None;
            } else if (event->event_id == MPV_EVENT_SEEK) {
                std::lock_guard lock(state_mutex_);
                state_.seeking = true;
            } else if (event->event_id == MPV_EVENT_PLAYBACK_RESTART) {
                // The seek is *visibly* done here, not when it was issued.
                std::lock_guard lock(state_mutex_);
                state_.seeking = false;
            } else if (event->event_id == MPV_EVENT_LOG_MESSAGE) {
                record_log(*static_cast<mpv_event_log_message *>(event->data));
            } else if (event->event_id == MPV_EVENT_PROPERTY_CHANGE && event->reply_userdata == kDecoderChanged) {
                log_decoder();
            } else if (event->event_id == MPV_EVENT_PROPERTY_CHANGE && event->reply_userdata == kSubtitleChanged) {
                const auto &property = *static_cast<mpv_event_property *>(event->data);
                std::lock_guard lock(state_mutex_);
                if (property.format == MPV_FORMAT_STRING && property.data) {
                    const char *text = *static_cast<char **>(property.data);
                    subtitle_text_.assign(text ? text : "");
                } else {
                    subtitle_text_.clear();
                }
            } else if (event->event_id == MPV_EVENT_PROPERTY_CHANGE && event->reply_userdata == kAssChanged) {
                const auto &property = *static_cast<mpv_event_property *>(event->data);
                const char *text = property.format == MPV_FORMAT_STRING && property.data
                                       ? *static_cast<char **>(property.data)
                                       : nullptr;
                // A header the decoder had not made when the track was picked.
                if (direct_mode_.load() && !ass_shown_.load()) refresh_ass();
                if (ass_shown_.load() && overlay_) overlay_->set_events(text ? text : "");
            } else if (event->event_id == MPV_EVENT_PROPERTY_CHANGE) {
                if (event->reply_userdata == kSubtitleTrackChanged) refresh_ass();
                update_property(*static_cast<mpv_event_property *>(event->data));
            }
            if (direct_failed_.exchange(false)) leave_direct();
        }
        if (events_env_ && g_vm) g_vm->DetachCurrentThread();
    }

    /// Direct output for a file MediaCodec cannot decode: show it through
    /// OpenGL instead, for this file.
    ///
    /// `mediacodec_embed` takes only frames MediaCodec decoded into the
    /// Surface. A codec or profile the device has no decoder for (AV1 on most
    /// TV boxes) falls back to software, whose frames it cannot show: the
    /// video chain fails and the picture stays black while the audio plays.
    /// Through OpenGL the software frames show, as fast as the CPU decodes
    /// them, and the player's decoder line says software. The next file starts
    /// on direct output again.
    void leave_direct() {
        if (!events_env_ && g_vm) {
            JNIEnv *env = nullptr;
            if (g_vm->AttachCurrentThread(&env, nullptr) == JNI_OK) events_env_ = env;
        }
        if (!events_env_) return;
        __android_log_print(ANDROID_LOG_INFO, "pstr-mpv",
                            "no hardware decoder for this video; leaving direct output for this file");
        set_direct(events_env_, false);
        refresh_ass();
        // Pick the video track again, now that an output can take its frames.
        set_string("vid", "no");
        set_string("vid", "auto");
    }

    /// Keep the first error of the open file, not the last.
    ///
    /// A failure cascades — one unreadable header produces a dozen follow-on
    /// complaints — and the first line is the one that names the cause. Cleared
    /// by [take_error], which is how the UI consumes it.
    ///
    /// Only mpv's own errors. Everything libavcodec and libavformat complain
    /// about arrives under an `ffmpeg/…` prefix, and mpv is the thing that
    /// decides whether any of it mattered: a decoder that refuses to
    /// initialise is an error there and a fallback here, so surfacing those
    /// puts a dialog over a file that goes on to play perfectly. When one of
    /// them really is fatal mpv says so itself, under a prefix of its own.
    ///
    /// Nor the errors mpv logs about a file it goes on to play whole. A
    /// Matroska release that links its opening and ending from separate files
    /// ("ordered chapters") names parts mpv looks for beside the file — which a
    /// stream has none of — so it says it failed to find them and plays the
    /// episode without them.
    void record_log(const mpv_event_log_message &message) {
        if (!message.text) return;
        const int priority = message.log_level <= MPV_LOG_LEVEL_ERROR  ? ANDROID_LOG_ERROR
                             : message.log_level <= MPV_LOG_LEVEL_WARN ? ANDROID_LOG_WARN
                             : message.log_level <= MPV_LOG_LEVEL_INFO ? ANDROID_LOG_INFO
                                                                       : ANDROID_LOG_DEBUG;
        __android_log_print(priority,
                            "pstr-mpv", "%s: %s", message.prefix ? message.prefix : "", message.text);
        if (message.log_level > MPV_LOG_LEVEL_ERROR) return;
        if (message.prefix && !std::strncmp(message.prefix, "ffmpeg", 6)) return;
        // Direct output refusing software frames is handled, not reported:
        // see `leave_direct`.
        if (direct_mode_.load() && message.prefix &&
            (!std::strcmp(message.prefix, "vf") || !std::strcmp(message.prefix, "autoconvert") ||
             !std::strcmp(message.prefix, "cplayer"))) {
            if (std::strstr(message.text, "Could not initialize video chain")) {
                direct_failed_.store(true);
                return;
            }
            if (std::strstr(message.text, "conver") || std::strstr(message.text, "HW uploader")) return;
        }
        if (std::strstr(message.text, "ordered chapter")) return;
        std::lock_guard lock(state_mutex_);
        if (!error_.empty()) return;
        error_.assign(message.text);
        while (!error_.empty() && (error_.back() == '\n' || error_.back() == '\r')) error_.pop_back();
    }

    void update_property(const mpv_event_property &property) {
        if (property.format == MPV_FORMAT_NONE) {
            std::lock_guard lock(state_mutex_);
            ++state_.tracks_version;
            return;
        }
        if (!property.data) return;
        std::lock_guard lock(state_mutex_);
        // `volume`, `mute` and `pause` belong to the core and carry across a
        // load; the rest describe the open file, and a reading of them that
        // arrives mid-load is the outgoing episode's clock under the incoming
        // episode's name.
        if (!std::strcmp(property.name, "volume")) state_.volume = *static_cast<double *>(property.data);
        else if (!std::strcmp(property.name, "pause")) state_.paused = *static_cast<int *>(property.data);
        else if (!std::strcmp(property.name, "mute")) state_.muted = *static_cast<int *>(property.data);
        else if (state_.loading) return;
        else if (!std::strcmp(property.name, "time-pos")) state_.position = *static_cast<double *>(property.data);
        else if (!std::strcmp(property.name, "duration")) state_.duration = *static_cast<double *>(property.data);
        else if (!std::strcmp(property.name, "video-params/dw")) state_.video_width = static_cast<double>(*static_cast<int64_t *>(property.data));
        else if (!std::strcmp(property.name, "video-params/dh")) state_.video_height = static_cast<double>(*static_cast<int64_t *>(property.data));
        else if (!std::strcmp(property.name, "paused-for-cache")) state_.buffering = *static_cast<int *>(property.data);
        else if (!std::strcmp(property.name, "cache-buffering-state")) state_.cache_percent = static_cast<double>(*static_cast<int64_t *>(property.data));
        else if (!std::strcmp(property.name, "demuxer-cache-time")) state_.cached_until = *static_cast<double *>(property.data);
        else if (!std::strcmp(property.name, "container-fps")) state_.frame_rate = *static_cast<double *>(property.data);
    }

    static void render_update(void *opaque) noexcept {
        c_boundary([=] {
            auto *self = static_cast<Player *>(opaque);
            if (!self) return;
            self->frame_ready_.store(true);
            self->render_cv_.notify_one();
        });
    }

    /// Owns EGL and the mpv render context for the life of the player.
    ///
    /// Both are set up here rather than on the first surface attach, and neither
    /// depends on there being a window: a pbuffer is enough to make a context
    /// current, and `vo_libmpv` only needs *some* consumer. That is what makes
    /// audio playback with no surface — the screen off, the app backgrounded —
    /// structurally possible; before this, `load` waited five seconds for a
    /// render context that only a visible SurfaceView could ever create, and
    /// then failed.
    void render_loop() {
        EGLDisplay display = EGL_NO_DISPLAY;
        EGLContext context = EGL_NO_CONTEXT;
        EGLSurface surface = EGL_NO_SURFACE;
        EGLSurface pbuffer = EGL_NO_SURFACE;
        EGLConfig config = nullptr;
        ANativeWindow *window = nullptr;
        if (initialize_egl(display, context, config, pbuffer)) initialize_renderer();
        while (running_.load()) {
            std::unique_lock lock(render_mutex_);
            render_cv_.wait(lock, [this] { return !running_.load() || surface_changed_ || redraw_ || frame_ready_.load(); });
            if (!running_.load()) break;
            bool redraw = std::exchange(redraw_, false);
            if (surface_changed_) {
                surface_changed_ = false;
                if (surface != EGL_NO_SURFACE) { eglMakeCurrent(display, pbuffer, pbuffer, context); eglDestroySurface(display, surface); surface = EGL_NO_SURFACE; }
                if (window) ANativeWindow_release(window);
                window = pending_window_;
                pending_window_ = nullptr;
                if (window && display == EGL_NO_DISPLAY) {
                    // EGL failed at startup and playback is audio-only. Keep the
                    // window rather than the surface: nothing here can retry.
                    ANativeWindow_release(window);
                    window = nullptr;
                }
                if (window) {
                    surface = eglCreateWindowSurface(display, config, window, nullptr);
                    eglMakeCurrent(display, surface, surface, context);
                    // A new surface starts empty, and a paused file sends no
                    // frame that would fill it.
                    redraw = true;
                }
                window_applied_ = window_requested_;
                window_applied_cv_.notify_all();
            }
            const bool draw = frame_ready_.exchange(false);
            lock.unlock();
            // With no window there is still a frame to consume. `vo_libmpv`
            // expects its host to keep draining, and a video thread with no
            // consumer stalls — which is why video came back out of sync with
            // audio after the screen had been off.
            if (draw && surface == EGL_NO_SURFACE && render_) {
                eglMakeCurrent(display, pbuffer, pbuffer, context);
                if (mpv_render_context_update(render_) & MPV_RENDER_UPDATE_FRAME) {
                    int skip = 1;
                    mpv_render_param params[] = {{MPV_RENDER_PARAM_SKIP_RENDERING, &skip}, {MPV_RENDER_PARAM_INVALID, nullptr}};
                    mpv_render_context_render(render_, params);
                }
            }
            if ((draw || redraw) && surface != EGL_NO_SURFACE && render_) {
                eglMakeCurrent(display, surface, surface, context);
                if ((mpv_render_context_update(render_) & MPV_RENDER_UPDATE_FRAME) || redraw) {
                    EGLint width = 0, height = 0;
                    eglQuerySurface(display, surface, EGL_WIDTH, &width);
                    eglQuerySurface(display, surface, EGL_HEIGHT, &height);
                    mpv_opengl_fbo fbo{0, width, height, 0};
                    int flip = 1;
                    mpv_render_param params[] = {{MPV_RENDER_PARAM_OPENGL_FBO, &fbo}, {MPV_RENDER_PARAM_FLIP_Y, &flip}, {MPV_RENDER_PARAM_INVALID, nullptr}};
                    mpv_render_context_render(render_, params);
                    eglSwapBuffers(display, surface);
                }
            }
        }
        if (render_) {
            eglMakeCurrent(display, surface != EGL_NO_SURFACE ? surface : pbuffer, surface != EGL_NO_SURFACE ? surface : pbuffer, context);
            mpv_render_context_set_update_callback(render_, nullptr, nullptr);
            mpv_render_context_free(render_);
            render_ = nullptr;
        }
        if (surface != EGL_NO_SURFACE) eglDestroySurface(display, surface);
        if (pbuffer != EGL_NO_SURFACE) eglDestroySurface(display, pbuffer);
        if (context != EGL_NO_CONTEXT) eglDestroyContext(display, context);
        if (display != EGL_NO_DISPLAY) eglTerminate(display);
        if (window) ANativeWindow_release(window);
        std::lock_guard lock(render_mutex_);
        if (pending_window_) { ANativeWindow_release(pending_window_); pending_window_ = nullptr; }
    }

    /// All of EGL, or none of it.
    ///
    /// Leaving a display initialised behind a failed context is what made a
    /// partial failure permanent: the retry guard is "is there a display", so a
    /// half-built state reads as success forever and every later attach uses an
    /// uninitialised config and `EGL_NO_CONTEXT`. Unwinding here keeps the guard
    /// honest, and `eglGetError` says which step failed instead of leaving a
    /// black screen with nothing in the log.
    bool initialize_egl(EGLDisplay &display, EGLContext &context, EGLConfig &config, EGLSurface &pbuffer) {
        const auto fail = [&](const char *step) {
            __android_log_print(ANDROID_LOG_ERROR, "pstr-mpv", "%s failed: 0x%04x", step, eglGetError());
            if (pbuffer != EGL_NO_SURFACE) eglDestroySurface(display, pbuffer);
            if (context != EGL_NO_CONTEXT) eglDestroyContext(display, context);
            if (display != EGL_NO_DISPLAY) eglTerminate(display);
            display = EGL_NO_DISPLAY;
            context = EGL_NO_CONTEXT;
            pbuffer = EGL_NO_SURFACE;
            config = nullptr;
            return false;
        };
        display = eglGetDisplay(EGL_DEFAULT_DISPLAY);
        if (display == EGL_NO_DISPLAY) return fail("eglGetDisplay");
        if (!eglInitialize(display, nullptr, nullptr)) return fail("eglInitialize");
        const EGLint attributes[] = {EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_SURFACE_TYPE, EGL_WINDOW_BIT | EGL_PBUFFER_BIT, EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_NONE};
        EGLint count = 0;
        if (!eglChooseConfig(display, attributes, &config, 1, &count) || count == 0) return fail("eglChooseConfig");
        const EGLint context_attributes[] = {EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE};
        context = eglCreateContext(display, config, EGL_NO_CONTEXT, context_attributes);
        if (context == EGL_NO_CONTEXT) return fail("eglCreateContext");
        const EGLint pbuffer_attributes[] = {EGL_WIDTH, 1, EGL_HEIGHT, 1, EGL_NONE};
        pbuffer = eglCreatePbufferSurface(display, config, pbuffer_attributes);
        if (pbuffer == EGL_NO_SURFACE) return fail("eglCreatePbufferSurface");
        if (!eglMakeCurrent(display, pbuffer, pbuffer, context)) return fail("eglMakeCurrent");
        return true;
    }

    void initialize_renderer() {
        if (render_ || !mpv_) return;
        mpv_opengl_init_params gl{resolve_gl, nullptr};
        const char *api = MPV_RENDER_API_TYPE_OPENGL;
        mpv_render_param params[] = {{MPV_RENDER_PARAM_API_TYPE, const_cast<char *>(api)}, {MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, &gl}, {MPV_RENDER_PARAM_INVALID, nullptr}};
        if (mpv_render_context_create(&render_, mpv_, params) >= 0) {
            mpv_render_context_set_update_callback(render_, render_update, this);
            render_cv_.notify_all();
        }
    }

    mpv_handle *mpv_ = nullptr;
    mpv_render_context *render_ = nullptr;
    std::atomic<bool> running_{true};
    std::thread events_;
    std::thread renderer_;
    mutable std::mutex state_mutex_;
    PlaybackState state_;
    /// The first error mpv logged about the open file, until it is consumed.
    std::string error_;
    std::mutex render_mutex_;
    std::condition_variable render_cv_;
    ANativeWindow *pending_window_ = nullptr;
    bool surface_changed_ = false;
    /// Draw the current picture once more, under `render_mutex_`.
    bool redraw_ = false;
    std::atomic<bool> frame_ready_{false};
    /// `hand_window` requests, and the last one the render thread applied,
    /// both under `render_mutex_`.
    uint64_t window_requested_ = 0;
    uint64_t window_applied_ = 0;
    std::condition_variable window_applied_cv_;
    /// Guards `surface_ref_` and `direct_`, and orders attach, detach and a
    /// change of output against each other. Taken before `render_mutex_`.
    std::mutex surface_mutex_;
    /// A global reference to the app's Surface while one is attached.
    jobject surface_ref_ = nullptr;
    /// Video goes out through `vo=mediacodec_embed`; see `set_direct`.
    bool direct_ = false;
    /// The subtitle line on screen, under `state_mutex_`.
    std::string subtitle_text_;
    /// `direct_`, readable without `surface_mutex_`.
    std::atomic<bool> direct_mode_{false};
    /// The stream of the file loaded last.
    std::atomic<uint64_t> handle_{0};
    /// Styled subtitles for direct output; see `refresh_ass`.
    std::unique_ptr<AssOverlay> overlay_;
    /// Guards the two below: tracks change on the event thread, options from JNI.
    std::mutex fonts_mutex_;
    std::thread fonts_thread_;
    /// The stream whose fonts the overlay has or is getting. 0 for none.
    uint64_t fonts_handle_ = 0;
    /// The overlay draws this track's subtitles, so the plain line is not.
    std::atomic<bool> ass_shown_{false};
    /// The video chain failed on direct output; see `leave_direct`.
    std::atomic<bool> direct_failed_{false};
    /// The event thread's JNI environment, once `leave_direct` attached it.
    JNIEnv *events_env_ = nullptr;
    /// `vid` is `no` because there is no surface to show it on.
    std::atomic<bool> video_off_{false};
    /// The load generation whose file mpv has loaded, under `state_mutex_`.
    int64_t loaded_generation_ = -1;
    /// Subtitles handed over before their file loaded, under `state_mutex_`.
    std::vector<Subtitle> pending_subtitles_;
    /// Streams to release once `state_mutex_` is let go.
    std::vector<uint64_t> released_;
    /// The ordered-chapters parts offered with the last load. Only touched by
    /// `set_ordered_parts`, from the thread that loads, and on destruction.
    std::vector<uint64_t> parts_;
};

Player *from(jlong handle) { return reinterpret_cast<Player *>(handle); }
jstring string(JNIEnv *env, const std::string &value) { return env->NewStringUTF(value.c_str()); }

class UtfChars {
  public:
    UtfChars(JNIEnv *env, jstring value) noexcept
        : env_(env), value_(value), characters_(env->GetStringUTFChars(value, nullptr)) {}
    ~UtfChars() noexcept {
        if (characters_) env_->ReleaseStringUTFChars(value_, characters_);
    }
    UtfChars(const UtfChars &) = delete;
    UtfChars &operator=(const UtfChars &) = delete;
    const char *get() const noexcept { return characters_; }

  private:
    JNIEnv *env_;
    jstring value_;
    const char *characters_;
};

bool utf8(JNIEnv *env, jstring value, std::string &result) {
    if (!value) return true;
    UtfChars characters(env, value);
    if (!characters.get()) return false; // An exception, normally OOM, is pending.
    result.assign(characters.get());
    return !env->ExceptionCheck();
}

void reject_null_surface(JNIEnv *env) noexcept {
    c_boundary([=] {
        jclass type = env->FindClass("java/lang/IllegalArgumentException");
        if (!type) return;
        env->ThrowNew(type, "surface must not be null");
        // FindClass hands back a local reference, and this is called from a
        // long-lived attached thread where the frame is not popped for us.
        env->DeleteLocalRef(type);
    });
}

} // namespace

/// FFmpeg's MediaCodec decoders call into Android's Java API, and they can only
/// reach it through a JavaVM handed to them explicitly — there is no way for
/// them to discover one. Without this, every hardware decoder fails to open
/// with "hevc_mediacodec: No Java virtual machine has been registered" and
/// playback falls back to software decoding, which on a phone means a hot
/// device and dropped frames on anything above 1080p.
///
/// mpv-android's own JNI layer does this in its `create` entry point; this
/// library replaces that layer, so the registration has to happen here. The
/// loader calls this once per process before any native method, which is
/// earlier than any decoder can run.
extern "C" JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *vm, void *) {
    g_vm = vm;
    av_jni_set_java_vm(vm, nullptr);
    return JNI_VERSION_1_6;
}

extern "C" JNIEXPORT jlong JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeCreate(JNIEnv *, jclass, jlong demuxer_bytes) noexcept {
    return c_boundary<jlong>(0, [=] {
        auto player = std::make_unique<Player>(demuxer_bytes);
        return player->valid() ? reinterpret_cast<jlong>(player.release()) : 0;
    });
}
extern "C" JNIEXPORT void JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeDestroy(JNIEnv *, jobject, jlong handle) noexcept {
    c_boundary([=] { delete from(handle); });
}
extern "C" JNIEXPORT void JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeAttachSurface(JNIEnv *env, jobject, jlong handle, jobject surface) noexcept {
    c_boundary([=] {
        if (!surface) { reject_null_surface(env); return; }
        if (auto *p = from(handle)) p->attach(env, surface);
    });
}
extern "C" JNIEXPORT void JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeDetachSurface(JNIEnv *env, jobject, jlong handle) noexcept {
    c_boundary([=] { if (auto *p = from(handle)) p->detach(env); });
}
extern "C" JNIEXPORT void JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeAttachSubtitleSurface(JNIEnv *env, jobject, jlong handle, jobject surface) noexcept {
    c_boundary([=] { if (auto *p = from(handle)) p->attach_subtitles(env, surface); });
}
extern "C" JNIEXPORT void JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeRedraw(JNIEnv *, jobject, jlong handle) noexcept {
    c_boundary([=] { if (auto *p = from(handle)) p->redraw(); });
}
extern "C" JNIEXPORT jboolean JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeLoad(JNIEnv *env, jobject, jlong handle, jlong stream, jdouble start, jstring audio, jstring subtitle, jboolean subtitles, jstring hwdec) noexcept {
    return c_boundary<jboolean>(JNI_FALSE, [=] {
        std::string audio_text;
        std::string subtitle_text;
        std::string hwdec_text;
        if (!utf8(env, audio, audio_text) || !utf8(env, subtitle, subtitle_text) || !utf8(env, hwdec, hwdec_text)) {
            return jboolean{JNI_FALSE};
        }
        auto *p = from(handle);
        return static_cast<jboolean>(
            p && p->load(env, static_cast<uint64_t>(stream), start, audio_text,
                         subtitle_text, subtitles == JNI_TRUE,
                         std::move(hwdec_text))
                ? JNI_TRUE
                : JNI_FALSE);
    });
}
extern "C" JNIEXPORT void JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeSetOrderedParts(JNIEnv *env, jobject, jlong handle, jlongArray parts) noexcept {
    c_boundary([=] {
        std::vector<uint64_t> handles;
        if (parts) {
            const jsize count = env->GetArrayLength(parts);
            std::vector<jlong> values(static_cast<size_t>(count));
            if (count > 0) env->GetLongArrayRegion(parts, 0, count, values.data());
            for (const jlong value : values) handles.push_back(static_cast<uint64_t>(value));
        }
        if (auto *p = from(handle)) {
            p->set_ordered_parts(std::move(handles));
        } else {
            for (const uint64_t part : handles) pstr_android_stream_release_unopened(part);
        }
    });
}
extern "C" JNIEXPORT void JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeAddSubtitle(JNIEnv *env, jobject, jlong handle, jlong generation, jlong stream, jstring title, jstring language, jboolean select) noexcept {
    c_boundary([=] {
        Subtitle subtitle{static_cast<uint64_t>(stream), {}, {}, select == JNI_TRUE};
        auto *p = from(handle);
        if (!p || !utf8(env, title, subtitle.title) || !utf8(env, language, subtitle.language)) {
            pstr_android_stream_release(subtitle.handle);
            return;
        }
        p->add_subtitle(generation, std::move(subtitle));
    });
}
extern "C" JNIEXPORT jboolean JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeSetOption(JNIEnv *env, jobject, jlong h, jstring name, jstring value) noexcept {
    return c_boundary<jboolean>(JNI_FALSE, [=] {
        std::string name_text, value_text;
        auto *p = from(h);
        if (!p || !utf8(env, name, name_text) || !utf8(env, value, value_text)) return JNI_FALSE;
        return p->set_option(name_text, value_text) ? JNI_TRUE : JNI_FALSE;
    });
}
extern "C" JNIEXPORT void JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativePause(JNIEnv *, jobject, jlong h, jboolean value) noexcept {
    c_boundary([=] { if (auto *p = from(h)) p->pause(value == JNI_TRUE); });
}
extern "C" JNIEXPORT void JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeSeekBy(JNIEnv *, jobject, jlong h, jdouble seconds, jboolean exact) noexcept {
    c_boundary([=] { if (auto *p = from(h)) p->seek_by(seconds, exact != JNI_FALSE); });
}
extern "C" JNIEXPORT void JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeSeek(JNIEnv *, jobject, jlong h, jdouble value) noexcept {
    c_boundary([=] { if (auto *p = from(h)) p->seek(value); });
}
extern "C" JNIEXPORT void JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeVolume(JNIEnv *, jobject, jlong h, jdouble value) noexcept {
    c_boundary([=] { if (auto *p = from(h)) p->volume(value); });
}
extern "C" JNIEXPORT void JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeSpeed(JNIEnv *, jobject, jlong h, jdouble value) noexcept {
    c_boundary([=] { if (auto *p = from(h)) p->speed(value); });
}
extern "C" JNIEXPORT void JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeMute(JNIEnv *, jobject, jlong h, jboolean value) noexcept {
    c_boundary([=] { if (auto *p = from(h)) p->mute(value == JNI_TRUE); });
}
extern "C" JNIEXPORT void JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeSelectTrack(JNIEnv *, jobject, jlong h, jboolean audio, jlong id) noexcept {
    c_boundary([=] { if (auto *p = from(h)) p->select_track(audio == JNI_TRUE, id); });
}
extern "C" JNIEXPORT void JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeStop(JNIEnv *, jobject, jlong h) noexcept {
    c_boundary([=] { if (auto *p = from(h)) p->stop(); });
}
extern "C" JNIEXPORT jdoubleArray JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeState(JNIEnv *env, jobject, jlong h) noexcept {
    return c_boundary<jdoubleArray>(nullptr, [=] {
        const auto state = from(h) ? from(h)->state() : PlaybackState{};
        const jdouble values[] = {state.position, state.duration, state.volume,
                                  state.paused ? 1.0 : 0.0, state.muted ? 1.0 : 0.0,
                                  state.ended ? 1.0 : 0.0,
                                  static_cast<jdouble>(state.generation),
                                  state.video_width, state.video_height,
                                  static_cast<jdouble>(state.end_reason),
                                  state.buffering ? 1.0 : 0.0, state.cache_percent,
                                  state.seeking ? 1.0 : 0.0, state.cached_until,
                                  state.loaded ? 1.0 : 0.0,
                                  static_cast<jdouble>(state.tracks_version),
                                  state.frame_rate,
                                  state.waiting ? 1.0 : 0.0};
        constexpr jsize kFields = 18;
        jdoubleArray result = env->NewDoubleArray(kFields);
        if (!result) return static_cast<jdoubleArray>(nullptr);
        env->SetDoubleArrayRegion(result, 0, kFields, values);
        if (env->ExceptionCheck()) return static_cast<jdoubleArray>(nullptr);
        return result;
    });
}
extern "C" JNIEXPORT jstring JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeTakeError(JNIEnv *env, jobject, jlong h) noexcept {
    return c_boundary<jstring>(nullptr, [=]() -> jstring {
        auto *player = from(h);
        if (!player) return nullptr;
        const std::string error = player->take_error();
        return error.empty() ? nullptr : string(env, error);
    });
}
extern "C" JNIEXPORT jstring JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeTracks(JNIEnv *env, jobject, jlong h) noexcept {
    return c_boundary<jstring>(nullptr, [=] {
        return string(env, from(h) ? from(h)->tracks_json() : "[]");
    });
}
extern "C" JNIEXPORT jstring JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeChapters(JNIEnv *env, jobject, jlong h) noexcept {
    return c_boundary<jstring>(nullptr, [=] {
        return string(env, from(h) ? from(h)->chapters_json() : "[]");
    });
}
extern "C" JNIEXPORT jstring JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeDecoder(JNIEnv *env, jobject, jlong h) noexcept {
    return c_boundary<jstring>(nullptr, [=] {
        return string(env, from(h) ? from(h)->decoder() : "");
    });
}
extern "C" JNIEXPORT jstring JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_nativeSubtitleText(JNIEnv *env, jobject, jlong h) noexcept {
    return c_boundary<jstring>(nullptr, [=] {
        return string(env, from(h) ? from(h)->subtitle_text() : "");
    });
}
extern "C" JNIEXPORT void JNICALL Java_io_narl_protonstream_playback_NativeMpvHost_pstrAndroidStreamRelease(JNIEnv *, jobject, jlong handle) noexcept {
    c_boundary([=] { pstr_android_stream_release(static_cast<uint64_t>(handle)); });
}

/// One frame of the published stream `handle`, as its width, its height and then
/// its pixels, 0xAARRGGBB. Null for a video that has none, and an exception when
/// that could not be found out.
extern "C" JNIEXPORT jintArray JNICALL Java_io_narl_protonstream_native_MpvFrameGrabber_nativeGrab(JNIEnv *env, jobject, jlong handle, jdoubleArray at) noexcept {
    return c_boundary<jintArray>(nullptr, [=]() -> jintArray {
        std::vector<double> fractions(static_cast<size_t>(env->GetArrayLength(at)));
        env->GetDoubleArrayRegion(at, 0, static_cast<jsize>(fractions.size()), fractions.data());
        const std::string uri = std::string(kProtocol) + "://" + std::to_string(static_cast<uint64_t>(handle));
        const auto prepare = [](void *mpv) noexcept -> int32_t {
            return mpv_stream_cb_add_ro(static_cast<mpv_handle *>(mpv), kProtocol, nullptr, stream_open) >= 0;
        };
        pstr_frame frame{};
        const int32_t found = pstr_frame_grab(uri.c_str(), prepare, fractions.data(), fractions.size(), &frame);
        const std::unique_ptr<pstr_frame, decltype(&pstr_frame_free)> owned(&frame, pstr_frame_free);
        if (found < 0) {
            if (jclass failure = env->FindClass("java/io/IOException")) {
                env->ThrowNew(failure, "the video could not be read for a picture");
            }
            return nullptr;
        }
        if (found == 0) return nullptr;
        const size_t count = static_cast<size_t>(frame.width) * static_cast<size_t>(frame.height);
        std::vector<jint> packed(count + 2);
        packed[0] = frame.width;
        packed[1] = frame.height;
        for (size_t i = 0; i < count; ++i) {
            const uint8_t *pixel = frame.pixels + i * 4;
            packed[i + 2] = static_cast<jint>(0xFF000000U | static_cast<uint32_t>(pixel[0]) << 16U |
                                              static_cast<uint32_t>(pixel[1]) << 8U | pixel[2]);
        }
        jintArray result = env->NewIntArray(static_cast<jsize>(packed.size()));
        if (result) env->SetIntArrayRegion(result, 0, static_cast<jsize>(packed.size()), packed.data());
        return result;
    });
}
