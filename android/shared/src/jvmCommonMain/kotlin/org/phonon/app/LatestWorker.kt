package org.phonon.app

import kotlin.concurrent.thread

/**
 * Runs jobs one at a time on a thread of its own, the latest first: a job submitted while
 * another runs waits, and a newer one replaces it (stability plan C4b / C4c). Used where
 * only the newest request matters and doing several at once costs memory: encoding the
 * picture to send after each change of a setting (an 8K photo is ~130 MB per copy: every
 * move of a slider started one more before), and drawing the picture being received.
 *
 * The job that runs is never interrupted; once it ends, the newest waiting one runs. The
 * thread ends when nothing waits and starts again on the next submit. A job's exception
 * (or OutOfMemoryError) is the job's own business: it is swallowed here so that the worker
 * goes on; jobs report their errors themselves.
 */
class LatestWorker(private val name: String) {
    private val lock = Object()
    private var waiting: (() -> Unit)? = null
    private var busy = false

    fun submit(job: () -> Unit) {
        synchronized(lock) {
            waiting = job
            if (busy) return        // the running thread takes it when its job ends
            busy = true
        }
        thread(name = name, isDaemon = true) {
            while (true) {
                val next = synchronized(lock) {
                    val j = waiting
                    waiting = null
                    if (j == null) busy = false
                    j
                } ?: break
                try {
                    next()
                } catch (_: Throwable) {
                }
            }
        }
    }
}
