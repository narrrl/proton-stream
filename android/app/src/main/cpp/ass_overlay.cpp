#include "ass_overlay.h"

#include <android/log.h>
#include <ass/ass.h>

#include <algorithm>
#include <chrono>
#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <sys/resource.h>
#include <unistd.h>

namespace {

/// The field order of the `Dialogue:` lines `sub-text/ass-full` produces.
/// Set on every track whatever its header says, so they always parse.
constexpr const char *kEventFormat =
    "Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text";

/// A font every Android has, for text whose font is not on the device.
constexpr const char *kDefaultFont = "/system/fonts/Roboto-Regular.ttf";

/// The widest buffer drawn. The compositor scales it up to the Surface;
/// subtitles need no more, and a weak TV box fills and blends a 1280-wide
/// buffer at a third of the cost of a 1920-wide one.
constexpr int kMaxBufferWidth = 1280;

/// How often animated subtitles (fades, moves, karaoke) are redrawn.
constexpr auto kFrameInterval = std::chrono::milliseconds(33);

/// How long subtitles wait for the file's own fonts.
constexpr auto kFontsPatience = std::chrono::seconds(4);

void log_libass(int level, const char *format, va_list args, void *) {
    // 0 fatal, 1 error, 2 warning; the rest is libass talking to itself.
    if (level > 2) return;
    char line[512];
    std::vsnprintf(line, sizeof line, format, args);
    __android_log_print(level < 2 ? ANDROID_LOG_ERROR : ANDROID_LOG_WARN, "pstr-ass", "%s", line);
}

/// Blend one libass image into a premultiplied RGBA_8888 buffer.
void blend(const ANativeWindow_Buffer &buffer, const ASS_Image &image) {
    const uint32_t color = image.color;
    const uint32_t opacity = 255 - (color & 0xff);
    if (opacity == 0) return;
    const uint32_t red = color >> 24, green = (color >> 16) & 0xff, blue = (color >> 8) & 0xff;

    const int x0 = std::max(image.dst_x, 0);
    const int y0 = std::max(image.dst_y, 0);
    const int x1 = std::min(image.dst_x + image.w, buffer.width);
    const int y1 = std::min(image.dst_y + image.h, buffer.height);
    auto *bits = static_cast<uint8_t *>(buffer.bits);
    for (int y = y0; y < y1; ++y) {
        const uint8_t *mask = image.bitmap + (y - image.dst_y) * image.stride;
        uint8_t *row = bits + static_cast<size_t>(y) * buffer.stride * 4;
        for (int x = x0; x < x1; ++x) {
            const uint32_t coverage = mask[x - image.dst_x];
            if (!coverage) continue;
            const uint32_t alpha = (coverage * opacity + 127) / 255;
            const uint32_t keep = 255 - alpha;
            uint8_t *pixel = row + x * 4;
            pixel[0] = static_cast<uint8_t>((red * alpha + pixel[0] * keep + 127) / 255);
            pixel[1] = static_cast<uint8_t>((green * alpha + pixel[1] * keep + 127) / 255);
            pixel[2] = static_cast<uint8_t>((blue * alpha + pixel[2] * keep + 127) / 255);
            pixel[3] = static_cast<uint8_t>(alpha + (pixel[3] * keep + 127) / 255);
        }
    }
}

void clear(const ANativeWindow_Buffer &buffer) {
    auto *bits = static_cast<uint8_t *>(buffer.bits);
    for (int y = 0; y < buffer.height; ++y) {
        std::memset(bits + static_cast<size_t>(y) * buffer.stride * 4, 0, static_cast<size_t>(buffer.width) * 4);
    }
}

/// The events mpv says are on screen, kept as libass events.
///
/// mpv gives the whole set each time it changes. An event that stays keeps its
/// libass event: libass remembers there where it put the line, and one made
/// anew would jump when a line beside it ends.
class Events {
  public:
    /// Take over what mpv sent: one `Dialogue:` line per event.
    void update(ASS_Track *track, const std::string &text) {
        std::vector<std::string> wanted;
        for (size_t at = 0; at < text.size();) {
            const size_t end = std::min(text.find('\n', at), text.size());
            if (text.compare(at, 9, "Dialogue:") == 0) wanted.push_back(text.substr(at, end - at));
            at = end + 1;
        }

        // Which event of the track each wanted line already has.
        std::vector<bool> stays(lines_.size(), false);
        std::vector<bool> have(wanted.size(), false);
        for (size_t i = 0; i < wanted.size(); ++i) {
            const size_t hash = std::hash<std::string>{}(wanted[i]);
            for (size_t k = 0; k < lines_.size(); ++k) {
                // The hash first: a busy sign is hundreds of lines that differ
                // only near their end, all replaced with every video frame.
                if (stays[k] || lines_[k].hash != hash || lines_[k].text != wanted[i]) continue;
                stays[k] = have[i] = true;
                lines_[k].order = static_cast<int>(i);
                break;
            }
        }
        for (size_t k = lines_.size(); k-- > 0;) {
            if (stays[k]) continue;
            const int event = static_cast<int>(k);
            ass_free_event(track, event);
            std::memmove(track->events + event, track->events + event + 1,
                         sizeof(ASS_Event) * static_cast<size_t>(track->n_events - event - 1));
            --track->n_events;
            lines_.erase(lines_.begin() + event);
        }
        for (size_t i = 0; i < wanted.size(); ++i) {
            if (have[i]) continue;
            const std::string line = wanted[i] + '\n';
            const int before = track->n_events;
            ass_process_data(track, line.data(), static_cast<int>(line.size()));
            if (track->n_events != before + 1) continue;
            const size_t hash = std::hash<std::string>{}(wanted[i]);
            lines_.push_back({std::move(wanted[i]), hash, static_cast<int>(i)});
        }
        // Drawn in the order mpv has them, whenever each one came.
        for (size_t k = 0; k < lines_.size(); ++k) track->events[k].ReadOrder = lines_[k].order;
    }

