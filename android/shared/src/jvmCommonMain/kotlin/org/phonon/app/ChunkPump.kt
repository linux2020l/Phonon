package org.phonon.app

import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * Between the microphone's thread and the work done with each block (UI rework C1, RULES 1:
 * nothing but reading on the microphone thread). The reader [offer]s a block and goes back
 * to reading at once; a thread of the pump's own calls the work. The PC's input line holds
 * only 100 ms (a larger one hands blocks over in bursts: the waterfall and the meters jumped
 * 4 times a second), so a reader busy with a WAV write or the waterfall could lose sound.
 *
 * Bounded (RULES 1): [capacity] blocks wait (2 s at the usual 40 ms blocks). When the work
 * falls further behind, a block is dropped and counted ([lostMs]), never silently.
 * [timing] keeps how evenly the blocks came (the gaps between them), for the log.
 */
class ChunkPump(name: String, private val work: (ByteArray) -> Unit, private val onError: (String) -> Unit,
                capacity: Int = 50) {
    private val q = ArrayBlockingQueue<ByteArray>(capacity)
    @Volatile private var running = true
    @Volatile var lostMs = 0.0
        private set
    private val gaps = ArrayList<Double>()      // ms between blocks (the reader's side), at most 1 h of them
    private var last = 0L

    private val worker = thread(name = name, isDaemon = true) {
        try {
            while (running || q.isNotEmpty()) {
                val b = q.poll(100, TimeUnit.MILLISECONDS) ?: continue
                work(b)
            }
        } catch (e: Throwable) {
            running = false
            q.clear()
            onError(e.message ?: e.toString())
        }
    }

    /** From the reader: never waits. */
    fun offer(block: ByteArray) {
        val now = System.nanoTime()
        if (last != 0L && gaps.size < 90_000) synchronized(gaps) { gaps.add((now - last) / 1e6) }
        last = now
        if (!running) return
        if (!q.offer(block)) lostMs += block.size / 2 / 48.0
    }

    /** No more blocks; what waits is still worked off (on the pump's thread). */
    fun close() { running = false }

    /** "N blocks, gaps median X / max Y ms, bursts Z, lost W ms" (blocks closer than 2 ms = a burst). */
    fun timing(): String = synchronized(gaps) {
        if (gaps.isEmpty()) return "no blocks"
        val s = gaps.sorted()
        String.format(java.util.Locale.US, "%d blocks, gaps median %.0f / max %.0f ms, bursts %d, lost %.0f ms",
            gaps.size + 1, s[s.size / 2], s.last(), gaps.count { it < 2 }, lostMs)
    }
}
