package org.phonon.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.phonon.app.CorePictures
import org.phonon.app.ModemKind
import org.phonon.app.PicEdit
import org.phonon.app.Pictures
import org.phonon.app.PlatformImages

/**
 * Crop before sending (ROADMAP 21): the whole picture with a frame dragged by its corners
 * (or moved by its middle), free or locked to a ratio (for an SSTV mode its own too), plus a quarter turn and mirrors.
 *
 * The editor works on a DRAFT of its own (UI rework C3, 2026-12-04): a drag changes only
 * the draft, which only this editor reads, so nothing else on the screen redraws and
 * nothing is encoded or built while the frame moves. Done hands the draft to
 * TxModel.edit once (one encode follows); Cancel drops it. It used to write TxModel.edit
 * on every move: each pause re-encoded the photo and rebuilt the signal, and the packet
 * map that came back with the build took half of the editor's space (the author: the
 * editor "shrinks by itself").
 */
@Composable
fun CropEditor(bytes: ByteArray, frame: Modifier = Modifier.fillMaxWidth().aspectRatio(4f / 3f)) {
    val t = TxModel
    val sig = LocalSignal.current
    var ratio by remember(bytes) { mutableStateOf("free") }
    // an SSTV mode's frame (width / height), offered as a ratio: a picture of it fills the frame,
    // any other is sent whole on black (Pictures.encodePictureOnce); null: not SSTV
    val sstv = remember(t.modem) {
        if (t.kind == ModemKind.SSTV) CorePictures.sstvSize(t.modem).let { (w, h) -> w.toFloat() / h } else null
    }
    // the draft, from the edit in force when the editor opened
    var draft by remember(bytes) { mutableStateOf(t.edit) }
    // the picture turned and mirrored (not cropped), small enough for the screen
    val view by produceState<ImageBitmap?>(null, bytes, draft.rot, draft.flipH, draft.flipV) {
        val e = draft
        value = withContext(Dispatchers.Default) {
            runCatching { Pictures.editorView(bytes, e, keep = true)?.let { PlatformImages.imageBitmap(it) } }.getOrNull()
        }
    }
    // frame: the picture's box (a phone: 4:3 across the width; the PC: what is left above the controls)
    Box(frame.clip(RoundedCornerShape(10.dp)).background(sig.scope),
        contentAlignment = Alignment.Center) {
        val img = view
        if (img == null) Text(tr("…"), color = sig.scopeFg)
        else {
            Image(img, null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
            // which part of the frame the finger holds: 0 none, 1 the middle (move), 2..5 a corner
            var grab by remember { mutableStateOf(0) }
            Canvas(Modifier.fillMaxSize().pointerInput(img) {
                fun area() = fitted(size.width.toFloat(), size.height.toFloat(), img)
                val reach = 32.dp.toPx()
                detectDragGestures(
                    onDragStart = { p ->
                        val (ox, oy, dw, dh) = area()
                        val e = draft
                        val corners = listOf(e.l to e.t, e.r to e.t, e.l to e.b, e.r to e.b)
                            .map { (x, y) -> Offset(ox + x * dw, oy + y * dh) }
                        val near = corners.withIndex().minByOrNull { (it.value - p).getDistance() }!!
                        grab = when {
                            (near.value - p).getDistance() < reach -> 2 + near.index
                            p.x in ox + e.l * dw..ox + e.r * dw && p.y in oy + e.t * dh..oy + e.b * dh -> 1
                            else -> 0
                        }
                    },
                    onDragEnd = { grab = 0 },
                    onDrag = { change, d ->
                        if (grab == 0) return@detectDragGestures
                        change.consume()
                        val (_, _, dw, dh) = area()
                        draft = dragged(draft, grab, d.x / dw, d.y / dh, ratioOf(ratio, img, sstv), img.width.toFloat() / img.height)
                    })
            }) {
                val (ox, oy, dw, dh) = fitted(size.width, size.height, img)
                val e = draft
                val l = ox + e.l * dw; val tp = oy + e.t * dh; val r = ox + e.r * dw; val b = oy + e.b * dh
                val shade = Color.Black.copy(alpha = 0.55f)
                // dim what is cut away, then the frame and its corner handles
                drawRect(shade, Offset(ox, oy), Size(dw, tp - oy))
                drawRect(shade, Offset(ox, b), Size(dw, oy + dh - b))
                drawRect(shade, Offset(ox, tp), Size(l - ox, b - tp))
                drawRect(shade, Offset(r, tp), Size(ox + dw - r, b - tp))
                drawRect(Color.White, Offset(l, tp), Size(r - l, b - tp), style = Stroke(2.dp.toPx()))
                val hs = 10.dp.toPx()
                listOf(l to tp, r to tp, l to b, r to b).forEach { (x, y) ->
                    drawRect(Color.White, Offset(x - hs / 2, y - hs / 2), Size(hs, hs))
                }
            }
        }
    }
    // "Done" first, right under the picture (the author, 2026-12-02): the button used most,
    // and on a phone the controls below it may be off the screen
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        AppButton(onClick = { t.edit = draft; t.editing = false }, modifier = Modifier.weight(1f)) { Text(tr("Done")) }
        AppOutlinedButton(onClick = { t.editing = false }) { Text(tr("Cancel")) }
    }
    val ratios = listOf("free" to tr("Free"), "1:1" to tr("1:1"), "4:3" to tr("4:3"), "16:9" to tr("16:9"), "orig" to tr("Orig."))
    Segmented(null, if (sstv != null) ratios + ("sstv" to "SSTV") else ratios, ratio) { v ->
        ratio = v
        val img = view ?: return@Segmented
        ratioOf(v, img, sstv)?.let { k -> draft = largest(draft, k, img.width.toFloat() / img.height) }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
        AppOutlinedButton(onClick = {
            draft = draft.turned()
            // the frame turns with the picture; SSTV's lies on its side again
            val img = view
            if (ratio == "sstv" && sstv != null && img != null) draft = largest(draft, sstv, img.height.toFloat() / img.width)
        }) { Text(tr("⟳ 90°"), fontSize = 13.sp) }
        AppOutlinedButton(onClick = { draft = draft.mirroredH() }) { Text(tr("⇋"), fontSize = 16.sp) }
        AppOutlinedButton(onClick = { draft = draft.mirroredV() }) { Text(tr("⇵"), fontSize = 16.sp) }
        AppOutlinedButton(onClick = { draft = PicEdit(); ratio = "free" }) { Text(tr("Reset"), fontSize = 13.sp) }
    }
}

