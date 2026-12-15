package io.narl.protonstream.ui

import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.pstr_android.WorkProgressRecord
import java.util.Locale

class ActivityLineTest {
    @Test
    fun `the banner says how much a crawl has found`() {
        val before = Locale.getDefault()
        Locale.setDefault(Locale.US)
        try {
            val line = activityLine("Reading anime…", WorkProgressRecord(crawling = 1u, found = 1204uL, matched = 0u, toMatch = 0u))
            assertEquals("Reading anime… 1,204 found", line)
        } finally {
            Locale.setDefault(before)
        }
    }

    @Test
    fun `the banner counts the titles matching has looked up`() {
        val line = activityLine("Looking up titles…", WorkProgressRecord(crawling = 0u, found = 0uL, matched = 12u, toMatch = 340u))
        assertEquals("Looking up titles… 12 of 340 titles", line)
    }

    @Test
    fun `nothing counted yet leaves the line as it was`() {
        assertEquals("Reading anime…", activityLine("Reading anime…", WorkProgressRecord(1u, 0uL, 0u, 0u)))
    }
}
