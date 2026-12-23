// One frame out of a video, for the library to show it by. The Android and iOS
// counterpart of crates/pstr-player/src/frame.rs, built into both apps from
// this one file; see there for why it is done this way.
#pragma once

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/// A picture, four bytes a pixel in the order red, green, blue, unused, with no
/// padding between rows.
typedef struct {
    uint8_t *pixels;
    int32_t width;
    int32_t height;
} pstr_frame;

/// Decode one frame of `uri`.
///
/// `prepare` registers the `pstr://` protocol on the core it is given, an
/// `mpv_handle`, and returns non-zero when it could. `at` holds `count`
/// fractions of the video's length, tried in order until one gives a frame that
/// is not blank; when all are, the first is returned.
///
/// Returns 1 with `out` filled, to be handed to `pstr_frame_free`; 0 for a file
/// that has no picture to give; -1 when it could not be found out, because the
/// file did not answer in time or mpv would not start.
///
/// Blocks for as long as the downloads take. Never call it on a main thread.
int32_t pstr_frame_grab(const char *uri, int32_t (*prepare)(void *mpv), const double *at,
                        size_t count, pstr_frame *out);

void pstr_frame_free(pstr_frame *frame);

/// Implemented in Rust (`pstr_core::details::is_blank`): whether `count` pixels
/// of the layout above are too plain to stand for a video.
int32_t pstr_android_frame_is_blank(const uint8_t *pixels, size_t count);

#ifdef __cplusplus
}
#endif
