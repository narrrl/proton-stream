package io.narl.protonstream.native

import android.graphics.Bitmap
import java.io.ByteArrayOutputStream
import uniffi.pstr_android.AndroidFrameGrabber
import uniffi.pstr_android.BridgeException

/**
 * Takes a frame out of a video with a libmpv core of its own, for a title that
 * has no other picture. The decoding is `pstr_frame.c`, shared with iOS; the
 * video itself never leaves native memory, only the finished frame does.
 */
internal class MpvFrameGrabber private constructor() : AndroidFrameGrabber {
    override fun grab(handle: ULong, at: List<Double>): ByteArray? {
        val frame = try {
            nativeGrab(handle.toLong(), at.toDoubleArray())
        } catch (error: java.io.IOException) {
            throw BridgeException.Failure(error.message.orEmpty())
        } ?: return null
        val (width, height) = frame
        val bitmap = Bitmap.createBitmap(frame, 2, width, width, height, Bitmap.Config.ARGB_8888)
        return ByteArrayOutputStream().use { out ->
            bitmap.compress(Bitmap.CompressFormat.JPEG, JPEG_QUALITY, out)
            bitmap.recycle()
            out.toByteArray()
        }
    }

    private external fun nativeGrab(handle: Long, at: DoubleArray): IntArray?

    companion object {
        /** The desktop's: see `pstr_player::frame`. */
        private const val JPEG_QUALITY = 88

        /** Null in a build without libmpv, which shows the pictures files come with and no frames. */
        fun createOrNull(): MpvFrameGrabber? = try {
            System.loadLibrary("pstr_mpv")
            MpvFrameGrabber()
        } catch (_: UnsatisfiedLinkError) {
            null
        }
    }
}
