package org.phonon.app

import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * Between the microphone's thread and the work done with each block (UI rework C1, RULES 1:
 * nothing but reading on the microphone thread). The reader [offer]s a block and goes back
 * to reading at once; a thread of the pump's own calls the work: a reader busy with a WAV
 * write or the waterfall would lose sound.
 *
 * Bounded (RULES 1): [capacity] blocks wait (2 s at the usual 40 ms blocks). When the work
 * falls further behind, a block is dropped and counted ([lostMs]), never silently. The same
 * for sound the system dropped before the reader had it ([SoundClock]).
 * [timing] keeps how evenly the blocks came (the gaps between them), for the log.
 */
class ChunkPump(name: String, private val work: (ByteArray) -> Unit, private val onError: (String) -> Unit,
                capacity: Int = 50) {
    private val q = ArrayBlockingQueue<ByteArray>(capacity)
    @Volatile private var running = true
    @Volatile private var droppedMs = 0.0
    private val clock = SoundClock()
    val lostMs: Double get() = droppedMs + clock.lostMs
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
        clock.block(now / 1e6, block.size / 2 / 48.0)
        if (!q.offer(block)) droppedMs += block.size / 2 / 48.0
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

/**
 * Sound lost before the reader got it: a full input buffer drops the oldest without a word (run 59: 25 ms at a time,
 * a block of a picture each). The only sign is the clock: so much less sound than time has passed. A block that waits in
 * the buffer comes later and is no loss, so of every [WINDOW_MS] the least delay counts; it jumps where sound was lost,
 * and creeps with the difference of the two clocks (30 ppm: 0.06 ms a window), which is no loss either.
 */
class SoundClock {
    @Volatile var lostMs = 0.0
        private set
    private var from = Double.NaN       // of the first block's end; the sound since then
    private var sound = 0.0
    private var least = Double.POSITIVE_INFINITY
    private var windowEnd = 0.0
    private var before = Double.NaN     // the least delay of the window before

    /** A block of [ms] of sound was read at [nowMs]. */
    fun block(nowMs: Double, ms: Double) {
        if (from.isNaN()) { from = nowMs; windowEnd = nowMs + WINDOW_MS; return }
        sound += ms
        least = minOf(least, nowMs - from - sound)
        if (nowMs < windowEnd) return
        // (back again: it was a wait longer than a window, not a loss)
        if (!before.isNaN() && kotlin.math.abs(least - before) > STEP_MS) lostMs = maxOf(0.0, lostMs + least - before)
        before = least
        least = Double.POSITIVE_INFINITY
        windowEnd = nowMs + WINDOW_MS
    }

    private companion object {
        const val WINDOW_MS = 2000.0
        const val STEP_MS = 8.0
    }
}
