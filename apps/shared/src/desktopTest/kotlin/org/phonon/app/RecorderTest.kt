package org.phonon.app

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import javax.sound.sampled.Mixer
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/**
 * Stability plan C4a: an input that cannot be opened is reported through onError, once,
 * from the recorder's thread; nothing is thrown at the caller (the button's click) and no
 * block arrives. (A device that vanishes while recording needs real hardware: tested live.)
 */
class RecorderTest {
    private class Missing : Mixer.Info("no such input", "test", "none", "0")

    @Test
    fun an_input_that_cannot_be_opened_is_reported_not_thrown() {
        val r = Recorder()
        val errors = AtomicInteger()
        val blocks = AtomicInteger()
        var reason = ""
        val done = CountDownLatch(1)
        r.start(0, AudioDevice(Missing(), "no such input"), { blocks.incrementAndGet() }) {
            reason = it
            errors.incrementAndGet()
            done.countDown()
        }
        assertTrue(done.await(5, TimeUnit.SECONDS), "no onError")
        Thread.sleep(200)
        assertEquals(1, errors.get(), "onError more than once")
        assertEquals(0, blocks.get())
        assertTrue(reason.isNotEmpty())
        r.stop()
    }

    /** ROADMAP 1 bug 1: a saved input missing today is flagged (the caller says so and
     *  records the default microphone), never silently replaced. */
    @Test
    fun a_saved_input_missing_today_is_flagged() {
        val list = listOf(AudioDevice(null, SYSTEM_DEFAULT), AudioDevice(Loopback("Speakers"), "Loopback: Speakers"))
        findInput("Loopback: Speakers", list).let { assertEquals("Loopback: Speakers", it.device?.label); assertTrue(!it.missing) }
        findInput(SYSTEM_DEFAULT, list).let { assertEquals(null, it.device?.ref); assertTrue(!it.missing) }
        findInput("Loopback: Headphones", list).let { assertEquals(null, it.device); assertTrue(it.missing) }
    }

    /** The followed loopback (Windows' default output) is offered first among the loopbacks. */
    @Test
    fun the_followed_loopback_is_offered() {
        val lbs = AudioDevices.inputs().filter { it.ref is Loopback }
        if (lbs.isEmpty()) return                       // no output device on this machine
        assertEquals(AudioDevices.LOOPBACK_DEFAULT, lbs.first().label)
        assertEquals("", (lbs.first().ref as Loopback).output)
    }
}
