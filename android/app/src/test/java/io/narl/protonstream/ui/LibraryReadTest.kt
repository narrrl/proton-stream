package io.narl.protonstream.ui

import io.narl.protonstream.episodeRecord
import io.narl.protonstream.titleRecord
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.pstr_android.ArrangementRecord
import uniffi.pstr_android.SearchExtrasRecord
import uniffi.pstr_android.TileRecord
import uniffi.pstr_android.TitleRecord

class LibraryReadTest {
    /** A library at [revision], which a test moves between calls. */
    private class Library(var revision: ULong) : LibrarySource {
        var titleReads = 0
        val onArrangement = mutableListOf<() -> Unit>()

        override fun arrangement(search: String?): ArrangementRecord {
            val answer = ArrangementRecord(
                listOf(TileRecord("t$revision", 0u)),
                emptyList(),
                revision = revision,
                query = search.orEmpty(),
            )
            onArrangement.removeFirstOrNull()?.invoke()
            return answer
        }

        override fun titles(): List<TitleRecord> {
            titleReads++
            return listOf(titleRecord("t$revision", episodeRecord("e")))
        }

        override fun extras(search: String) = SearchExtrasRecord(emptyList(), emptyList(), emptyList(), revision = revision)

        override fun revision() = revision
    }

    @Test
    fun `a search over the titles already held does not read them again`() {
        val library = Library(4u)
        val read = readLibrary(library, "frieren", held = 4u)
        assertNull(read.titles)
        assertEquals(0, library.titleReads)
        assertEquals("frieren", read.arrangement.query)
    }

    @Test
    fun `a library that moved is read whole`() {
        val library = Library(5u)
        val read = readLibrary(library, null, held = 4u)
        assertEquals(listOf("t5"), read.titles?.map { it.key })
        assertEquals(5uL, read.revision)
    }

    @Test
    fun `a crawl landing between the calls is read again so the keys match the titles`() {
        val library = Library(5u)
        library.onArrangement += { library.revision = 6u }
        val read = readLibrary(library, "a", held = 5u)
        assertEquals(6uL, read.revision)
        assertEquals("t6", read.arrangement.tiles.single().key)
        assertEquals(listOf("t6"), read.titles?.map { it.key })
        assertEquals(6uL, read.extras?.revision)
    }

    @Test
    fun `only the request begun last may publish`() {
        val reads = LatestRequest()
        val a = reads.begin()
        val b = reads.begin()
        assertFalse(reads.isLatest(a))
        assertTrue(reads.isLatest(b))
    }
}
