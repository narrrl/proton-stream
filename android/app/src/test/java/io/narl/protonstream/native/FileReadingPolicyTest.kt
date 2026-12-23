package io.narl.protonstream.native

import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.pstr_android.FileReading

class FileReadingPolicyTest {
    @Test
    fun `videos are read on an unmetered connection only`() {
        assertEquals(FileReading.ON, fileReading(wanted = true, unmetered = true))
        assertEquals(FileReading.PAUSED, fileReading(wanted = true, unmetered = false))
    }

    @Test
    fun `turned off is off on any connection`() {
        assertEquals(FileReading.OFF, fileReading(wanted = false, unmetered = true))
        assertEquals(FileReading.OFF, fileReading(wanted = false, unmetered = false))
    }
}
