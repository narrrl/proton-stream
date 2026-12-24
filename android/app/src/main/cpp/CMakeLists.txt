cmake_minimum_required(VERSION 3.22.1)
project(pstr_mpv LANGUAGES C CXX)

if(NOT DEFINED PSTR_MPV_ROOT)
    message(FATAL_ERROR "PSTR_MPV_ROOT must point at the staged Android libmpv tree")
endif()
if(NOT DEFINED PSTR_RUST_JNI_ROOT)
    message(FATAL_ERROR "PSTR_RUST_JNI_ROOT must point at cargo-ndk output")
endif()

# Shared with the iOS app, which compiles the same file.
set(PSTR_FRAME_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../../../../../crates/pstr-android/native")
add_library(pstr_mpv SHARED pstr_mpv.cpp ass_overlay.cpp "${PSTR_FRAME_ROOT}/pstr_frame.c")
target_include_directories(pstr_mpv PRIVATE "${PSTR_FRAME_ROOT}")
# Optimised in debug builds too: it fills and blends whole pictures, and on a TV
# box an unoptimised one is too slow to judge subtitles by.
set_source_files_properties(ass_overlay.cpp PROPERTIES COMPILE_OPTIONS -O2)
add_library(mpv SHARED IMPORTED)
set_target_properties(mpv PROPERTIES
    IMPORTED_LOCATION "${PSTR_MPV_ROOT}/jniLibs/${ANDROID_ABI}/libmpv.so")
# libmpv links FFmpeg dynamically and does not re-export it, so registering the
# JavaVM that MediaCodec needs means linking libavcodec ourselves. It is already
# packaged in the same ABI directory as part of libmpv's dependency closure.
add_library(avcodec SHARED IMPORTED)
set_target_properties(avcodec PROPERTIES
    IMPORTED_LOCATION "${PSTR_MPV_ROOT}/jniLibs/${ANDROID_ABI}/libavcodec.so")

target_compile_features(pstr_mpv PRIVATE cxx_std_20)
target_compile_options(pstr_mpv PRIVATE -Wall -Wextra -Werror)
# Debug builds read mpv option overrides from `debug.pstr.mpv.*` system
# properties (`adb shell setprop`), for decoder experiments without a rebuild.
target_compile_definitions(pstr_mpv PRIVATE $<$<CONFIG:Debug>:PSTR_DEBUG_KNOBS>)
target_include_directories(pstr_mpv PRIVATE "${PSTR_MPV_ROOT}/include")
# libass's headers, matching the libass that libmpv links statically and
# exports: the overlay calls it through libmpv.so (see ass_overlay.h).
target_include_directories(pstr_mpv PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/third_party/libass")
# Link by soname rather than by absolute build path. Both libraries are
# packaged into the same ABI directory in the APK.
target_link_directories(pstr_mpv PRIVATE "${PSTR_RUST_JNI_ROOT}/${ANDROID_ABI}")
target_link_options(pstr_mpv PRIVATE "-Wl,-l:libpstr_android.so")
target_link_libraries(pstr_mpv PRIVATE mpv avcodec android EGL log)
