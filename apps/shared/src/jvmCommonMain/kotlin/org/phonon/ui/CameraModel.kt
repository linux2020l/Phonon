package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import org.phonon.app.AudioDevices
import org.phonon.app.Core
import org.phonon.app.CoreJson
import org.phonon.app.LiveCamera
import org.phonon.app.LiveCoder
import org.phonon.app.LivePlan
import org.phonon.app.LiveSent
import org.phonon.app.LiveShape
import org.phonon.app.PcmFeed
import org.phonon.app.PcmSink
import org.phonon.app.PlatformImages
import org.phonon.app.Player
import kotlin.concurrent.thread

/**
 * The camera on air (DECISIONS E17, I14): no file, no end. While Transmit shows the Camera content its picture is seen as small as
 * it is sent; Transmit puts it on air. Its thread takes a picture `fps` times a second and, on air, has it encoded (by the device's own
 * encoder where there is one) and gives it to the core (live.rs), which builds the sound; the output takes that as it needs it. On air it is one more
 * transmission of the Transmit screen: its Stop, its notification.
 */
object CameraModel {
    /** On air. */
    var on by mutableStateOf(false)
        private set
    /** The camera is open: [frame] follows it. */
    var ready by mutableStateOf(false)
        private set
    /** The camera's last picture, as small as it is sent. */
    var frame by mutableStateOf<ImageBitmap?>(null)
        private set
    /** What is sent, or why nothing is. */
    var note by mutableStateOf("")
        internal set
    /** The modems fast enough; null: not known yet. */
    var fits by mutableStateOf<Set<String>?>(null)
        private set

    /** (a test gives its own: no sound card) */
    internal var output: () -> PcmSink = { Player() }

    private class Air(val sink: PcmSink, val modem: String) { @Volatile var stopped = false; @Volatile var error: String? = null }
    private class Session(val camera: LiveCamera) { @Volatile var air: Air? = null; @Volatile var closed = false }
    @Volatile private var now: Session? = null
    private var opening = false
    private var wanted = false

    /** What the core makes of [modem] (off the UI thread); null: not for live video. */
    fun plan(modem: String): LivePlan? = runCatching { CoreJson.decodeFromString<LivePlan?>(Core.str("live_plan", modem, SettingsStore.current.liveDelay)) }.getOrNull()

    /** Transmit shows the camera: open it (UI thread). */
    fun show() {
        wanted = true
        if (fits == null) org.phonon.app.Jobs.submit("camera-modems") {
            val f = ModemList.modems.filter { it.family == "digital" && plan(it.id) != null }.map { it.id }.toSet()
            TxModel.post { fits = f; TxModel.modemForCamera() }
        }
        val open = UiHooks.camera ?: return
        if (now != null || opening) return
        opening = true
        note = ""
        open { camera, why ->
            TxModel.post {
                opening = false
                when {
                    camera == null -> note = why
                    !wanted -> camera.close()
                    else -> film(Session(camera))
                }
            }
        }
    }

    /** It is not looked at any more: closed, unless it is on air. */
    fun hide() {
        wanted = false
        if (!on) now?.closed = true
    }

    /** Transmit was pressed. */
    fun start(checked: Boolean = false) {
        val me = now ?: return
        val t = TxModel
        if (on || t.playing || TxQueue.running) return
        if (!checked) t.warning()?.let { w -> t.pendingWarning = w to { start(checked = true) }; return }
        me.air = Air(output(), t.modem)
        on = true
        t.onAir(true)
        org.phonon.app.AppLog.event("camera: ${t.modem}")
    }

    private fun film(me: Session) {
        now = me
        ready = true
        thread(name = "camera", isDaemon = true) {
            var error: String? = null
            var air: Air? = null
            var coder: LiveCoder? = null
            try {
                // (what the shape was made for; on air it stays)
                var made: List<String>? = null
                var shape: LiveShape? = null
                var t0 = System.nanoTime()
                var n = 0L
                while (!me.closed || me.air != null) {
                    me.camera.error?.let { throw IllegalStateException(it) }
                    val go = me.air
                    if (go != null && go.stopped) { coder?.close(); coder = null; air = null; me.air = null; made = null; off(me, go); continue }
                    val wish = listOf(go?.modem ?: TxModel.modem, TxModel.movieLook, SettingsStore.current.liveDelay)
                    if (go != null && air == null || go == null && made != wish) {
                        made = wish
                        shape = shapeFor(me.camera, wish[0], wish[1], wish[2])
                        t0 = System.nanoTime(); n = 0
                        if (go != null) { air = go; coder = shape?.let { coderFor(it) }; begin(go, shape) }
                    }
                    val s = shape
                    // (a modem that is not for it: the picture is still seen)
                    val (w, h, fps) = if (s != null) Triple(s.width, s.height, s.fps) else Triple(320, 320 * me.camera.height / me.camera.width / 2 * 2, 8)
                    me.camera.frame(w, h)?.let { rgb ->
                        if (air != null) coder = send(rgb, coder)
                        see(me, rgb, w, h, s, air)
                    }
                    // (a camera or a phone that is late leaves frames out: the clock goes on)
                    n = maxOf(n + 1, (System.nanoTime() - t0) * fps / 1_000_000_000)
                    val wait = t0 + n * 1_000_000_000 / fps - System.nanoTime()
                    if (wait > 0) Thread.sleep(wait / 1_000_000)
                }
            } catch (e: Throwable) {
                error = e.message ?: e.toString()
                org.phonon.app.AppLog.error("camera", e)
            }
            runCatching { coder?.close() }
            me.air?.let { a -> a.stopped = true; a.sink.stop(); me.air = null; off(me, a) }
            runCatching { me.camera.close() }
            TxModel.post {
                now = null
                ready = false
                val old = frame
                frame = null
                old?.let(PlatformImages::release)
                if (error != null) note = trf("Error: %s", error)
                // (looked at again while it was closing)
                else if (wanted) show()
            }
        }
    }

