package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import org.phonon.app.CoreReceiver
import org.phonon.app.PlatformImages
import org.phonon.app.VideoView
import kotlin.concurrent.thread

/**
 * The video in the picture's panel, played while it still arrives (the core's video.rs, DECISIONS E15). It starts with
 * [LEAD_S] seconds in hand, waits when it runs out, and can be played again. The core decodes on this player's own thread;
 * the screen gets finished pictures.
 */
object VideoModel {
    /** Seconds in hand before the start, and after a wait. */
    const val LEAD_S = 3.0

    /** What is shown; null: no video. */
    var frame by mutableStateOf<ImageBitmap?>(null)
        private set
    var view by mutableStateOf<VideoView?>(null)
        private set
    /** Shown up to here, seconds. */
    var at by mutableStateOf(0.0)
        private set
    /** Not moving: too little has arrived. */
    var waiting by mutableStateOf(false)
        private set
    /** Played to its end. */
    var ended by mutableStateOf(false)
        private set

    private val lock = Any()
    private var turn = 0                        // counts the players; only the newest one goes on
    private var playing: CoreReceiver? = null
    private var played = -1L                    // the content played last (VideoView.content)
    @Volatile private var over = false          // nothing more of it comes

    /** Something of a file came to [r] (its decoder thread); [last]: the transmission has ended. */
    fun arrived(r: CoreReceiver, last: Boolean = false) {
        if (last) over = true
        synchronized(lock) { if (playing != null) return }
        val v = runCatching { r.video() }.getOrNull() ?: return
        if (v.content != played) play(r, v)
    }

    /** From the start again. */
    fun again() {
        val r = RxModel.videoSource() ?: return
        thread(name = "video-again", isDaemon = true) { runCatching { r.video() }.getOrNull()?.let { play(r, it) } }
    }

    /** Another content comes, or the screen is cleared. On the UI thread. */
    fun reset() {
        synchronized(lock) { turn++; playing = null; played = -1 }
        over = false
        val old = frame
        frame = null; view = null; at = 0.0; waiting = false; ended = false
        old?.let(PlatformImages::release)
    }

    private fun play(r: CoreReceiver, first: VideoView) {
        val me = synchronized(lock) {
            if (playing != null) return
            playing = r; played = first.content
            ++turn
        }
        thread(name = "video", isDaemon = true) {
            // (an exception: the receiver was closed under it, another session began)
            runCatching { run(r, me) }.onFailure { org.phonon.app.AppLog.event("video: ${it.message}") }
            synchronized(lock) { if (turn == me) playing = null }
        }
    }

    private fun mine(me: Int) = synchronized(lock) { turn == me }
    private fun post(me: Int, f: () -> Unit) = RxModel.post { if (mine(me)) f() }

    private fun run(r: CoreReceiver, me: Int) {
        r.videoRewind()
        var pos = 0.0                           // the next frame's time, about
        var zero = 0L                           // when second 0 was on the screen
        var wait = true
        post(me) { waiting = true; ended = false; at = 0.0 }
        while (mine(me)) {
            val last = over                     // (read before the bytes: what came before it is in them)
            val v = r.video() ?: return
            if (wait) {
                if (!last && !v.whole && v.readyS < minOf(pos + LEAD_S, v.seconds)) {
                    post(me) { view = v }
                    Thread.sleep(100)
                    continue
                }
                wait = false
                zero = System.nanoTime() - (pos * 1e9).toLong()
                post(me) { view = v; waiting = false }
            }
            val f = r.videoNext()
            if (f == null) {
                if (last || v.whole) break
                wait = true
                post(me) { view = v; waiting = true }
                continue
            }
            val pic = PlatformImages.imageBitmap(f.pixels)
            val late = System.nanoTime() - zero - (f.atS * 1e9).toLong()
            // (behind: from here on, never a rush to catch up)
            if (late > 300_000_000) zero += late else if (late < 0) Thread.sleep(-late / 1_000_000)
            pos = f.atS + 0.02
            RxModel.post {
                if (mine(me)) {
                    val old = frame
                    frame = pic; view = v; at = f.atS
                    old?.let(PlatformImages::release)
                } else PlatformImages.release(pic)
            }
        }
        post(me) { waiting = false; ended = true }
    }
}
