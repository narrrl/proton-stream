package io.narl.protonstream.playback

import io.narl.protonstream.episodeRecord
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PlayingEpisodeTest {
    private val e1 = episodeRecord("e1", number = 1u)
    private val e2 = episodeRecord("e2", number = 2u)
    private val e3 = episodeRecord("e3", number = 3u)
    private val e4 = episodeRecord("e4", number = 4u)

    @Test
    fun `an episode added before the playing one leaves the same episode playing`() {
        val media = mediaKeyAt(listOf(e1, e3), 1)
        val playing = resolvePlaying(listOf(e1, e2, e3), media, lastKnown = e3)
        assertEquals(e3, playing.episode)
        assertEquals(2, playing.index)
    }

    @Test
    fun `a reordered playlist follows the playing episode`() {
        val playing = resolvePlaying(listOf(e3, e1, e2), mediaKey(e1), lastKnown = e1)
        assertEquals(e1, playing.episode)
        assertEquals(1, playing.index)
    }

    @Test
    fun `an episode removed from the library keeps playing alone rather than its neighbour`() {
        val playing = resolvePlaying(listOf(e1, e3), mediaKey(e2), lastKnown = e2)
        assertEquals(listOf(e2), playing.episodes)
        assertEquals(e2, playing.episode)
    }

    @Test
    fun `only an episode that left the library is marked as gone`() {
        assertEquals(true, resolvePlaying(listOf(e1, e3), mediaKey(e2), lastKnown = e2).gone)
        assertEquals(false, resolvePlaying(listOf(e1, e2, e3), mediaKey(e2), lastKnown = e2).gone)
        assertEquals(false, resolvePlaying(listOf(e1, e3), mediaKey(e2), lastKnown = null).gone)
    }

    @Test
    fun `a removed episode with no record of it left has nothing to play`() {
        val playing = resolvePlaying(listOf(e1, e3), mediaKey(e2), lastKnown = null)
        assertNull(playing.episode)
    }

    @Test
    fun `a last known record of another episode is not played in place of a removed one`() {
        val playing = resolvePlaying(listOf(e1, e3), mediaKey(e2), lastKnown = e1)
        assertNull(playing.episode)
    }

    @Test
    fun `advancing after an insertion moves to the episode after the playing one`() {
        val before = resolvePlaying(listOf(e1, e3, e4), mediaKey(e3), lastKnown = e3)
        val after = resolvePlaying(listOf(e1, e2, e3, e4), mediaKey(e3), lastKnown = before.episode)
        val next = mediaKeyAt(after.episodes, after.index + 1)
        assertEquals(mediaKey(e4), next)
    }

    @Test
    fun `a saved identity restores its episode after the process is recreated`() {
        val saved = mediaKeyAt(listOf(e1, e2, e3), 2)
        val restored = resolvePlaying(listOf(e1, e2, e3), saved, lastKnown = null)
        assertEquals(e3, restored.episode)
    }

    @Test
    fun `an index past the end starts the last episode`() {
        assertEquals(mediaKey(e3), mediaKeyAt(listOf(e1, e2, e3), 7))
        assertNull(mediaKeyAt(emptyList(), 0))
    }

    @Test
    fun `nothing asked for plays nothing`() {
        assertNull(resolvePlaying(listOf(e1), media = null, lastKnown = e1).episode)
    }
}
