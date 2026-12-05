package org.phonon.app

import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger

/**
 * One bounded executor for the models' one-shot jobs (DECISIONS I8): save-as, trust a key,
 * open sealed content, analyse a probe, compute rates, write a WAV, load the networks.
 * Before, each of them started a thread of its own per click (RULES 1: no thread per
 * event, no unbounded queue).
 *
 * Why a pool of 2 and a queue of 16: a job here is a user's click (a few at a time at most);
 * two threads let a quick save not wait behind a probe analysis of a few seconds; 16 waiting
 * jobs is far more than a person clicks ahead. When the queue is full, [submit] refuses the
 * job (returns false) instead of growing: the caller tells the user ("busy, try again").
 *
 * Not for long-lived loops with their own lifecycle (player, recorder, decoder, the TX
 * queue, ChunkPump) nor for "only the newest counts" work: that is [LatestWorker].
 *
 * A job's exception is NOT swallowed: it reaches the thread's uncaught-exception handler,
 * i.e. CrashReport, as it did with a thread per job; the pool replaces the thread.
 */
object Jobs {
    private const val THREADS = 2
    const val QUEUE = 16
    private val count = AtomicInteger()

    private val pool = ThreadPoolExecutor(
        THREADS, THREADS, 30, TimeUnit.SECONDS, ArrayBlockingQueue(QUEUE),
        { r -> Thread(r, "job-${count.incrementAndGet()}").apply { isDaemon = true } },
        ThreadPoolExecutor.AbortPolicy(),
    ).apply { allowCoreThreadTimeOut(true) }      // idle: no threads kept

    /** Jobs running or waiting now (a test waits for 0: the pool is shared by the whole app,
     *  e.g. an earlier test's recording loads the neural decoders here). */
    internal fun busy(): Int = pool.activeCount + pool.queue.size

    /** Run [job] on the pool; false when the queue is full (the job is not run). [name]
     *  is the thread's name while the job runs (for stack dumps and crash reports). */
    fun submit(name: String, job: () -> Unit): Boolean = try {
        pool.execute {
            val t = Thread.currentThread()
            val old = t.name
            t.name = "job-$name"
            job()               // a throw leaves the job's name on the dying thread (CrashReport)
            t.name = old
        }
        true
    } catch (_: RejectedExecutionException) {
        System.err.println("Jobs: queue full, '$name' not run")
        false
    }
}
