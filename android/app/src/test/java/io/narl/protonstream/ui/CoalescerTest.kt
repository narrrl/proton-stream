package io.narl.protonstream.ui

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.yield
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Test
import java.util.concurrent.atomic.AtomicInteger

class CoalescerTest {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    @After
    fun tearDown() = scope.cancel()

    @Test
    fun `two callers asking for one key share one load`() = runBlocking {
        val loads = Coalescer<String>(scope)
        val gate = CompletableDeferred<Unit>()
        val started = AtomicInteger()
        val work: suspend () -> String = {
            started.incrementAndGet()
            gate.await()
            "poster"
        }
        val first = async { loads.load("a", work) }
        val second = async { loads.load("a", work) }
        repeat(10) { yield() }
        gate.complete(Unit)
        assertEquals("poster", first.await())
        assertEquals("poster", second.await())
        assertEquals(1, started.get())
    }

    @Test
    fun `a finished load is not reused for the next request`() = runBlocking {
        val loads = Coalescer<Int>(scope)
        val started = AtomicInteger()
        assertEquals(1, loads.load("a") { started.incrementAndGet() })
        assertEquals(2, loads.load("a") { started.incrementAndGet() })
    }

    @Test
    fun `a caller that leaves does not cancel the load another waits on`() = runBlocking {
        val loads = Coalescer<String>(scope)
        val gate = CompletableDeferred<Unit>()
        val work: suspend () -> String = {
            gate.await()
            "poster"
        }
        val leaving = async { loads.load("a", work) }
        val staying = async { loads.load("a", work) }
        repeat(10) { yield() }
        leaving.cancel()
        gate.complete(Unit)
        assertEquals("poster", staying.await())
    }
}
