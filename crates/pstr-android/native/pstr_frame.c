#include "pstr_frame.h"

// MPVKit ships libmpv as a framework; everywhere else it is a plain include.
#if __has_include(<Libmpv/mpv/client.h>)
#include <Libmpv/mpv/client.h>
#include <Libmpv/mpv/render.h>
#else
#include <mpv/client.h>
#include <mpv/render.h>
#endif

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

/// How wide a frame is drawn: what a card's picture is scaled to. Upright video
/// is bounded by the height instead.
enum { MAX_WIDTH = 640, MAX_HEIGHT = 640 };

/// How long to wait for a file to open, and then for each picture.
static const double PATIENCE = 45.0;

/// The row alignment mpv asks for, so it can write vectors to it.
enum { ALIGNMENT = 64 };

typedef enum { READY, OVER, TIMED_OUT } waited;

static double now(void) {
    struct timespec at;
    clock_gettime(CLOCK_MONOTONIC, &at);
    return (double)at.tv_sec + (double)at.tv_nsec / 1e9;
}

/// Handle events until playback stands where it was asked to.
static waited wait_for_position(mpv_handle *mpv) {
    const double deadline = now() + PATIENCE;
    while (now() < deadline) {
        const mpv_event *event = mpv_wait_event(mpv, 0.25);
        switch (event->event_id) {
            case MPV_EVENT_PLAYBACK_RESTART: return READY;
            case MPV_EVENT_END_FILE:
            case MPV_EVENT_SHUTDOWN: return OVER;
            default: break;
        }
    }
    return TIMED_OUT;
}

/// Draw the current picture. 1 with `out` filled, 0 for none, -1 for a failure.
static int32_t draw(mpv_handle *mpv, mpv_render_context *context, pstr_frame *out) {
    // As shown rather than as stored: turned upright, and with the pixels of an
    // anamorphic film made square.
    int64_t shown_width = 0, shown_height = 0;
    if (mpv_get_property(mpv, "dwidth", MPV_FORMAT_INT64, &shown_width) < 0 ||
        mpv_get_property(mpv, "dheight", MPV_FORMAT_INT64, &shown_height) < 0 ||
        shown_width <= 0 || shown_height <= 0) {
        return 0;
    }
    int64_t width = shown_width < MAX_WIDTH ? shown_width : MAX_WIDTH;
    int64_t height = width * shown_height / shown_width;
    if (height < 1) height = 1;
    if (height > MAX_HEIGHT) {
        height = MAX_HEIGHT;
        width = height * shown_width / shown_height;
        if (width < 1) width = 1;
    }

    // mpv hands the picture over a moment after it says playback is there. One
    // that stays the same redraws without saying so, hence the limit.
    const double deadline = now() + 5.0;
    while (now() < deadline &&
           !(mpv_render_context_update(context) & MPV_RENDER_UPDATE_FRAME)) {
        const struct timespec pause = {0, 5 * 1000 * 1000};
        nanosleep(&pause, NULL);
    }

    const size_t row = (size_t)width * 4;
    size_t stride = (row + ALIGNMENT - 1) / ALIGNMENT * ALIGNMENT;
    void *buffer = NULL;
    if (posix_memalign(&buffer, ALIGNMENT, stride * (size_t)height) != 0) return -1;
    int size[2] = {(int)width, (int)height};
    int block = 0;
    mpv_render_param params[] = {
        {MPV_RENDER_PARAM_SW_SIZE, size},
        {MPV_RENDER_PARAM_SW_FORMAT, (void *)"rgb0"},
        {MPV_RENDER_PARAM_SW_STRIDE, &stride},
        {MPV_RENDER_PARAM_SW_POINTER, buffer},
        // Draw it now, not at the time it would be shown.
        {MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME, &block},
        {MPV_RENDER_PARAM_INVALID, NULL},
    };
    if (mpv_render_context_render(context, params) < 0) {
        free(buffer);
        return -1;
    }
    // Close the gaps between rows, in place: each row moves towards the start.
    uint8_t *pixels = buffer;
    for (int64_t line = 1; line < height; line++) {
        memmove(pixels + (size_t)line * row, pixels + (size_t)line * stride, row);
    }
    out->pixels = pixels;
    out->width = (int32_t)width;
    out->height = (int32_t)height;
    return 1;
}

