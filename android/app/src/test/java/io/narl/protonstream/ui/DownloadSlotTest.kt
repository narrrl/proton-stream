package io.narl.protonstream.ui

import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import io.narl.protonstream.download.RetainedDownload
import io.narl.protonstream.ui.theme.AppearanceState
import io.narl.protonstream.ui.theme.ProtonFallback
import io.narl.protonstream.ui.theme.ProtonStreamTheme
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** The download control an episode row carries, in each of its states. */
@RunWith(RobolectricTestRunner::class)
class DownloadSlotTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun setUp() {
        AppearanceState.apply(ProtonFallback)
    }

    private fun download(status: String, error: String? = null) =
        RetainedDownload(shareId = "s", volumeId = "v", linkId = "l", label = "E1", status = status, error = error)

    @Test
    fun `every stored status reads as one state, and a saved episode as available whatever its record says`() {
        assertEquals(OfflineState.None, offlineState(false, null))
        assertEquals(OfflineState.Queued, offlineState(false, download(RetainedDownload.STATUS_QUEUED)))
        assertEquals(OfflineState.Running, offlineState(false, download(RetainedDownload.STATUS_RUNNING)))
        assertEquals(OfflineState.Paused, offlineState(false, download(RetainedDownload.STATUS_PAUSED)))
        assertEquals(OfflineState.Failed, offlineState(false, download(RetainedDownload.STATUS_FAILED)))
        assertEquals(OfflineState.None, offlineState(false, download(RetainedDownload.STATUS_CANCELLED)))
        assertEquals(OfflineState.Available, offlineState(true, download(RetainedDownload.STATUS_FAILED)))
    }

    @Test
    fun `a failed download says why and retries from the episode`() {
        val failed = download(RetainedDownload.STATUS_FAILED, error = "Not enough space on the device")
        var retried: RetainedDownload? = null
        compose.setContent {
            ProtonStreamTheme {
                DownloadSlot(OfflineState.Failed, failed, {}, {}, { retried = it })
            }
        }
        compose.onNodeWithContentDescription("Download failed. Show why").performClick()
        compose.onNodeWithText("Not enough space on the device").assertExists()
        compose.onNodeWithText("Retry").performClick()
        assertEquals(failed, retried)
    }
}