    /// The track these belonged to is gone.
    void forget() { lines_.clear(); }

    /// The time to draw at: `now`, held to when all the events show.
    ///
    /// mpv alone says when an event goes. Its word for that comes a moment
    /// after the clock has passed the event's end, and the next event comes
    /// with it. Going by the clock left the screen empty in between, which a
    /// sign made of one event per video frame turned into a flicker.
    static int64_t shown_at(const ASS_Track *track, int64_t now) {
        int64_t first = INT64_MIN, last = INT64_MAX;
        for (int i = 0; i < track->n_events; ++i) {
            const ASS_Event &event = track->events[i];
            first = std::max<int64_t>(first, event.Start);
            last = std::min<int64_t>(last, event.Start + event.Duration - 1);
        }
        return std::max(first, std::min(now, last));
    }

  private:
    struct Line {
        std::string text;
        size_t hash;
        int order;
    };
    /// One for each event of the track, in the track's order.
    std::vector<Line> lines_;
};

}  // namespace

AssOverlay::AssOverlay(std::function<int64_t()> now_ms)
    : now_ms_(std::move(now_ms)), thread_([this] { run(); }) {}

AssOverlay::~AssOverlay() {
    {
        std::lock_guard lock(mutex_);
        running_ = false;
    }
    cv_.notify_all();
    if (thread_.joinable()) thread_.join();
    if (window_) ANativeWindow_release(window_);
}

void AssOverlay::set_window(ANativeWindow *window) {
    std::unique_lock lock(mutex_);
    if (window_) ANativeWindow_release(window_);
    window_ = window;
    const uint64_t epoch = ++window_epoch_;
    cv_.notify_all();
    // The thread may still be drawing into the old window; the caller is
    // about to let the Surface go.
    cv_.wait_for(lock, std::chrono::seconds(2), [&] { return window_seen_ >= epoch || !running_; });
}

