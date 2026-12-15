package io.narl.protonstream.settings

import android.app.ActivityManager
import android.content.Context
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
    Direct("Hardware (direct)"),
    Software("Software"),
    ;

    /**
     * mpv's `hwdec` for this choice on Android [sdk], with a GPU that has
     * OpenGL ES 3.0 or not ([gles3]).
     *
     * [Direct] is not an mpv value: it tells the player to have MediaCodec
     * decode straight into the screen's Surface, with no OpenGL in between
     * (`set_direct` in `pstr_mpv.cpp`). It draws no subtitles of its own, so
     * the player draws their text.
     *
     * Auto picks direct output on a GPU with OpenGL ES 2.0 only, such as the
     * Mali-470 of many Android TVs: mpv's renderer has no path there for
     * hardware-decoded 10-bit video, which then decoded in software, too slow
     * for 1080p, and came out green. Otherwise Auto starts with zero-copy
     * decoding from Android 12 on, and with the copy path before that.
     */
    fun mpvValue(sdk: Int = Build.VERSION.SDK_INT, gles3: Boolean = true): String = when (this) {
        Auto -> when {
            !gles3 -> DIRECT
            sdk >= Build.VERSION_CODES.S -> ZERO_COPY_FIRST
            else -> COPY
        }
        ZeroCopy -> ZERO_COPY
        Copy -> COPY
        Direct -> DIRECT
        Software -> SOFTWARE
    }

    /** [mpvValue] for this device. */
    fun mpvValue(context: Context): String = mpvValue(gles3 = supportsGles3(context))

    companion object {
        private const val ZERO_COPY = "mediacodec"
        private const val ZERO_COPY_FIRST = "mediacodec,mediacodec-copy"
        private const val COPY = "mediacodec-copy"
        private const val SOFTWARE = "no"
        const val DIRECT = "direct"

        /** Whether the GPU offers OpenGL ES 3.0 or later. */
        fun supportsGles3(context: Context): Boolean {
            val manager = context.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager ?: return true
            return manager.deviceConfigurationInfo.reqGlEsVersion >= 0x30000
        }

        /** The stored [name], or [Auto] for anything else. */
        fun parse(name: String?): VideoDecoder = entries.firstOrNull { it.name == name } ?: Auto
    }
}