    /** What the core makes of the camera's picture; null: the modem is not for it. */
    private fun shapeFor(camera: LiveCamera, modem: String, look: String, delay: String): LiveShape? {
        if (plan(modem) == null) return null
        val s = SettingsStore.current
        return CoreJson.decodeFromString(Core.str("live_open", modem, camera.width, camera.height, look, delay, TxModel.speaker, s.level.toDouble()))
    }

    private fun coderFor(shape: LiveShape): LiveCoder? = runCatching { UiHooks.liveCoder(shape) }
        .onFailure { org.phonon.app.AppLog.event("camera: the device's encoder: ${it.message ?: it}") }.getOrNull()

    /** A picture on air; the encoder that goes on: null, the core's own, also once the device's one has failed. */
    private fun send(rgb: ByteArray, coder: LiveCoder?): LiveCoder? {
        if (coder != null) runCatching {
            val n = Core.str("live_number").toInt()
            if (n >= 0) coder.push(rgb, n) { number, key, data -> Core.strWith("live_coded", arrayOf(data), number, key) }
        }.fold({ return coder }, { org.phonon.app.AppLog.event("camera: the device's encoder: ${it.message ?: it}"); runCatching { coder.close() } })
        Core.strWith("live_push", arrayOf(rgb))
        return null
    }

    private fun begin(a: Air, shape: LiveShape?) {
        if (shape == null) { a.error = tr("this modem is not for a live camera"); a.stopped = true; return }
        val dev = AudioDevices.outputs().firstOrNull { it.label == SettingsStore.current.outputDevice }
        a.sink.play(PcmFeed { if (a.stopped) null else Core.bytes("live_read", 4800).takeIf { it.isNotEmpty() } }, dev) { why ->
            if (why != null) a.error = why
            a.stopped = true
        }
    }

    /** [a] is over (the camera's thread). */
    private fun off(me: Session, a: Air) {
        a.sink.stop()
        runCatching { Core.str("live_close") }
        TxModel.post {
            on = false
            a.error?.let { note = trf("Error: %s", it) }
            TxModel.onAir(false)
            if (!wanted) me.closed = true
        }
    }

    private fun see(me: Session, rgb: ByteArray, w: Int, h: Int, shape: LiveShape?, air: Air?) {
        val pic = PlatformImages.imageBitmap(org.phonon.app.rgbPixels(rgb, 0, w, h))
        val line = if (shape == null) tr("this modem is not for a live camera")
            else "%d×%d, %d ".format(shape.width, shape.height, shape.fps) + tr("frames a second") + ", %.0f kbit/s, ".format(java.util.Locale.US, shape.bitRate / 1000) + trf("~%.1f s behind", shape.delayS)
        val sent = air?.let { CoreJson.decodeFromString<LiveSent>(Core.str("live_state")) }
        TxModel.post {
            if (now !== me || me.closed && me.air == null) { PlatformImages.release(pic); return@post }
            val old = frame
            frame = pic
            old?.let(PlatformImages::release)
            // (after an error on air its words stay until the next start)
            if (sent != null) note = line + "\n" + trf("%d blocks sent", sent.sent) + (if (sent.dropped > 0) ", " + trf("%d frames left out", sent.dropped) else "")
            else if (!on && !note.startsWith(tr("Error: %s").substringBefore("%s"))) note = line
        }
    }

    /** Off air; [why]: what the screen says about it; "": the user stopped it. The picture is still seen. */
    fun stop(why: String = "") {
        val a = now?.air ?: return
        if (why.isNotEmpty()) a.error = why
        a.stopped = true
        a.sink.stop()
    }
}
