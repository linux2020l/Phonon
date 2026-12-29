package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import org.phonon.app.AudioDevices
import org.phonon.app.Core
import org.phonon.app.CoreJson
import org.phonon.app.LiveCamera
import org.phonon.app.LivePlan
import org.phonon.app.LiveSent
import org.phonon.app.LiveShape
import org.phonon.app.PcmFeed
import org.phonon.app.PcmSink
import org.phonon.app.PlatformImages
import org.phonon.app.Player
import kotlin.concurrent.thread

/**
 * The camera on air (DECISIONS E16): no file, no end. Its thread takes a picture `fps` times a second and gives it to the
 * core (live.rs), which encodes and builds the sound on its own thread; the output takes the sound as it needs it. On air
 * it is one more transmission of the Transmit screen: its Stop, its notification.
 */
object CameraModel {
    var on by mutableStateOf(false)
        private set
    /** What goes out: the camera's last picture, as small as it is sent. */
    var frame by mutableStateOf<ImageBitmap?>(null)
        private set
    var note by mutableStateOf("")
        internal set

    /** (a test gives its own: no sound card) */
    internal var output: () -> PcmSink = { Player() }

    private class Session(val sink: PcmSink) { @Volatile var stopped = false }
    @Volatile private var now: Session? = null

    /** What the core makes of [modem] (off the UI thread); null: it is too slow for live video. */
    fun plan(modem: String): LivePlan? = runCatching { CoreJson.decodeFromString<LivePlan?>(Core.str("live_plan", modem)) }.getOrNull()

    fun start(checked: Boolean = false) {
        val open = UiHooks.camera ?: return
        val t = TxModel
        if (on || t.playing || TxQueue.running) return
        if (!checked) t.warning()?.let { w -> t.pendingWarning = w to { start(checked = true) }; return }
        note = ""
        open { camera, why ->
            t.post {
                if (camera == null) note = why
                else if (on || t.playing || TxQueue.running) camera.close()
                else film(camera, t.modem, t.movieLook)
            }
        }
    }

    private fun film(camera: LiveCamera, modem: String, look: String) {
        val t = TxModel
        val s = SettingsStore.current
        val me = Session(output())
        val dev = AudioDevices.outputs().firstOrNull { it.label == s.outputDevice }
        now = me
        on = true
        t.onAir(true)
        org.phonon.app.AppLog.event("camera: $modem")
        thread(name = "camera", isDaemon = true) {
            var error: String? = null
            try {
                val shape: LiveShape = CoreJson.decodeFromString(Core.str("live_open", modem, camera.width, camera.height, look, t.speaker,
                    s.level.toDouble(), s.leadInMs / 1000.0))
                val line = "%d×%d, %d ".format(shape.width, shape.height, shape.fps) + tr("frames a second") + ", %.0f kbit/s".format(java.util.Locale.US, shape.bitRate / 1000)
                me.sink.play(PcmFeed { if (me.stopped) null else Core.bytes("live_read", 4800).takeIf { it.isNotEmpty() } }, dev) { why ->
                    if (why != null) error = why
                    me.stopped = true
                }
                val t0 = System.nanoTime()
                var n = 0L
                while (!me.stopped) {
                    camera.error?.let { throw IllegalStateException(it) }
                    camera.frame(shape.width, shape.height)?.let { rgb ->
                        Core.strWith("live_push", arrayOf(rgb))
                        show(me, rgb, shape, line)
                    }
                    // (a camera or a phone that is late leaves frames out: the clock goes on)
                    n = maxOf(n + 1, (System.nanoTime() - t0) * shape.fps / 1_000_000_000)
                    val wait = t0 + n * 1_000_000_000 / shape.fps - System.nanoTime()
                    if (wait > 0) Thread.sleep(wait / 1_000_000)
                }
            } catch (e: Throwable) {
                if (!me.stopped) { error = e.message ?: e.toString(); org.phonon.app.AppLog.error("camera", e) }
            }
            me.stopped = true
            me.sink.stop()
            runCatching { camera.close() }
            runCatching { Core.str("live_close") }
            t.post {
                now = null
                on = false
                val old = frame
                frame = null
                old?.let(PlatformImages::release)
                error?.let { note = trf("Error: %s", it) }
                t.onAir(false)
            }
        }
    }

    private fun show(me: Session, rgb: ByteArray, shape: LiveShape, line: String) {
        val pic = PlatformImages.imageBitmap(org.phonon.app.rgbPixels(rgb, 0, shape.width, shape.height))
        val sent = CoreJson.decodeFromString<LiveSent>(Core.str("live_state"))
        TxModel.post {
            if (now !== me || me.stopped) { PlatformImages.release(pic); return@post }
            val old = frame
            frame = pic
            old?.let(PlatformImages::release)
            note = line + "\n" + trf("%d pieces sent", sent.sent) + (if (sent.dropped > 0) ", " + trf("%d left out: this device is slow", sent.dropped) else "")
        }
    }

    /** [why]: what the screen says about it; "": the user stopped it. */
    fun stop(why: String = "") {
        val s = now ?: return
        s.stopped = true
        s.sink.stop()
        if (why.isNotEmpty()) note = why
    }
}
