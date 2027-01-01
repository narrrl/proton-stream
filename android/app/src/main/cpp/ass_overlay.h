// Styled subtitles for direct output.
//
// With `vo=mediacodec_embed`, MediaCodec decodes straight into the video
// Surface and mpv draws no subtitles. Plain text drawn by the app loses what
// an ASS track is made of: fonts, colours, borders, positions, signs and
// karaoke. This overlay renders the ASS events mpv has decoded with libass
// (the copy linked into libmpv) into a second, transparent Surface that sits
// on top of the video at the video's size.
#pragma once

/// Put the calling thread behind the picture and the sound. Loading a file's
/// fonts and drawing its first signs is work for every core of a weak TV, in the
/// seconds after an episode starts.
void yield_to_playback();

#include <android/native_window.h>

#include <chrono>
#include <condition_variable>
#include <cstdint>
#include <functional>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

/// A font attached to the video.
struct AssFont {
    std::string name;
    std::string bytes;
};

class AssOverlay {
  public:
    /// `now_ms` gives the playback position, read on the overlay's thread.
    explicit AssOverlay(std::function<int64_t()> now_ms);
    ~AssOverlay();

    AssOverlay(const AssOverlay &) = delete;
    AssOverlay &operator=(const AssOverlay &) = delete;

    /// The Surface to draw into, acquired by the caller and owned from here
    /// on; null to stop drawing. Returns once the thread has let go of the
    /// previous window.
    void set_window(ANativeWindow *window);

    /// The track's header (`sub-ass-extradata`): script info and styles.
    /// Empty drops the track, which clears the overlay.
    void set_header(std::string header);

    /// The fonts of another file are on their way: nothing is drawn until
    /// `set_fonts`, or for a few seconds at most, so that no line shows in a
    /// stand-in font first.
    void expect_fonts();

    /// The fonts attached to the file, in place of the last file's.
    void set_fonts(std::vector<AssFont> fonts);

    /// The events on screen now, as `sub-text/ass-full` gives them: one
    /// `Dialogue:` line each, with their own start and end.
    void set_events(std::string events);

    /// The video's size, which ASS positions and aspect are relative to.
    void set_video_size(int width, int height);

    /// Whether anything is shown at all.
    void set_active(bool active);

  private:
    void run();

    std::function<int64_t()> now_ms_;
    std::mutex mutex_;
    std::condition_variable cv_;
    bool running_ = true;
    bool active_ = false;
    ANativeWindow *window_ = nullptr;
    uint64_t window_epoch_ = 0;
    uint64_t window_seen_ = 0;
    std::string header_;
    uint64_t header_version_ = 0;
    std::string events_;
    uint64_t events_version_ = 0;
    std::vector<AssFont> fonts_;
    uint64_t fonts_version_ = 0;
    bool fonts_expected_ = false;
    std::chrono::steady_clock::time_point fonts_deadline_;
    int video_width_ = 0;
    int video_height_ = 0;
    std::thread thread_;
};
