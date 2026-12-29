package org.phonon.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.ScaleFactor
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.withContext
import org.phonon.app.ThumbCache
import org.phonon.ui2.Ico
import org.phonon.ui2.monoStyle
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow

/** The most the viewer zooms in, and what a double tap zooms to. */
internal const val VIEWER_MAX_ZOOM = 8f
internal const val VIEWER_DOUBLE_TAP_ZOOM = 3f

/** The longest side the viewer decodes to: a 15 MB / 8000 px picture never becomes a 128 MB bitmap
 *  (the author: such a picture made the receiver's preview freeze and some phones refuse it). */
internal const val VIEWER_MAX_SIDE = 4096

/**
 * How much a [srcW] x [srcH] picture is drawn magnified inside a [boxW] x [boxH] box (pixels): as
 * large as the box allows, aspect kept. A small picture (a 144 x 144 one) is enlarged by a WHOLE
 * factor (the author: "scale it up 3-4 times at least"; 144 px in a 1000 px box: 6x), so its
 * pixels stay crisp; one that is larger than the box shrinks into it as before.
 */
internal fun pixelFit(srcW: Float, srcH: Float, boxW: Float, boxH: Float): Float {
    val fit = min(boxW / srcW, boxH / srcH)
    return if (fit >= 2f) floor(fit) else fit
}

/** [pixelFit] as a ContentScale (Image's Fit, with whole-number enlargement). */
internal object PixelFit : ContentScale {
    override fun computeScaleFactor(srcSize: Size, dstSize: Size): ScaleFactor =
        pixelFit(srcSize.width, srcSize.height, dstSize.width, dstSize.height).let { ScaleFactor(it, it) }
}

/** Crisp pixels when a picture is enlarged by a whole factor of 2 or more, else smooth. */
internal fun fitQuality(srcW: Float, srcH: Float, boxW: Float, boxH: Float): FilterQuality =
    if (pixelFit(srcW, srcH, boxW, boxH) >= 2f) FilterQuality.None else FilterQuality.Medium

/**
 * A picture full-screen on black (the author, 2026-12-20): pinch to zoom up to 8x, double tap
 * 1x <-> 3x, drag to pan; on the PC the wheel zooms around the cursor, a drag pans, Esc closes
 * (the Android back button closes too: the Dialog's dismiss). One tap hides or shows the
 * name / details / actions strips. [preview]: a picture to be sent, not one of Storage: only this line under it, no actions. Zoom and pan are plain state read while drawing, so a
 * gesture redraws the picture and composes nothing.
 *
 * Our own gestures rather than the Telephoto library: it was not checked against the pinned
 * Compose Multiplatform 1.9.3 (no Gradle run was possible while this was written), and ~60 lines do it.
 */