void AssOverlay::set_header(std::string header) {
    {
        std::lock_guard lock(mutex_);
        if (header == header_) return;
        header_ = std::move(header);
        ++header_version_;
    }
    cv_.notify_all();
}

void AssOverlay::expect_fonts() {
    {
        std::lock_guard lock(mutex_);
        fonts_expected_ = true;
        fonts_deadline_ = std::chrono::steady_clock::now() + kFontsPatience;
    }
    cv_.notify_all();
}

void AssOverlay::set_fonts(std::vector<AssFont> fonts) {
    {
        std::lock_guard lock(mutex_);
        fonts_ = std::move(fonts);
        ++fonts_version_;
        fonts_expected_ = false;
    }
    cv_.notify_all();
}

void AssOverlay::set_events(std::string events) {
    {
        std::lock_guard lock(mutex_);
        if (events == events_) return;
        events_ = std::move(events);
        ++events_version_;
    }
    cv_.notify_all();
}

void AssOverlay::set_video_size(int width, int height) {
    {
        std::lock_guard lock(mutex_);
        if (width == video_width_ && height == video_height_) return;
        video_width_ = width;
        video_height_ = height;
    }
    cv_.notify_all();
}

void AssOverlay::set_active(bool active) {
    {
        std::lock_guard lock(mutex_);
        if (active == active_) return;
        active_ = active;
    }
    cv_.notify_all();
}

void yield_to_playback() {
    // On Linux, `who` 0 is the calling thread, not the process.
    setpriority(PRIO_PROCESS, 0, 4);
}

