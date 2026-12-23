package org.phonon.app

import org.phonon.ui.Incoming
import org.phonon.ui.QState
import org.phonon.ui.QueueSender
import org.phonon.ui.TxQueue
import java.util.Collections
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** The transmit queue's own logic, with a fake transmitter (no core, no sound). */
class QueueTest {
    private val log = Collections.synchronizedList(mutableListOf<String>())

    private inner class Fake(val failOn: String? = null, val sendMs: Long = 30, val outputError: String? = null) : QueueSender {
        @Volatile var stopped = false
        override fun prepare(item: Incoming.Item): String? { log += "prepare ${item.name}"; return if (item.name == failOn) "bad file" else null }
        override fun send(onProgress: (Double, Double) -> Unit): String? {
            log += "send"
            val until = System.currentTimeMillis() + sendMs
            while (!stopped && System.currentTimeMillis() < until) Thread.sleep(2)
            return outputError
        }
        override fun stop() { stopped = true }
    }

    private fun item(n: String) = Incoming.Item(n, 10) { ByteArray(10).inputStream() }

    private fun waitIdle() {
        val until = System.currentTimeMillis() + 10_000
        while (TxQueue.running && System.currentTimeMillis() < until) Thread.sleep(5)
        assertTrue(!TxQueue.running, "the queue ended")
    }

    @BeforeTest
    fun setUp() { TxQueue.ui = { it() }; TxQueue.clear() }

    @AfterTest
    fun tearDown() { TxQueue.clear() }

    @Test
    fun sendsInOrderSkipsAFailureAndPausesBetween() {
        TxQueue.sender = Fake(failOn = "b.png")
        TxQueue.add(listOf(item("a.txt"), item("b.png"), item("c.zip")))
        val t0 = System.currentTimeMillis()
        TxQueue.start(gapS = 0.2)
        waitIdle()
        assertEquals(listOf("prepare a.txt", "send", "prepare b.png", "prepare c.zip", "send"), log.toList())
        assertEquals(listOf(QState.Sent, QState.Failed, QState.Sent), TxQueue.entries.map { it.state })
        assertEquals("bad file", TxQueue.entries[1].note)
        // two sends of 30 ms and one pause of 0.2 s between them (the failed one sent nothing)
        assertTrue(System.currentTimeMillis() - t0 >= 250, "the pause was kept")
    }

    @Test
    fun stopLeavesTheRestWaiting() {
        val fake = Fake(sendMs = 5_000)
        TxQueue.sender = fake
        TxQueue.add(listOf(item("a"), item("b"), item("c")))
        TxQueue.start(gapS = 0.0)
        while (TxQueue.entries[0].state != QState.Sending) Thread.sleep(2)
        TxQueue.stop()
        waitIdle()
        assertEquals(listOf(QState.Stopped, QState.Waiting, QState.Waiting), TxQueue.entries.map { it.state })
        assertEquals(2, TxQueue.waiting())
    }

    /** The output fails (the author, 2026-12-23): the queue stops and says why, the rest stays waiting:
     *  the next file could go to the speakers. Send queue again goes on with the rest. */
    @Test
    fun aDeadOutputStopsTheQueue() {
        TxQueue.sender = Fake(outputError = "gone")
        TxQueue.add(listOf(item("a"), item("b"), item("c")))
        TxQueue.start(gapS = 0.0)
        waitIdle()
        assertEquals(listOf("prepare a", "send"), log.toList())
        assertEquals(listOf(QState.Failed, QState.Waiting, QState.Waiting), TxQueue.entries.map { it.state })
        assertEquals("gone", TxQueue.entries[0].note)
        assertTrue("gone" in TxQueue.note, TxQueue.note)
        TxQueue.sender = Fake()
        TxQueue.start(gapS = 0.0)
        waitIdle()
        assertEquals(listOf(QState.Failed, QState.Sent, QState.Sent), TxQueue.entries.map { it.state })
        assertEquals("", TxQueue.note)
    }

    /** Audit S5: the cable pulled out on the phone: the queue stops and says why, the rest stays waiting. What
     *  goes on beside it (another app's sound) is only said. */
    @Test
    fun anUnpluggedOutputStopsTheQueueWithWords() {
        TxQueue.sender = Fake(sendMs = 5_000)
        TxQueue.add(listOf(item("a"), item("b")))
        TxQueue.start(gapS = 0.0)
        while (TxQueue.entries[0].state != QState.Sending) Thread.sleep(2)
        org.phonon.ui.Notices.whileSending("another app")
        assertEquals("another app", TxQueue.note)
        assertEquals(QState.Sending, TxQueue.entries[0].state)
        org.phonon.ui.Notices.stopSending("unplugged")
        waitIdle()
        assertEquals("unplugged", TxQueue.note)
        assertEquals(listOf(QState.Stopped, QState.Waiting), TxQueue.entries.map { it.state })
    }

    /** While a file is on air, the sending notification names it, n of m; the platform is
     *  told when the queue starts and when it ends (Notices). */
    @Test
    fun theSendingNoticeFollowsTheQueue() {
        val seen = Collections.synchronizedList(mutableListOf<String>())
        val onAir = Collections.synchronizedList(mutableListOf<Boolean>())
        val hook = org.phonon.ui.UiHooks.sendingChanged
        org.phonon.ui.UiHooks.sendingChanged = { onAir += it }
        try {
            TxQueue.sender = object : QueueSender {
                override fun prepare(item: Incoming.Item): String? = null
                override fun send(onProgress: (Double, Double) -> Unit): String? {
                    onProgress(5.0, 20.0)
                    org.phonon.ui.Notices.sending()?.let { seen += it.title + " | " + it.text }
                    return null
                }
                override fun stop() {}
            }
            TxQueue.add(listOf(item("a.png"), item("b.zip")))
            TxQueue.start(gapS = 0.0)
            waitIdle()
        } finally { org.phonon.ui.UiHooks.sendingChanged = hook }
        assertEquals(listOf("Sending 1 of 2 | a.png · 0:05 / 0:20", "Sending 2 of 2 | b.zip · 0:05 / 0:20"), seen.toList())
        assertEquals(listOf(true, false), onAir.toList())
    }

    @Test
    fun holdsAtMostFifty() {
        TxQueue.add((1..60).map { item("f$it") })
        assertEquals(TxQueue.MAX_ITEMS, TxQueue.entries.size)
        assertTrue(TxQueue.note.isNotEmpty(), "the refused ones are mentioned")
        TxQueue.clear()
        assertEquals(0, TxQueue.entries.size)
    }
}
