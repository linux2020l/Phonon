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
 * A camera heard live (the core's live.rs, DECISIONS E16), in the picture's panel. Its pieces come whole, each of ~2 s, so
 * the first waits [LEAD_S] for the next one's delays; a lost piece keeps the last frame until the next. Nothing is saved.
 */
object LiveModel {
    private const val LEAD_S = 0.6
    /** Nothing new for so long: it is over. */
    private const val OVER_S = 12.0

    /** The last frame; null: no live video. */
    var frame by mutableStateOf<ImageBitmap?>(null)
        private set
    var view by mutableStateOf<LiveView?>(null)
        private set
    /** No more pieces come. */
    var over by mutableStateOf(false)
        private set

    private val lock = Any()
    private var turn = 0
    private var playing: CoreReceiver? = null

    /** A piece came to [r], or is known to be lost (its decoder thread). */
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
        while (mine(me)) {
            val f = r.liveNext()
            if (f == null) {
                if (System.nanoTime() - last > OVER_S * 1e9) return
                Thread.sleep(30)
                continue
            }
            val v = r.live() ?: return
            if (v.id != id) { id = v.id; zero = System.nanoTime() + ((LEAD_S - f.atS) * 1e9).toLong() }
            // more than a piece and a half waits (a pause in this program, another clock): a little faster until it does not
            if (RxModel.listening && v.waitingS > 1.5 * PIECE_S) zero -= (0.15e9 / v.fps).toLong()
            val pic = PlatformImages.imageBitmap(f.pixels)
            val late = System.nanoTime() - zero - (f.atS * 1e9).toLong()
            if (late > 300_000_000) zero += late else if (late < 0) Thread.sleep(-late / 1_000_000)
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

    private const val PIECE_S = 2.5
}
