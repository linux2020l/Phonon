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
 * longer than the others: a frame that is late moves the clock, so that the next ones wait as long; what waits longer than it
 * must for some seconds is shown a little faster. After a loss the last frame stays until the next key frame. Nothing is saved.
 */
object LiveModel {
    /** The least that waits, once the clock has settled, and how long it is watched before it runs faster. */
    private const val SPARE_S = 0.15
    private const val WATCH_S = 8.0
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

    private fun run(r: CoreReceiver, me: Int) {
        var zero = 0L                           // when second 0 of the stream was on the screen
        var last = System.nanoTime()            // the last frame came
        var id = -1
        var least = Double.MAX_VALUE            // the shortest a frame waited since [since]
        var since = last
        var faster = 0.0                        // s to make up
        while (mine(me)) {
            val f = r.liveNext()
            if (f == null) {
                if (System.nanoTime() - last > OVER_S * 1e9) return
                Thread.sleep(30)
                continue
            }
            val v = r.live() ?: return
            if (v.id != id) { id = v.id; zero = System.nanoTime() - (f.atS * 1e9).toLong(); least = Double.MAX_VALUE; since = System.nanoTime(); faster = 0.0 }
            val pic = PlatformImages.imageBitmap(f.pixels)
            // (a recording comes faster than it is seen: nothing to catch up with)
            if (RxModel.listening && faster > 0) { val s = 0.15 / v.fps; zero -= (s * 1e9).toLong(); faster -= s }
            val early = (zero + (f.atS * 1e9).toLong() - System.nanoTime()) / 1e9
            least = minOf(least, early)
            if (System.nanoTime() - since > WATCH_S * 1e9) {
                faster = maxOf(0.0, least - SPARE_S)
                least = Double.MAX_VALUE; since = System.nanoTime()
            }
            if (early > MOST_S) { zero -= (early * 1e9).toLong(); faster = 0.0 }
            else if (early < 0) { zero += ((SPARE_S - early) * 1e9).toLong(); faster = 0.0 } else Thread.sleep((early * 1000).toLong())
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