void AssOverlay::run() {
    yield_to_playback();
    ASS_Library *library = ass_library_init();
    if (!library) return;
    ass_set_message_cb(library, log_libass, nullptr);
    // Fonts written into the script itself.
    ass_set_extract_fonts(library, 1);
    // Made with the first track, and again for each file's fonts: libass
    // remembers which font it settled on for a name.
    ASS_Renderer *renderer = nullptr;
    ASS_Track *track = nullptr;
    Events shown_events;
    ANativeWindow *window = nullptr;
    uint64_t header_seen = 0, events_seen = 0, fonts_seen = 0;
    int buffer_width = 0, buffer_height = 0;
    int storage_width = 0, storage_height = 0;
    int video_seen_width = 0, video_seen_height = 0;
    bool shown = false;

    std::unique_lock lock(mutex_);
    while (running_) {
        // Take over what changed, then work without the lock.
        bool redraw = false;
        if (window_seen_ != window_epoch_) {
            if (window) ANativeWindow_release(window);
            window = window_;
            if (window) ANativeWindow_acquire(window);
            window_seen_ = window_epoch_;
            buffer_width = buffer_height = 0;
            shown = false;
            redraw = true;
            cv_.notify_all();
        }
        const bool fonts_changed = fonts_seen != fonts_version_;
        std::vector<AssFont> fonts;
        if (fonts_changed) fonts.swap(fonts_);
        fonts_seen = fonts_version_;
        // With new fonts the track is made anew too: its script may bring some.
        const bool header_changed = header_seen != header_version_ || fonts_changed;
        const std::string header = header_changed ? header_ : std::string();
        header_seen = header_version_;
        const bool events_changed = events_seen != events_version_ || header_changed;
        const std::string events = events_changed ? events_ : std::string();
        events_seen = events_version_;
        const bool fonts_expected =
            fonts_expected_ && std::chrono::steady_clock::now() < fonts_deadline_;
        const auto fonts_deadline = fonts_deadline_;
        const bool active = active_;
        const int video_width = video_width_, video_height = video_height_;
        video_seen_width = video_width;
        video_seen_height = video_height;
        lock.unlock();

        if (fonts_changed) {
            if (renderer) ass_renderer_done(renderer);
            renderer = nullptr;
            ass_clear_fonts(library);
            for (AssFont &font : fonts) {
                ass_add_font(library, font.name.c_str(), font.bytes.data(), static_cast<int>(font.bytes.size()));
                // libass has its own copy. Not both for longer than needed.
                std::string().swap(font.bytes);
            }
            redraw = true;
        }
        if (header_changed) {
            if (track) ass_free_track(track);
            track = nullptr;
            shown_events.forget();
            if (!header.empty()) {
                track = ass_new_track(library);
                if (track) {
                    ass_process_codec_private(track, header.data(), static_cast<int>(header.size()));
                    // Only styles are wanted of it; `Events` counts on that.
                    ass_flush_events(track);
                    std::free(track->event_format);
                    track->event_format = strdup(kEventFormat);
                }
            }
        }
        if (events_changed && track) {
            shown_events.update(track, events);
            redraw = true;
        }
        if (track && !renderer && !fonts_expected) {
            // Only now: building the font list costs a moment, and a file
            // without an ASS track never needs it.
            renderer = ass_renderer_init(library);
            if (renderer) {
                const char *fallback = access(kDefaultFont, R_OK) == 0 ? kDefaultFont : nullptr;
                ass_set_fonts(renderer, fallback, "sans-serif", ASS_FONTPROVIDER_AUTODETECT, nullptr, 1);
                if (buffer_width > 0) ass_set_frame_size(renderer, buffer_width, buffer_height);
                storage_width = storage_height = 0;
            }
        }

        bool animated = false;
        if (window) {
            int width = ANativeWindow_getWidth(window);
            int height = ANativeWindow_getHeight(window);
            if (width > kMaxBufferWidth && height > 0) {
                height = static_cast<int>(static_cast<int64_t>(height) * kMaxBufferWidth / width);
                width = kMaxBufferWidth;
            }
            if (width > 0 && height > 0 && (width != buffer_width || height != buffer_height)) {
                ANativeWindow_setBuffersGeometry(window, width, height, WINDOW_FORMAT_RGBA_8888);
                if (renderer) ass_set_frame_size(renderer, width, height);
                buffer_width = width;
                buffer_height = height;
                redraw = true;
            }
            if (renderer && video_width > 0 && video_height > 0 &&
                (video_width != storage_width || video_height != storage_height)) {
                ass_set_storage_size(renderer, video_width, video_height);
                storage_width = video_width;
                storage_height = video_height;
                redraw = true;
            }

            const bool drawing = active && !fonts_expected && renderer && track && track->n_events > 0 &&
                                 buffer_width > 0;
            ASS_Image *images = nullptr;
            int changed = 0;
            if (drawing) {
                images = ass_render_frame(renderer, track, Events::shown_at(track, now_ms_()), &changed);
            }
            animated = drawing;
            if (changed || redraw || (shown && !images)) {
                ANativeWindow_Buffer buffer;
                if (buffer_width > 0 && ANativeWindow_lock(window, &buffer, nullptr) == 0) {
                    clear(buffer);
                    for (ASS_Image *image = images; image; image = image->next) blend(buffer, *image);
                    ANativeWindow_unlockAndPost(window);
                    shown = images != nullptr;
                }
            }
        }

        lock.lock();
        const auto pending = [&] {
            return !running_ || window_seen_ != window_epoch_ || header_seen != header_version_ ||
                   events_seen != events_version_ || fonts_seen != fonts_version_ || active_ != active ||
                   video_width_ != video_seen_width || video_height_ != video_seen_height;
        };
        // Events on screen may move or fade between their changes, so they
        // are redrawn on a clock; libass reports when nothing moved.
        if (animated) {
            cv_.wait_for(lock, kFrameInterval, pending);
        } else if (fonts_expected) {
            cv_.wait_until(lock, fonts_deadline, pending);
        } else {
            cv_.wait(lock, pending);
        }
    }
    lock.unlock();

    if (window) {
        ANativeWindow_release(window);
    }
    if (track) ass_free_track(track);
    if (renderer) ass_renderer_done(renderer);
    ass_library_done(library);
}
