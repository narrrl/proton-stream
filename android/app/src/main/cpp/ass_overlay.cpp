#include "ass_overlay.h"

#include <android/log.h>
#include <ass/ass.h>

#include <algorithm>
#include <chrono>
#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <cstring>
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

void AssOverlay::run() {
    ASS_Library *library = ass_library_init();
    if (!library) return;
    ass_set_message_cb(library, log_libass, nullptr);
    ASS_Renderer *renderer = ass_renderer_init(library);
    if (!renderer) {
        ass_library_done(library);
        return;
    }
    bool fonts_ready = false;
    ASS_Track *track = nullptr;
    ANativeWindow *window = nullptr;
    uint64_t header_seen = 0, events_seen = 0;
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
        const bool header_changed = header_seen != header_version_;
        const std::string header = header_changed ? header_ : std::string();
        header_seen = header_version_;
        const bool events_changed = events_seen != events_version_ || header_changed;
        const std::string events = events_changed ? events_ : std::string();
        events_seen = events_version_;
        const bool active = active_;
        const int video_width = video_width_, video_height = video_height_;
        video_seen_width = video_width;
        video_seen_height = video_height;
        lock.unlock();

        if (header_changed) {
            if (track) ass_free_track(track);
            track = nullptr;
            if (!header.empty()) {
                if (!fonts_ready) {
                    // Only now: building the font list costs a moment, and a
                    // file without an ASS track never needs it.
                    const char *fallback = access(kDefaultFont, R_OK) == 0 ? kDefaultFont : nullptr;
                    ass_set_fonts(renderer, fallback, "sans-serif", ASS_FONTPROVIDER_AUTODETECT, nullptr, 1);
                    fonts_ready = true;
                }
                track = ass_new_track(library);
                if (track) {
                    ass_process_codec_private(track, header.data(), static_cast<int>(header.size()));
                    std::free(track->event_format);
                    track->event_format = strdup(kEventFormat);
                }
            }
        }
        if (events_changed && track) {
            ass_flush_events(track);
            if (!events.empty()) ass_process_data(track, events.data(), static_cast<int>(events.size()));
            redraw = true;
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
                ass_set_frame_size(renderer, width, height);
                buffer_width = width;
                buffer_height = height;
                redraw = true;
            }
            if (video_width > 0 && video_height > 0 &&
                (video_width != storage_width || video_height != storage_height)) {
                ass_set_storage_size(renderer, video_width, video_height);
                storage_width = video_width;
                storage_height = video_height;
                redraw = true;
            }

            const bool drawing = active && track && track->n_events > 0 && buffer_width > 0;
            ASS_Image *images = nullptr;
            int changed = 0;
            if (drawing) images = ass_render_frame(renderer, track, now_ms_(), &changed);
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
                   events_seen != events_version_ || active_ != active || video_width_ != video_seen_width ||
                   video_height_ != video_seen_height;
        };
        // Events on screen may move or fade between their changes, so they
        // are redrawn on a clock; libass reports when nothing moved.
        if (animated) {
            cv_.wait_for(lock, kFrameInterval, pending);
        } else {
            cv_.wait(lock, pending);
        }
    }
    lock.unlock();

    if (window) {
        ANativeWindow_release(window);
    }
    if (track) ass_free_track(track);
    ass_renderer_done(renderer);
    ass_library_done(library);
}
