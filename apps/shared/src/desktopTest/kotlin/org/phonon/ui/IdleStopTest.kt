package org.phonon.ui

import org.phonon.ui.IdleStop.Step
import kotlin.test.Test
import kotlin.test.assertEquals

/** The listening that ends by itself (no microphone: the clock is the sound heard). */
class IdleStopTest {
    private val hour = 3600.0

    /** Runs the clock in 0.1 s pieces from..to and returns what happened, with its second. */
    private fun run(i: IdleStop, from: Int, to: Int, limit: Double): List<Pair<Step, Int>> {
        val out = mutableListOf<Pair<Step, Int>>()
        for (n in from * 10 until to * 10) {
            val s = i.tick(n / 10.0, limit)
            if (s != Step.None) out += s to n / 10
            if (s == Step.Stop) break
        }
        return out
    }

    @Test
    fun warnsTenMinutesBeforeThenStops() {
        assertEquals(listOf(Step.Warn to 6600, Step.Stop to 7200), run(IdleStop(), 0, 8000, 2 * hour))
    }

    @Test
    fun aReceptionStartsTheTimeAgain() {
        val i = IdleStop()
        assertEquals(listOf(Step.Warn to 3000), run(i, 0, 3500, hour))
        i.touch()
        assertEquals(listOf(Step.Resume to 3500, Step.Warn to 6500, Step.Stop to 7100), run(i, 3500, 9000, hour))
    }

    @Test
    fun neverMeansNever() {
        assertEquals(emptyList(), run(IdleStop(), 0, 100_000, 0.0))
    }

    /** "Never" chosen in Settings after the warning takes the warning back. */
    @Test
    fun neverChosenAfterTheWarning() {
        val i = IdleStop()
        run(i, 0, 3100, hour)
        assertEquals(listOf(Step.Resume to 3100), run(i, 3100, 20_000, 0.0))
    }
}
