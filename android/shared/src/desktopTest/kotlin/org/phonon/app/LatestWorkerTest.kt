package org.phonon.app

import java.util.Collections
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** Stability plan C4b / C4c: one job at a time, the newest waiting one next, none lost at the end. */
class LatestWorkerTest {
    @Test
    fun one_at_a_time_and_the_latest_runs_last() {
        val w = LatestWorker("test-worker")
        val running = AtomicInteger()
        val most = AtomicInteger()
        val ran = Collections.synchronizedList(mutableListOf<Int>())
        val last = CountDownLatch(1)
        val first = CountDownLatch(1)
        // job 0 runs for a while; 1..49 arrive meanwhile: only the latest of them may follow
        for (i in 0 until 50) {
            w.submit {
                most.accumulateAndGet(running.incrementAndGet()) { a, b -> maxOf(a, b) }
                if (i == 0) { first.countDown(); Thread.sleep(300) }
                ran.add(i)
                running.decrementAndGet()
                if (i == 49) last.countDown()
            }
            if (i == 0) assertTrue(first.await(5, TimeUnit.SECONDS))
        }
        assertTrue(last.await(5, TimeUnit.SECONDS), "the latest job never ran")
        assertEquals(1, most.get(), "two jobs at once")
        assertEquals(listOf(0, 49), ran.toList(), "jobs in between should have been replaced")
    }

    @Test
    fun a_failing_job_does_not_stop_the_worker() {
        val w = LatestWorker("test-worker")
        w.submit { throw OutOfMemoryError("test") }
        val done = CountDownLatch(1)
        Thread.sleep(100)
        w.submit { done.countDown() }
        assertTrue(done.await(5, TimeUnit.SECONDS))
    }
}
