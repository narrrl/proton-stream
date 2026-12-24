#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif
int64_t pstr_android_stream_read(uint64_t handle, uint64_t offset, void *buffer, size_t length);
int64_t pstr_android_stream_size(uint64_t handle);
/// libmpv opened the stream: its size, or -1. Counted, so that the release
/// from closing one open does not end another — mpv opens an ordered-chapters
/// episode twice.
int64_t pstr_android_stream_open(uint64_t handle);
/// Interrupts an in-flight `pstr_android_stream_read`. A cancel with no reader
/// waiting is dropped, so this is safe to call speculatively.
void pstr_android_stream_cancel(uint64_t handle);
void pstr_android_stream_release(uint64_t handle);
/// Reads the fonts attached to a video and hands each to `take`, on the
/// calling thread; name and bytes are borrowed for the call. False when not
/// all could be read.
bool pstr_android_stream_fonts(uint64_t handle,
                               void (*take)(void *context, const char *name, const uint8_t *bytes, size_t size),
                               void *context);
/// Ends `pstr_android_stream_fonts` for this stream, now and later.
void pstr_android_stream_fonts_cancel(uint64_t handle);
/// Hands back a stream offered to libmpv that it never opened.
void pstr_android_stream_release_unopened(uint64_t handle);
#ifdef __cplusplus
}
#endif
