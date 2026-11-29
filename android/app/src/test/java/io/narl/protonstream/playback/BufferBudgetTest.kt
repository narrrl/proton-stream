package io.narl.protonstream.playback

import org.junit.Assert.assertEquals
import org.junit.Test

class BufferBudgetTest {
    private val mib = 1024L * 1024
    private val gib = 1024L * mib

    @Test
    fun `a phone with 8 GB holds 30 seconds of 4K`() {
        // A Pixel 6 reports a little under its nominal 8 GB.
        assertEquals(192 * mib, demuxerBudgetBytes(7_787_844L * 1024, lowRam = false))
    }

    @Test
    fun `a phone sold as 4 GB gets a middle budget`() {
        assertEquals(96 * mib, demuxerBudgetBytes(3_700 * mib, lowRam = false))
    }

    @Test
    fun `a phone sold as 6 GB gets the full budget`() {
        assertEquals(192 * mib, demuxerBudgetBytes(5_600 * mib, lowRam = false))
    }

    @Test
    fun `a small phone keeps the old budget`() {
        assertEquals(48 * mib, demuxerBudgetBytes(2 * gib, lowRam = false))
    }

    @Test
    fun `a low-RAM device keeps the old budget whatever its size`() {
        assertEquals(48 * mib, demuxerBudgetBytes(8 * gib, lowRam = true))
    }
}
