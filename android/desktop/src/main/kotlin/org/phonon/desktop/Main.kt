package org.phonon.desktop

import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Window
import androidx.compose.ui.window.application
import androidx.compose.ui.window.rememberWindowState
import org.phonon.app.Core
import java.io.File
import org.phonon.ui.PhononMain
import org.phonon.ui.UiHooks

/** The PC app: one window with the shared UI (org.phonon.ui.PhononMain). */
fun main() {
    // The core loads here, before the window: a missing DLL shows up in the title, not as a crash.
    val about = runCatching { Core.str("about") }.getOrElse { "Phonon (core not loaded: ${it.message})" }
    // the PC's file dialogs: Windows' own Explorer dialogs through the core (dialogs.rs,
    // rfd); Java's as the fallback (another system, or the core without them)
    fun native(name: String, vararg args: Any?): String? =
        runCatching { Core.str(name, *args) }.getOrNull()          // null: not available here
    fun pickPath(mime: String): File? {
        val kind = if (mime.startsWith("image")) "image" else if (mime.startsWith("audio")) "audio" else "any"
        val title = when (kind) { "image" -> "Pick a picture"; "audio" -> "Open a recording"; else -> "Pick a file" }
        val path = native("dialog_open", title, kind) ?: run {
            val d = java.awt.FileDialog(null as java.awt.Frame?, title, java.awt.FileDialog.LOAD)
            d.isVisible = true
            d.file?.let { java.io.File(d.directory, it).path } ?: ""
        }
        return path.takeIf { it.isNotEmpty() }?.let(::File)
    }
    UiHooks.openFile = { mime, cb ->
        val f = pickPath(mime)
        cb(f?.let { runCatching { it.readBytes() }.getOrNull() }, f?.name)
    }
    // a recording as a stream (P6: never read whole)
    UiHooks.openStream = { mime, cb ->
        val f = pickPath(mime)
        val input = f?.let { runCatching { java.io.BufferedInputStream(java.io.FileInputStream(it), 65536) }.getOrNull() }
        cb(input, f?.name, if (input != null) f.length() else -1L)
    }
    UiHooks.saveFile = { name, _, bytes, done ->
        val path = native("dialog_save", "Save", name) ?: run {
            val d = java.awt.FileDialog(null as java.awt.Frame?, "Save", java.awt.FileDialog.SAVE)
            d.file = name
            d.isVisible = true
            d.file?.let { java.io.File(d.directory, it).path } ?: ""
        }
        done(if (path.isEmpty()) "Not saved"
             else runCatching { File(path).writeBytes(bytes); "Saved: $path" }.getOrElse { "Not saved: ${it.message}" })
    }
    // voice messages: played by the system's player (Java has no Opus); recording them on the
    // PC needs an Opus encoder (later), so voiceStart stays "cannot"
    UiHooks.playAudio = { path -> runCatching { java.awt.Desktop.getDesktop().open(java.io.File(path)) } }
    // by this class's loader: the UI thread's context loader is not the app's in the packaged app
    // Windows draws the title bar: in the app's colours (the surface of the dark or light
    // theme) through the core's window_caption (DWM); the window may not exist yet on the
    // first call, so it tries for a few seconds
    UiHooks.darkWindow = { dark ->
        kotlin.concurrent.thread(isDaemon = true, name = "title-bar") {
            val (caption, text) = if (dark) 0x0D1712 to 0xDCEFE3 else 0xFFFFFF to 0x0B1D13
            for (i in 0 until 30) {
                if (runCatching { Core.str("window_caption", dark, caption, text) }.getOrDefault("0") != "0") break
                Thread.sleep(200)
            }
        }
    }
    UiHooks.pickFolder = { current, cb ->
        val path = native("dialog_folder", "Choose a folder", current) ?: run {
            val ch = javax.swing.JFileChooser(current).apply {
                fileSelectionMode = javax.swing.JFileChooser.DIRECTORIES_ONLY
                dialogTitle = "Choose a folder"
            }
            if (ch.showOpenDialog(null) == javax.swing.JFileChooser.APPROVE_OPTION) ch.selectedFile.path else ""
        }
        cb(path.takeIf { it.isNotEmpty() })
    }
    UiHooks.testCard = { UiHooks::class.java.getResourceAsStream("/test_card.png")?.use { it.readBytes() } }
    UiHooks.asset = { n -> UiHooks::class.java.getResourceAsStream("/$n")?.use { it.readBytes() } }
    application {
        Window(onCloseRequest = ::exitApplication, title = about, icon = painterResource("phonon.png"),
            state = rememberWindowState(width = 1280.dp, height = 840.dp)) {
            // every size of the icon (docs/design/icon/make_icons.py): Windows takes the nearest,
            // so the title bar shows the small style (4 dots + pulse) sharp, not the full icon
            // shrunk to a blur (the author)
            androidx.compose.runtime.LaunchedEffect(Unit) {
                val set = listOf(16, 20, 24, 32, 40, 48, 64, 128, 256).mapNotNull { s ->
                    UiHooks::class.java.getResourceAsStream("/icons/phonon_$s.png")?.use { javax.imageio.ImageIO.read(it) }
                }
                if (set.isNotEmpty()) window.iconImages = set
            }
            PhononMain(about)
        }
    }
}
