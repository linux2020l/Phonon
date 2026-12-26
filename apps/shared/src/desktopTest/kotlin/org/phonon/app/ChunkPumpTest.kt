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

    /** Run 59: 25 ms at a time went from the sound card's buffer without a word. Blocks that only wait are no loss, nor is
     *  the difference of two clocks. */
    @Test
    fun whatTheSystemDropsIsSeenByTheClock() {
        fun lost(ppm: Double = 0.0, late: (Int) -> Double = { 0.0 }, dropped: (Int) -> Double = { 0.0 }): Double {
            val c = SoundClock()
            var gone = 0.0
            for (i in 0 until 5000) {                           // 200 s of blocks of 40 ms
                gone += dropped(i)
                c.block(i * 40.0 * (1 + ppm * 1e-6) + gone + late(i), 40.0)
            }
            return c.lostMs
        }
        assertEquals(0.0, lost(ppm = 100.0))
        assertEquals(0.0, lost(ppm = -100.0, late = { (it * 7919 % 90).toDouble() }))
        assertEquals(75.0, lost(late = { (it * 7919 % 30).toDouble() }, dropped = { if (it in setOf(700, 2000, 3333)) 25.0 else 0.0 }), 3.0)
        // a computer that stood still for 6 s with a buffer that held it all
        assertEquals(0.0, lost(late = { i -> if (i in 1000 until 1150) (1150 - i) * 40.0 else 0.0 }), 1.0)
    }
}
