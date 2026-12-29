package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import org.phonon.app.CoreReceiver
import org.phonon.app.LiveView
import org.phonon.app.PlatformImages
import kotlin.concurrent.thread

/**
 * A camera heard live (the core's live.rs, DECISIONS E17), in the picture's panel. A block's frames come together, a key frame takes
 * longer than the others: the sender says how much later than the promptest one a frame may come, so much is held back from the start
 * and the delay stays the same. A frame later than that moves the clock once, for good. After a loss the last frame stays until the next key frame. Nothing is saved.
 */
object LiveModel {
    /** Added when a frame came too late all the same. */
    private const val SPARE_S = 0.15
    /** No frame waits longer: a jump in the numbers is not waited out. */
    private const val MOST_S = 10.0
    /** Nothing new for so long: it is over. */
    private const val OVER_S = 12.0

    /** The last frame; null: no live video. */
    var frame by mutableStateOf<ImageBitmap?>(null)
        private set
    var view by mutableStateOf<LiveView?>(null)
        private set
    /** No more comes. */
    var over by mutableStateOf(false)
        private set

    private val lock = Any()
    private var turn = 0
    private var playing: CoreReceiver? = null

    /** A block came to [r] (its decoder thread). */
    fun arrived(r: CoreReceiver) {
        val v = runCatching { r.live() }.getOrNull() ?: return
        val me = synchronized(lock) {
            if (playing === r) null else { playing = r; ++turn }
        }
        RxModel.post { if (synchronized(lock) { playing === r }) { view = v; over = false } }
        if (me != null) thread(name = "live", isDaemon = true) {
            runCatching { run(r, me) }.onFailure { org.phonon.app.AppLog.event("live: ${it.message}") }
            synchronized(lock) { if (turn == me) playing = null }
            post(me) { over = true }
        }
    }

    /** Another content comes, or the screen is cleared. On the UI thread. */
    fun reset() {
        synchronized(lock) { turn++; playing = null }
        val old = frame
        frame = null; view = null; over = false
        old?.let(PlatformImages::release)
    }

    private fun mine(me: Int) = synchronized(lock) { turn == me }
    private fun post(me: Int, f: () -> Unit) = RxModel.post { if (mine(me)) f() }

    /** Second 0 for the clock: the reserve after the promptest frame there is until the first one, of second [at], is due. Waits till then. */
    private fun begin(r: CoreReceiver, me: Int, at: Double): Long {
        var zero = Long.MAX_VALUE
        while (mine(me)) {
            val v = r.live() ?: break
            zero = minOf(zero, System.nanoTime() + ((v.reserveS - v.waitingS - at) * 1e9).toLong())
            if (zero + (at * 1e9).toLong() - System.nanoTime() < 50_000_000) break
            Thread.sleep(30)
        }
        return if (zero == Long.MAX_VALUE) System.nanoTime() else zero
    }

    private fun run(r: CoreReceiver, me: Int) {
        var zero = 0L                           // when second 0 of the stream was on the screen
        var last = System.nanoTime()            // the last frame came
        var id = -1
        while (mine(me)) {
            val f = r.liveNext()
            if (f == null) {
                if (System.nanoTime() - last > OVER_S * 1e9) return
                Thread.sleep(30)
                continue
            }
            val v = r.live() ?: return
            if (v.id != id) {
                id = v.id
                zero = System.nanoTime() - (f.atS * 1e9).toLong()
                // (a recording is all there: nothing to hold back for)
                if (RxModel.listening) zero = begin(r, me, f.atS)
            }
            val pic = PlatformImages.imageBitmap(f.pixels)
            val early = (zero + (f.atS * 1e9).toLong() - System.nanoTime()) / 1e9
            if (early > MOST_S) zero -= (early * 1e9).toLong()
            else if (early < 0) zero += ((SPARE_S - early) * 1e9).toLong()
            else Thread.sleep((early * 1000).toLong())
            last = System.nanoTime()
            RxModel.post {
                if (mine(me)) {
                    val old = frame
                    frame = pic
                    old?.let(PlatformImages::release)
                } else PlatformImages.release(pic)
            }
        }
    }
}
