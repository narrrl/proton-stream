package io.narl.protonstream.settings

import android.content.Context
import android.os.Build
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class VideoDecoderTest {
    private lateinit var context: Context

    @Before
    fun setUp() {
        context = ApplicationProvider.getApplicationContext()
        context.getSharedPreferences("proton_stream_settings", Context.MODE_PRIVATE).edit().clear().commit()
    }

    @Test
    fun `auto copies the frames on Android 11 and hands them over from Android 12`() {
        assertEquals("mediacodec-copy", VideoDecoder.Auto.mpvValue(Build.VERSION_CODES.R))
        assertEquals("mediacodec,mediacodec-copy", VideoDecoder.Auto.mpvValue(Build.VERSION_CODES.S))
    }

    @Test
    fun `auto writes straight to the screen on a GPU without OpenGL ES 3`() {
        assertEquals("direct", VideoDecoder.Auto.mpvValue(Build.VERSION_CODES.R, gles3 = false))
        assertEquals("direct", VideoDecoder.Auto.mpvValue(Build.VERSION_CODES.S, gles3 = false))
    }

    @Test
    fun `the other choices mean the same on every version`() {
        for (sdk in listOf(Build.VERSION_CODES.R, Build.VERSION_CODES.S)) {
            assertEquals("mediacodec", VideoDecoder.ZeroCopy.mpvValue(sdk))
            assertEquals("mediacodec-copy", VideoDecoder.Copy.mpvValue(sdk))
            assertEquals("no", VideoDecoder.Software.mpvValue(sdk))
            assertEquals("direct", VideoDecoder.Direct.mpvValue(sdk))
        }
    }

    @Test
    fun `a new install starts on auto`() {
        assertEquals(VideoDecoder.Auto, SettingsStore(context).videoDecoder)
    }

    @Test
    fun `hardware decoding switched off before the choice existed reads as software`() {
        context.getSharedPreferences("proton_stream_settings", Context.MODE_PRIVATE).edit()
            .putBoolean("hardware_decoding", false).commit()
        assertEquals(VideoDecoder.Software, SettingsStore(context).videoDecoder)
    }

    @Test
    fun `a choice is kept, and replaces the old switch`() {
        val settings = SettingsStore(context)
        context.getSharedPreferences("proton_stream_settings", Context.MODE_PRIVATE).edit()
            .putBoolean("hardware_decoding", false).commit()
        settings.videoDecoder = VideoDecoder.Copy
        assertEquals(VideoDecoder.Copy, SettingsStore(context).videoDecoder)
        settings.videoDecoder = VideoDecoder.Auto
        assertEquals(VideoDecoder.Auto, SettingsStore(context).videoDecoder)
    }

    @Test
    fun `an unknown stored name falls back to auto`() {
        assertEquals(VideoDecoder.Auto, VideoDecoder.parse("Hologram"))
        assertEquals(VideoDecoder.Auto, VideoDecoder.parse(null))
    }
}
