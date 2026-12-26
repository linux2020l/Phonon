package org.phonon.app

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import javax.swing.SwingUtilities
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** The PC's file dialogs, with a dialog of the test's own (none is opened). */
class PcDialogsTest {
    @Test
    fun oneThatClosedByItself() {
        var now = 0L
        fun asked(vararg answers: Pair<Long, String>): Pair<String, Int> {
            var n = 0
            return PcDialogs.answer("open", { answers[n++].let { (ms, path) -> now += ms; path } }, { now }) to n
        }
        assertEquals("" to 1, asked(2000L to ""), "cancelled")
        assertEquals("a.png" to 1, asked(100L to "a.png"))
        assertEquals("a.png" to 2, asked(80L to "", 3000L to "a.png"))
        assertEquals("" to 2, asked(80L to "", 80L to ""), "once more, not for ever")
    }

    @Test
    fun besideTheWindow() {
        val (closed, done) = CountDownLatch(1) to CountDownLatch(2)
        val seen = mutableListOf<String>()
        fun ask(name: String) = PcDialogs.ask(name, { closed.await(10, TimeUnit.SECONDS); name }) { path ->
            val beside = !SwingUtilities.isEventDispatchThread();
            { seen += "$path $beside ${SwingUtilities.isEventDispatchThread()}"; done.countDown() }
        }
        SwingUtilities.invokeAndWait { ask("first"); ask("second") }     // (it returns at once; the second is not opened)
        closed.countDown()
        assertTrue(!done.await(500, TimeUnit.MILLISECONDS))
        SwingUtilities.invokeAndWait { ask("third") }
        assertTrue(done.await(10, TimeUnit.SECONDS))
        assertEquals(listOf("first true true", "third true true"), seen)
    }
}