@Composable
internal fun PictureViewer(item: StorageModel.Item, outbox: Boolean, preview: String? = null, onClose: () -> Unit) {
    // the big picture: decoded off the UI thread, sampled to at most VIEWER_MAX_SIDE; the thumb
    // (already in memory) stands in meanwhile, with a spinner
    val loaded by produceState<Pair<Boolean, ImageBitmap?>>(false to null, item.file.path, item.time) {
        val b = withContext(ThumbCache.dispatcher) { runCatching { ThumbCache.preview(item.file, VIEWER_MAX_SIDE) }.getOrNull() }
        value = true to b
    }
    val (done, big) = loaded
    val shown = big ?: ThumbCache.peek(item.file)
    Dialog(onDismissRequest = onClose, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        val focus = remember { FocusRequester() }
        LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
        BoxWithConstraints(Modifier.fillMaxSize().background(Color.Black).focusRequester(focus).focusable()
            .onPreviewKeyEvent { e -> if (e.key == Key.Escape && e.type == KeyEventType.KeyDown) { onClose(); true } else false }) {
            val cw = constraints.maxWidth.toFloat()
            val ch = constraints.maxHeight.toFloat()
            var scale by remember { mutableFloatStateOf(1f) }
            var offset by remember { mutableStateOf(Offset.Zero) }
            var chrome by remember { mutableStateOf(true) }
            val bw = shown?.width?.toFloat() ?: 1f
            val bh = shown?.height?.toFloat() ?: 1f
            // (the thumb stands in only while the big one loads: its shape is the picture's, drawn to fill)
            val sharp = big != null

            /** [o] kept so the picture never leaves a gap beside an edge it has room for. */
            fun clamp(o: Offset, s: Float): Offset {
                val fit = if (sharp) pixelFit(bw, bh, cw, ch) else min(cw / bw, ch / bh)
                val mx = max(0f, (bw * fit * s - cw) / 2)
                val my = max(0f, (bh * fit * s - ch) / 2)
                return Offset(o.x.coerceIn(-mx, mx), o.y.coerceIn(-my, my))
            }
            /** Zoom to [newScale] keeping the point under [c] where it is. */
            fun zoomAt(c: Offset, newScale: Float, pan: Offset = Offset.Zero) {
                val s2 = newScale.coerceIn(1f, VIEWER_MAX_ZOOM)
                val rel = c - Offset(cw / 2, ch / 2)
                offset = clamp(rel - (rel - offset) * (s2 / scale) + pan, s2)
                scale = s2
            }
            if (shown != null) Image(shown, item.name, Modifier.fillMaxSize()
                .pointerInput(cw, ch, bw, bh) {
                    detectTransformGestures { c, pan, zoom, _ -> zoomAt(c, scale * zoom, pan) }
                }
                .pointerInput(cw, ch, bw, bh) {
                    detectTapGestures(onTap = { chrome = !chrome },
                        onDoubleTap = { p -> if (scale > 1.01f) { scale = 1f; offset = Offset.Zero } else zoomAt(p, VIEWER_DOUBLE_TAP_ZOOM) })
                }
                .pointerInput(cw, ch, bw, bh) {
                    // the mouse wheel (the PC; an Android mouse too): 1.2x a notch, around the cursor
                    awaitPointerEventScope {
                        while (true) {
                            val e = awaitPointerEvent()
                            if (e.type == PointerEventType.Scroll) {
                                val c = e.changes.first()
                                zoomAt(c.position, scale * 1.2f.pow(-c.scrollDelta.y))
                                e.changes.forEach { it.consume() }
                            }
                        }
                    }
                }
                .graphicsLayer { scaleX = scale; scaleY = scale; translationX = offset.x; translationY = offset.y },
                contentScale = if (sharp) PixelFit else ContentScale.Fit,
                filterQuality = if (sharp) fitQuality(bw, bh, cw, ch) else FilterQuality.Medium)
            if (!done) CircularProgressIndicator(Modifier.align(Alignment.Center), color = Color.White)
            else if (shown == null) Text(tr("Cannot show this picture"), Modifier.align(Alignment.Center), color = Color.White)
            if (chrome) {
                Row(Modifier.align(Alignment.TopCenter).fillMaxWidth().background(Color(0x99000000)).safeDrawingPadding()
                    .padding(start = 14.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(if (preview != null) tr("RX PREVIEW") else item.name, Modifier.weight(1f), style = monoStyle(13, FontWeight.SemiBold, Color.White),
                        maxLines = 1, softWrap = false, overflow = TextOverflow.MiddleEllipsis)
                    IconBtn(Ico.Close, tr("Close"), Color.White, onClose)
                }
                if (preview != null) Text(preview, Modifier.align(Alignment.BottomCenter).fillMaxWidth().background(Color(0xB3000000)).safeDrawingPadding()
                    .padding(12.dp), style = monoStyle(13, FontWeight.SemiBold, Color.White))
                else Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth().background(Color(0xB3000000)).safeDrawingPadding()
                    .padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    // the picture's pixels in the bottom corner (the author, 2026-12-21)
                    Row(verticalAlignment = Alignment.Bottom) {
                        Box(Modifier.weight(1f)) {
                            ItemInfo(item, Color.White, Color(0xFFC0C0C0), receiverLines = 3, showName = false, showDims = false)
                        }
                        pictureSize(item)?.let { d ->
                            Text(StorageModel.dims(d), Modifier.padding(start = 8.dp),
                                style = monoStyle(13, FontWeight.SemiBold, Color.White), maxLines = 1, softWrap = false)
                        }
                    }
                    Actions(item.file, item.kind, onClose, outbox = outbox)
                }
            }
        }
    }
}
