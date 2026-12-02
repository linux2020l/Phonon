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

}
