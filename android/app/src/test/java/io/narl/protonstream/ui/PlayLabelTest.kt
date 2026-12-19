package io.narl.protonstream.ui

import io.narl.protonstream.episodeRecord
import org.junit.Assert.assertEquals
import org.junit.Test

class PlayLabelTest {
    @Test
    fun `a part watched episode says which one it resumes and how much is left`() {
        // 600 s in, a quarter of the way: 1,800 s of 2,400 left.
        val upNext = episodeRecord("e4", number = 4u, progress = 0.25, resumeAt = 600.0)
        assertEquals("Resume E4 · 30 min left", playLabel(true, upNext, started = true, files = 12))
    }

    @Test
    fun `a resume with no known length names the episode alone`() {
        val upNext = episodeRecord("e4", number = 4u, progress = null, resumeAt = 600.0)
        assertEquals("Resume E4", playLabel(true, upNext, started = true, files = 12))
    }

    @Test
    fun `the episode after the last one finished is continued, not resumed`() {
        val upNext = episodeRecord("e5", number = 5u)
        assertEquals("Continue with E5", playLabel(true, upNext, started = true, files = 12))
    }

    @Test
    fun `a film has nothing to name`() {
        assertEquals("Play", playLabel(true, episodeRecord("film"), started = false, files = 1))
    }

    @Test
    fun `the button says so while the player is still loading`() {
        assertEquals("Player loading…", playLabel(false, episodeRecord("e1", number = 1u), started = false, files = 12))
    }
}