/// Everything between a core that is running and the picture.
static int32_t grab(mpv_handle *mpv, mpv_render_context *context, const char *uri,
                    const double *at, size_t count, pstr_frame *out) {
    const char *load[] = {"loadfile", uri, NULL};
    if (mpv_command(mpv, load) < 0) return -1;
    pstr_frame kept = {NULL, 0, 0};
    for (size_t attempt = 0; attempt < count; attempt++) {
        if (attempt > 0) {
            char percent[32];
            snprintf(percent, sizeof percent, "%d", (int)(at[attempt] * 100.0));
            // The nearest keyframe: the exact time would decode, and download,
            // everything from there on.
            const char *seek[] = {"seek", percent, "absolute-percent+keyframes", NULL};
            if (mpv_command(mpv, seek) < 0) break;
        }
        const waited ready = wait_for_position(mpv);
        if (ready == OVER) break;
        pstr_frame frame = {NULL, 0, 0};
        const int32_t drawn = ready == TIMED_OUT ? -1 : draw(mpv, context, &frame);
        if (drawn < 0) {
            // A plain frame in hand is an answer; nothing at all is not.
            if (kept.pixels) break;
            return -1;
        }
        if (drawn == 0) break;
        const size_t pixels = (size_t)frame.width * (size_t)frame.height;
        if (!pstr_android_frame_is_blank(frame.pixels, pixels)) {
            pstr_frame_free(&kept);
            *out = frame;
            return 1;
        }
        // A video that is plain all through is still better shown than not.
        if (kept.pixels) {
            pstr_frame_free(&frame);
        } else {
            kept = frame;
        }
    }
    if (!kept.pixels) return 0;
    *out = kept;
    return 1;
}

int32_t pstr_frame_grab(const char *uri, int32_t (*prepare)(void *mpv), const double *at,
                        size_t count, pstr_frame *out) {
    if (!uri || !prepare || !at || count == 0 || !out) return -1;
    memset(out, 0, sizeof *out);
    mpv_handle *mpv = mpv_create();
    if (!mpv) return -1;
    static const char *const options[][2] = {
        {"config", "no"},
        {"vo", "libmpv"},
        {"ao", "null"},
        {"aid", "no"},
        {"sid", "no"},
        // In software: a decoder of the phone's is the player's to use, and
        // one frame does not repay setting it up.
        {"hwdec", "no"},
        {"pause", "yes"},
        {"cache", "no"},
        {"demuxer-readahead-secs", "0"},
        {"hr-seek", "no"},
        {"force-window", "no"},
        {"osd-level", "0"},
        {"load-scripts", "no"},
        // A cover inside the file is not a frame of it.
        {"audio-display", "no"},
        // Past the end of a short clip, hold the last frame.
        {"keep-open", "yes"},
    };
    for (size_t i = 0; i < sizeof options / sizeof options[0]; i++) {
        mpv_set_option_string(mpv, options[i][0], options[i][1]);
    }
    char start[32];
    snprintf(start, sizeof start, "%d%%", (int)(at[0] * 100.0));
    mpv_set_option_string(mpv, "start", start);

    int32_t result = -1;
    mpv_render_context *context = NULL;
    mpv_render_param params[] = {
        {MPV_RENDER_PARAM_API_TYPE, (void *)MPV_RENDER_API_TYPE_SW},
        {MPV_RENDER_PARAM_INVALID, NULL},
    };
    // The context before the file, which would otherwise find no output and
    // drop its video track; and freed before the core.
    if (prepare(mpv) && mpv_initialize(mpv) >= 0 &&
        mpv_render_context_create(&context, mpv, params) >= 0) {
        result = grab(mpv, context, uri, at, count, out);
        mpv_render_context_free(context);
    }
    mpv_terminate_destroy(mpv);
    return result;
}

void pstr_frame_free(pstr_frame *frame) {
    if (!frame) return;
    free(frame->pixels);
    memset(frame, 0, sizeof *frame);
}
