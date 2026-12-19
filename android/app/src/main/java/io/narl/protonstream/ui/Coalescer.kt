package io.narl.protonstream.ui

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import java.util.concurrent.ConcurrentHashMap

/**
 * One load per key at a time: a caller asking for what another is already
 * loading waits for that load rather than starting its own.
 *
 * A grid that comes into view asks for the same poster from a shelf and from
 * the grid in the same frame, and each used to download and decode it. The
 * work runs in [scope], not the caller's, so a tile scrolled away does not
 * cancel the load another tile is waiting on; what it loads lands in the
 * caller's cache either way.
 */
internal class Coalescer<T>(private val scope: CoroutineScope) {
    private val running = ConcurrentHashMap<String, Deferred<T>>()

    suspend fun load(key: String, work: suspend () -> T): T {
        val load = running.computeIfAbsent(key) { scope.async(start = CoroutineStart.LAZY) { work() } }
        load.invokeOnCompletion { running.remove(key, load) }
        load.start()
        return load.await()
    }

    /** How many loads are running; for tests. */
    val size: Int get() = running.size
}
