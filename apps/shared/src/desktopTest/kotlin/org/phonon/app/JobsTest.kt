package org.phonon.app

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** DECISIONS I8: one-shot jobs on one bounded pool; a full queue refuses, an error is not lost. */
class JobsTest {
    @Test
    fun at_most_two_at_once_and_a_full_queue_refuses() {
        val gate = CountDownLatch(1)
        val running = AtomicInteger()
        val most = AtomicInteger()
        val done = CountDownLatch(2 + Jobs.QUEUE)
        val two = CountDownLatch(2)
        val job = {
            two.countDown()
            most.accumulateAndGet(running.incrementAndGet(), ::maxOf)
            gate.await(10, TimeUnit.SECONDS)
            running.decrementAndGet()
            done.countDown()
        }
        // the pool is the app's: an earlier test's jobs (a recording opened -> the neural
        // decoders loading) must be over first, or job 17 is refused (seen 2026-12-05)
        val until = System.currentTimeMillis() + 60_000
        while (Jobs.busy() > 0 && System.currentTimeMillis() < until) Thread.sleep(20)
        // 2 run (blocked on the gate), 16 wait: all accepted; the next one is refused
        // (the first two must RUN before the queue is filled: threads still alive from an earlier test take even
        // them from the queue, and 18 jobs came faster than the threads woke; 2026-12-25)
        repeat(2) { assertTrue(Jobs.submit("fill-$it", job), "job $it refused") }
        assertTrue(two.await(10, TimeUnit.SECONDS), "two run")
        repeat(Jobs.QUEUE) { assertTrue(Jobs.submit("fill-${it + 2}", job), "job ${it + 2} refused") }
        assertFalse(Jobs.submit("one-too-many") {}, "the queue must stay bounded")
        gate.countDown()
        assertTrue(done.await(10, TimeUnit.SECONDS), "every accepted job runs")
        assertEquals(2, most.get(), "two threads, never more")
        assertTrue(Jobs.submit("after") {}, "accepts again once the queue drained")
    }

    @Test
    fun an_error_reaches_the_crash_handler_with_the_jobs_name() {
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        val seen = AtomicReference<String>()
        val got = CountDownLatch(1)
        Thread.setDefaultUncaughtExceptionHandler { t, e -> seen.set("${t.name}: ${e.message}"); got.countDown() }
        try {
            Jobs.submit("boom") { error("broken") }
            assertTrue(got.await(10, TimeUnit.SECONDS), "the error was swallowed")
            assertEquals("job-boom: broken", seen.get())
            // the pool goes on after it
            val ok = CountDownLatch(1)
            assertTrue(Jobs.submit("next") { ok.countDown() })
            assertTrue(ok.await(10, TimeUnit.SECONDS))
        } finally {
            Thread.setDefaultUncaughtExceptionHandler(previous)
        }
    }
}
