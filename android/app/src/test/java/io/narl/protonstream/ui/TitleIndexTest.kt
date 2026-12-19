package io.narl.protonstream.ui

import io.narl.protonstream.episodeRecord
import io.narl.protonstream.titleRecord
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test

class TitleIndexTest {
    private val titles = listOf(titleRecord("a", episodeRecord("1")), titleRecord("b", episodeRecord("2")))

    @Test
    fun `a title is found by its key`() {
        val state = AppUiState(titles = titles)
        assertEquals("b", state.byKey["b"]?.key)
        assertNull(state.byKey["missing"])
    }

    @Test
    fun `a copy of the state with the same library reuses its index`() {
        val state = AppUiState(titles = titles)
        assertSame(state.byKey, state.copy(activity = "Crawling").byKey)
    }

    @Test
    fun `a reloaded library gets an index of its own`() {
        val before = AppUiState(titles = titles).byKey
        val after = AppUiState(titles = titles.take(1)).byKey
        assertEquals(setOf("a"), after.keys)
        assertEquals(setOf("a", "b"), before.keys)
    }
}
