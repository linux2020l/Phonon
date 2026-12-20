package org.phonon.ui

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlin.test.Test
import kotlin.test.assertEquals

/** The constellation shown by itself after a reception: when it comes and when it goes. */
class PointsPeekTest {
    // the test's clock: each wait lasts until the test lets it pass
    private val pass = Channel<Unit>()
    private val waits = mutableListOf<Long>()
    private val peek = PointsPeek(CoroutineScope(Dispatchers.Unconfined)) { waits += it; pass.receive() }
    private fun tick() = assertEquals(true, pass.trySend(Unit).isSuccess, "nothing waits")

    @Test
    fun tenSecondsThenTheWaterfall() {
        peek.ended { true }
        assertEquals(false, peek.on, "not before the quiet moment")
        tick()
        assertEquals(true, peek.on)
        tick()
        assertEquals(false, peek.on)
        assertEquals(listOf(PointsPeek.QUIET_MS, PointsPeek.SHOW_MS), waits)
    }

    /** The real core's events: the postamble comes after "done" and looked like a new
     *  transmission, so on the phone the points never came up (2026-12-05). */
    @Test
    fun aRealReceptionShowsItsPoints() {
        val tx = org.phonon.app.CoreTransmitter()
        tx.encodeFile("CQ de N0CALL".toByteArray(), "message.txt", true, "ultra-16qam")
        tx.build(org.phonon.app.BuildOptions("ultra-16qam"))
        val wav = java.io.File.createTempFile("peek", ".wav")
        tx.signalSave(wav.path, "left", 0.8, false)
        val hook = UiHooks.openStream
        try {
            UiHooks.openStream = { _, cb -> cb(wav.inputStream(), wav.name, wav.length()) }
            RxModel.result = null
            RxModel.openRecording()
            val t0 = System.currentTimeMillis()
            while (!RxModel.peek.on && System.currentTimeMillis() - t0 < 60_000) Thread.sleep(50)
            assertEquals(true, RxModel.peek.on)
            Thread.sleep(500)
            assertEquals(true, RxModel.peek.on, "it stays (not listening)")
            assertEquals(4, RxModel.constellation.first().bpc)
        } finally {
            UiHooks.openStream = hook
            wav.delete()
            RxModel.peek.hide()
        }
    }

    /** An M-FSK block arriving: shown at once, gone 5 s after its symbols stop coming. */
    @Test
    fun aLiveMapStaysWhileItsSymbolsCome() {
        peek.live()
        assertEquals(true, peek.on)
        peek.live()                                 // more symbols: the idle wait again
        tick()
        assertEquals(false, peek.on)
        assertEquals(listOf(PointsPeek.LIVE_IDLE_MS, PointsPeek.LIVE_IDLE_MS), waits)
    }

    /** The real core: an fsk16 text read from a WAV shows its block's symbol map, decoded
     *  (the tones sent known, every symbol there). */
    @Test
    fun aRealMfskReceptionShowsItsSymbolMap() {
        val tx = org.phonon.app.CoreTransmitter()
        tx.encodeFile("CQ de N0CALL, a text long enough for a long block".repeat(3).toByteArray(), "message.txt", true, "fsk16")
        tx.build(org.phonon.app.BuildOptions("fsk16"))
        val wav = java.io.File.createTempFile("peek", ".wav")
        tx.signalSave(wav.path, "left", 0.8, false)
        val hook = UiHooks.openStream
        try {
            UiHooks.openStream = { _, cb -> cb(wav.inputStream(), wav.name, wav.length()) }
            RxModel.result = null
            RxModel.openRecording()
            val t0 = System.currentTimeMillis()
            fun decoded() = RxModel.constellation.firstOrNull()?.symbols?.decoded == true
            while (!(RxModel.peek.on && decoded()) && System.currentTimeMillis() - t0 < 60_000) Thread.sleep(50)
            val m = RxModel.constellation.first().symbols!!
            assertEquals(true, RxModel.peek.on)
            assertEquals(16, m.tones)
            assertEquals(m.symbols, m.picked.size)
            assertEquals(0, m.wrong, "a clean WAV")
        } finally {
            UiHooks.openStream = hook
            wav.delete()
            RxModel.peek.hide()
        }
    }

    /** A tap away from the points keeps them away: neither a live map nor the end of the
     *  reception brings them back; the next transmission does (the author, 2026-12-20: the
     *  M-FSK map, asked 4 times a second, came back after each tap). */
    @Test
    fun aTapAwayKeepsThemAwayUntilTheNextTransmission() {
        peek.live()
        tick()                                      // (its idle wait)
        peek.dismiss()
        peek.live()
        assertEquals(false, peek.on, "a live map after the tap")
        peek.ended { true }
        assertEquals(false, pass.trySend(Unit).isSuccess, "no timer after the tap")
        assertEquals(false, peek.on)
        peek.next()                                 // a new transmission
        peek.live()
        assertEquals(true, peek.on)
    }

    /** The real core, several fsk16 blocks: tapped away while the first block's map shows,
     *  it stays away to the end (no "preamble" between the blocks resets the tap). */
    @Test
    fun aTapAwayHoldsThroughARealMfskTransmission() {
        val tx = org.phonon.app.CoreTransmitter()
        tx.encodeFile("CQ de N0CALL, a text long enough for several blocks ".repeat(40).toByteArray(), "message.txt", true, "fsk16")
        tx.build(org.phonon.app.BuildOptions("fsk16"))
        val wav = java.io.File.createTempFile("peek", ".wav")
        tx.signalSave(wav.path, "left", 0.8, false)
        val hook = UiHooks.openStream
        try {
            UiHooks.openStream = { _, cb -> cb(wav.inputStream(), wav.name, wav.length()) }
            RxModel.result = null
            RxModel.openRecording()
            val t0 = System.currentTimeMillis()
            while (!RxModel.peek.on && System.currentTimeMillis() - t0 < 60_000) Thread.sleep(5)
            assertEquals(true, RxModel.peek.on, "the live map came up")
            RxModel.peek.dismiss()
            var cameBack = false
            while (RxModel.result == null && System.currentTimeMillis() - t0 < 120_000) {
                if (RxModel.peek.on) cameBack = true
                Thread.sleep(5)
            }
            Thread.sleep(1000)                      // (the end's quiet moment)
            assertEquals(true, RxModel.result != null, "the reception ended")
            assertEquals(false, cameBack || RxModel.peek.on, "it came back after the tap")
            assertEquals(true, RxModel.constellation.first().symbols!!.picked.size > 0)
        } finally {
            UiHooks.openStream = hook
            wav.delete()
            RxModel.peek.next()
        }
    }

    @Test
    fun itStaysWhenListeningHasStopped() {
        peek.ended { false }
        tick(); tick()
        assertEquals(true, peek.on)
        peek.hide()                                 // the next listening
        assertEquals(false, peek.on)
    }

    @Test
    fun aNewTransmissionEndsIt() {
        peek.ended { true }
        peek.hide()                                 // at once: it never comes up (no blinking)
        assertEquals(false, pass.trySend(Unit).isSuccess, "the timer is cancelled")
        assertEquals(false, peek.on)
        peek.ended { true }
        tick()
        peek.hide()                                 // while it is shown
        assertEquals(false, peek.on)
    }

    @Test
    fun theLastReceptionsTimerDoesNotEndTheNextOnes() {
        peek.ended { true }
        tick()
        peek.ended { true }                         // another one: its own ten seconds
        tick()                                      // (its quiet moment, not the old timer's end)
        assertEquals(true, peek.on)
        tick()
        assertEquals(false, peek.on)
    }
}
