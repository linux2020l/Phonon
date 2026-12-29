package org.phonon.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import org.phonon.app.LiveCamera
import org.phonon.app.PlatformImages
import org.phonon.app.rgbPixels
import kotlin.concurrent.thread

/** One photo to send (the author, 2026-12-30): the phone's own camera app; on the PC, which has none to ask, a small window here. */
object PhotoTaker {
    val can: Boolean get() = UiHooks.takePhoto != null || UiHooks.photoCamera != null

    /** The PC's window is open. */
    var open by mutableStateOf(false)
        private set
    var frame by mutableStateOf<ImageBitmap?>(null)
        private set
    var note by mutableStateOf("")
        private set

    /** One opening of that window: its thread shows the camera until [closed], and takes the photo when [wanted]. */
    private class Look { @Volatile var closed = false; @Volatile var wanted = false }
    private var look: Look? = null

    fun name(): String = "photo_" + java.text.SimpleDateFormat("yyyyMMdd_HHmmss", java.util.Locale.ROOT).format(java.util.Date())

    fun take() {
        UiHooks.takePhoto?.let { it(); return }
        if (UiHooks.photoCamera != null) open = true
    }

    /** The window is on the screen (UI thread). */
    internal fun show() {
        val me = Look()
        look = me
        note = ""
        UiHooks.photoCamera?.invoke { camera, why ->
            if (camera == null) TxModel.post { if (look === me) note = why }
            else thread(name = "photo", isDaemon = true) { camera.use { film(me, it) } }
        }
    }

    internal fun hide() {
        look?.closed = true
        look = null
        frame = null
        open = false
    }

    internal fun shoot() { look?.wanted = true }

    private fun film(me: Look, c: LiveCamera) {
        try {
            val k = minOf(1.0, VIEW_PX.toDouble() / maxOf(c.width, c.height))
            val (w, h) = maxOf(1, (c.width * k).toInt()) to maxOf(1, (c.height * k).toInt())
            while (!me.closed) {
                val big = me.wanted
                val rgb = if (big) c.frame(c.width, c.height) else c.frame(w, h)
                c.error?.let { throw IllegalStateException(it) }
                if (rgb != null && big) {
                    val png = PlatformImages.png(rgbPixels(rgb, 0, c.width, c.height))
                    TxModel.post { if (look === me) { hide(); IncomingContent.accept(Incoming.Picture(png, name() + ".png")) } }
                    return
                }
                if (rgb != null) {
                    val pic = PlatformImages.imageBitmap(rgbPixels(rgb, 0, w, h))
                    TxModel.post {
                        if (look !== me) { PlatformImages.release(pic); return@post }
                        val old = frame
                        frame = pic
                        old?.let(PlatformImages::release)
                    }
                }
                Thread.sleep(50)
            }
        } catch (e: Exception) {
            TxModel.post { if (look === me) note = e.message ?: "$e" }
        }
    }

    private const val VIEW_PX = 640
}

@Composable
internal fun PhotoDialog() {
    val p = PhotoTaker
    DisposableEffect(Unit) { p.show(); onDispose { p.hide() } }
    Dialog(onDismissRequest = { p.hide() }, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(shape = RoundedCornerShape(12.dp), color = MaterialTheme.colorScheme.surface) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Box(Modifier.size(640.dp, 360.dp).clip(RoundedCornerShape(8.dp)).background(LocalSignal.current.scope), contentAlignment = Alignment.Center) {
                    val f = p.frame
                    if (f != null) Image(f, null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
                    else Text(p.note.ifEmpty { tr("Opening the camera…") }, color = LocalSignal.current.scopeFg)
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    DeskButton(tr("Take photo"), { p.shoot() }, enabled = p.frame != null, primary = true)
                    DeskButton(tr("Cancel"), { p.hide() })
                }
            }
        }
    }
}
