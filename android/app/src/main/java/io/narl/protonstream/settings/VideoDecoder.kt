package io.narl.protonstream.settings

import android.os.Build

/**
 * How mpv decodes video, as chosen in Settings.
 *
 * [Auto] is right for almost every device. The others are there for a device
 * whose hardware decoder shows green or torn frames, and to find out which
 * path a device handles: the player shows the decoder it got on a TV.
 */
enum class VideoDecoder(val label: String) {
    Auto("Auto"),
    ZeroCopy("Hardware"),
    Copy("Hardware (copy)"),
    Software("Software"),
    ;

    /**
     * mpv's `hwdec` for this choice on Android [sdk].
     *
     * Auto starts with zero-copy decoding from Android 12 on. Before that it
     * starts with the copy path: on Android 11 TV boxes, the frames that
     * zero-copy hands the GPU as EGLImages come out green with some drivers.
     * Any choice falls back to software when MediaCodec cannot take the file.
     */
    fun mpvValue(sdk: Int = Build.VERSION.SDK_INT): String = when (this) {
        Auto -> if (sdk >= Build.VERSION_CODES.S) ZERO_COPY_FIRST else COPY
        ZeroCopy -> ZERO_COPY
        Copy -> COPY
        Software -> SOFTWARE
    }

    companion object {
        private const val ZERO_COPY = "mediacodec"
        private const val ZERO_COPY_FIRST = "mediacodec,mediacodec-copy"
        private const val COPY = "mediacodec-copy"
        private const val SOFTWARE = "no"

        /** The stored [name], or [Auto] for anything else. */
        fun parse(name: String?): VideoDecoder = entries.firstOrNull { it.name == name } ?: Auto
    }
}
