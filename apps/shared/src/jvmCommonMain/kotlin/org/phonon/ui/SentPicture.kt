package org.phonon.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import org.phonon.app.AppLog
import org.phonon.app.PicEdit
import org.phonon.app.Pictures
import org.phonon.app.PlatformImages
import org.phonon.app.appDataDir
import java.io.File

/**
 * What a receiver will see, on the Transmit screen: a small picture for the screen, the whole one in a file for the viewer.
 * The core gives an AV1 or black-and-white preview at its full size: an 8K picture drawn as it came is 130 MB on the screen.
 */
object SentPicture {
    /** The screen's copy, its longest side: the preview's place on a phone is ~1100 px, in the PC's window ~1500. */
    const val SCREEN_PX = 1600

    /** One file, written anew by each encoding: nothing to clean up. */
    val file get() = File(appDataDir(), "cache/sent_preview.png")

    /** Keeps [png] for the viewer and makes the screen's copy (a worker thread); null: not a picture. */
    fun take(png: ByteArray): ImageBitmap? {
        val small = png.takeIf { it.isNotEmpty() }?.let { Pictures.editorView(it, PicEdit(), SCREEN_PX) } ?: return null
        runCatching {
            // (written aside first: the viewer may be reading the old one)
            val part = File(file.path + ".part")
            part.parentFile?.mkdirs()
            part.writeBytes(png)
            java.nio.file.Files.move(part.toPath(), file.toPath(), java.nio.file.StandardCopyOption.REPLACE_EXISTING)
        }.onFailure { AppLog.error("preview file", it) }
        return PlatformImages.imageBitmap(small)
    }
}

/** The preview [p] in its box; a tap opens it over the whole screen. */
@Composable
internal fun SentPreview(p: ImageBitmap, modifier: Modifier) {
    var open by remember { mutableStateOf(false) }
    Image(p, tr("RX PREVIEW"), modifier.clickable(onClickLabel = tr("Open")) { open = true }, contentScale = ContentScale.Fit, filterQuality = FilterQuality.Medium)
    if (open) {
        val f = SentPicture.file
        PictureViewer(remember(p) { StorageModel.Item(f, StorageModel.Kind.Picture, f.lastModified(), f.length(), null) }, outbox = false,
            preview = TxModel.picLabel) { open = false }
    }
}
