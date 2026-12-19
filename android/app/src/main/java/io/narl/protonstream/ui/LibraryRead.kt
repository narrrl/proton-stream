package io.narl.protonstream.ui

import uniffi.pstr_android.ArrangementRecord
import uniffi.pstr_android.SearchExtrasRecord
import uniffi.pstr_android.TitleRecord

/** What a search, sort or filter asks the bridge for; the engine, or a test's stand-in. */
internal interface LibrarySource {
    fun arrangement(search: String?): ArrangementRecord
    fun titles(): List<TitleRecord>
    fun extras(search: String): SearchExtrasRecord
    fun revision(): ULong
}

/**
 * One consistent answer: an arrangement, the extras of the same search, and
 * the titles they are keys into — or null [titles] when the ones already held
 * are those.
 */
internal data class LibraryRead(
    val titles: List<TitleRecord>?,
    val arrangement: ArrangementRecord,
    val extras: SearchExtrasRecord?,
) {
    val revision: ULong get() = arrangement.revision
}

/**
 * Read the library for [search], fetching the whole title list only when the
 * library has moved past [held], the revision of the titles already held.
 *
 * A search or a re-sort does not change a single title, and sending every
 * record across the bridge again for one was most of what a keystroke cost.
 * A crawl or a save landing between the calls makes them disagree; the read
 * is then made again, so the keys never point into a different library.
 */
internal fun readLibrary(source: LibrarySource, search: String?, held: ULong?): LibraryRead {
    var have = held
    var titles: List<TitleRecord>? = null
    var read: LibraryRead? = null
    repeat(READ_ATTEMPTS) {
        val arrangement = source.arrangement(search)
        if (arrangement.revision != have) {
            titles = source.titles()
            have = arrangement.revision
        }
        val extras = search?.let(source::extras)
        read = LibraryRead(titles, arrangement, extras)
        val now = source.revision()
        if (now == arrangement.revision && (extras == null || extras.revision == now)) return read!!
    }
    // Still moving after a few tries: a crawl writing as fast as it is read.
    // What was read last is no worse than what is shown, and the next change
    // reads again.
    return read!!
}

private const val READ_ATTEMPTS = 3

/**
 * Which of several overlapping reads may still publish: only the one begun
 * last. A slow search for "a" that finishes after the one for "ab" would
 * otherwise put the older results on screen under the newer query.
 *
 * Used from the main thread only, as everything in a view model's scope is.
 */
internal class LatestRequest {
    private var last = 0L

    fun begin(): Long = ++last

    fun isLatest(request: Long): Boolean = request == last
}