/** Where the picture lies in a w x h box (ContentScale.Fit): x, y, width, height. */
private fun fitted(w: Float, h: Float, img: ImageBitmap): List<Float> {
    val k = minOf(w / img.width, h / img.height)
    val (dw, dh) = img.width * k to img.height * k
    return listOf((w - dw) / 2, (h - dh) / 2, dw, dh)
}

/** The ratio (width / height in pixels) a choice asks for; null = free. */
private fun ratioOf(choice: String, img: ImageBitmap, sstv: Float?): Float? = when (choice) {
    "1:1" -> 1f; "4:3" -> 4f / 3f; "16:9" -> 16f / 9f
    "orig" -> img.width.toFloat() / img.height
    "sstv" -> sstv
    else -> null
}.let { k ->
    // a portrait picture takes 4:3 as 3:4 (the natural reading of "4:3" on a tall photo); not SSTV's
    // frame, which lies on its side whatever the photo
    if (k != null && choice != "orig" && choice != "sstv" && img.height > img.width) 1f / k else k
}

private const val MIN = 0.05f

/** The frame after a drag of (dx, dy) (fractions of the picture) by the part [grab]. */
private fun dragged(e: PicEdit, grab: Int, dx: Float, dy: Float, ratio: Float?, aspect: Float): PicEdit {
    if (grab == 1) {                                     // move the whole frame, kept inside
        val mx = dx.coerceIn(-e.l, 1 - e.r); val my = dy.coerceIn(-e.t, 1 - e.b)
        return e.copy(l = e.l + mx, r = e.r + mx, t = e.t + my, b = e.b + my)
    }
    val left = grab == 2 || grab == 4; val top = grab == 2 || grab == 3
    var l = e.l; var t = e.t; var r = e.r; var b = e.b
    if (left) l = (l + dx).coerceIn(0f, r - MIN) else r = (r + dx).coerceIn(l + MIN, 1f)
    if (top) t = (t + dy).coerceIn(0f, b - MIN) else b = (b + dy).coerceIn(t + MIN, 1f)
    if (ratio != null) {
        // the height follows the width (anchored at the opposite corner); where it would
        // leave the picture, the width shrinks instead. [aspect] = this picture's w / h.
        var w = r - l
        var h = w * aspect / ratio
        val room = if (top) b else 1 - t
        if (h > room) { h = room; w = h * ratio / aspect }
        if (left) l = r - w else r = l + w
        if (top) t = b - h else b = t + h
    }
    return e.copy(l = l, t = t, r = r, b = b)
}

/** The largest frame of [ratio] centred in the picture. */
private fun largest(e: PicEdit, ratio: Float, aspect: Float): PicEdit {
    var w = 1f
    var h = aspect / ratio
    if (h > 1f) { h = 1f; w = ratio / aspect }
    return e.copy(l = (1 - w) / 2, r = (1 + w) / 2, t = (1 - h) / 2, b = (1 + h) / 2)
}
