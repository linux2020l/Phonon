package org.phonon.app

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** UI rework C1: the microphone's thread hands blocks over and never waits; a stuck worker
 *  costs counted blocks, not a stuck reader; what waits is worked off after close. */
class ChunkPumpTest {
    private val block = ByteArray(3840)                     // 40 ms

    @Test
    fun theReaderNeverWaits() {
        val gate = CountDownLatch(1)
        val started = CountDownLatch(1)
        val done = AtomicInteger()
        val p = ChunkPump("test-work", { started.countDown(); gate.await(); done.incrementAndGet() }, { }, capacity = 5)
        p.offer(block)
        assertTrue(started.await(2, TimeUnit.SECONDS))      // the worker holds the first block
        val t = System.nanoTime()
        repeat(19) { p.offer(block) }
        assertTrue((System.nanoTime() - t) / 1e6 < 50, "offer waited")
        // 1 taken by the worker, 5 wait, 14 dropped = 560 ms, counted
        assertEquals(14 * 40.0, p.lostMs, 0.01)
        gate.countDown()
        p.close()
        val t2 = System.currentTimeMillis()
        while (done.get() < 6 && System.currentTimeMillis() - t2 < 2000) Thread.sleep(10)
        assertEquals(6, done.get(), "the waiting blocks were not worked off after close")
    }

    @Test
    fun aFailingWorkIsReportedOnce() {
        val errors = AtomicInteger()
        val latch = CountDownLatch(1)
        val p = ChunkPump("test-work", { error("boom") }, { errors.incrementAndGet(); latch.countDown() })
        repeat(5) { p.offer(block) }
        assertTrue(latch.await(2, TimeUnit.SECONDS))
        Thread.sleep(200)
        assertEquals(1, errors.get())
        p.close()
    }
}
