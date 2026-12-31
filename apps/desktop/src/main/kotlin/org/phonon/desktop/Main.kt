package org.phonon.desktop

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.text.BasicText
import androidx.compose.ui.text.TextStyle
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draganddrop.DragAndDropEvent
import androidx.compose.ui.draganddrop.DragAndDropTarget
import androidx.compose.ui.draganddrop.awtTransferable
import androidx.compose.foundation.draganddrop.dragAndDropTarget
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.type
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.sp
import java.awt.datatransfer.DataFlavor
import java.awt.datatransfer.Transferable
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Window
import androidx.compose.ui.window.application
import androidx.compose.ui.window.rememberWindowState
import androidx.compose.ui.window.Notification
import androidx.compose.ui.window.Tray
import androidx.compose.ui.window.rememberTrayState
import org.phonon.app.AppLog
import org.phonon.app.CorePc
import org.phonon.app.PcDialogs
import java.io.File
import org.phonon.ui.AppNav
import org.phonon.ui.Incoming
import org.phonon.ui.IncomingContent
import org.phonon.ui.Notices
import org.phonon.ui.TxModel
import org.phonon.ui.TxQueue
import org.phonon.ui.PhononMain
import org.phonon.ui.RxModel
import org.phonon.ui.Screen
import org.phonon.ui.UiHooks
import org.phonon.ui.tr

/** What a drop or the clipboard holds, as content for the transmit screen: files first
 *  (Explorer's copy / drag), then a picture (a browser's "copy image", a screenshot), then
 *  text. Folders are skipped. null: nothing usable. */
private fun fromTransferable(t: Transferable?): Incoming? {
    if (t == null) return null
    if (t.isDataFlavorSupported(DataFlavor.javaFileListFlavor)) {
        val files = (t.getTransferData(DataFlavor.javaFileListFlavor) as List<*>).filterIsInstance<File>().filter { it.isFile }
        if (files.isNotEmpty())
            return Incoming.Files(files.map { f -> Incoming.Item(f.name, f.length(), null) { java.io.BufferedInputStream(f.inputStream(), 65536) } })
    }
    if (t.isDataFlavorSupported(DataFlavor.imageFlavor)) {
        val img = t.getTransferData(DataFlavor.imageFlavor) as? java.awt.Image
        if (img != null && img.getWidth(null) > 0) return Incoming.Picture(toPng(img), "pasted picture.png")
    }
    if (t.isDataFlavorSupported(DataFlavor.stringFlavor)) {
        val text = t.getTransferData(DataFlavor.stringFlavor) as? String
        if (!text.isNullOrBlank()) return Incoming.Text(text)
    }
    return null
}

/** A clipboard picture (any java.awt.Image) as PNG bytes: lossless, the encoder resizes it. */
private fun toPng(img: java.awt.Image): ByteArray {
    val bi = img as? java.awt.image.BufferedImage
        ?: java.awt.image.BufferedImage(img.getWidth(null), img.getHeight(null), java.awt.image.BufferedImage.TYPE_INT_ARGB)
            .also { b -> b.createGraphics().apply { drawImage(img, 0, 0, null); dispose() } }
    return java.io.ByteArrayOutputStream().also { javax.imageio.ImageIO.write(bi, "png", it) }.toByteArray()
}

/** The PC app: one window with the shared UI (org.phonon.ui.PhononMain). */
fun main() {
    org.phonon.app.CrashReport.install()    // an uncaught error -> crash.txt, shown at the next start
    if (!org.phonon.app.OnlyCopy.take(org.phonon.app.appDataDir())) {
        org.phonon.ui.SettingsStore.load()
        org.phonon.ui.Lang.code = org.phonon.ui.SettingsStore.current.language
        javax.swing.JOptionPane.showMessageDialog(null, tr("Phonon is already running. Look for its window or its icon near the clock."),
            "Phonon", javax.swing.JOptionPane.INFORMATION_MESSAGE)
        return
    }
    // The core loads here, before the window: a missing DLL shows up in the title, not as a crash.
    val about = runCatching { org.phonon.app.CoreModems.about() }.getOrElse { "Phonon (core not loaded: ${it.message})" }
    // the PC's file dialogs: Windows' own Explorer dialogs through the core (dialogs.rs,
    // rfd); Java's as the fallback (another system, or the core without them)
    fun native(call: () -> String): String? = runCatching { call() }.getOrNull()   // null: not available here
    fun pickPath(mime: String): String {
        val kind = if (mime.startsWith("image")) "image" else if (mime.startsWith("audio")) "audio" else "any"
        val title = when (kind) { "image" -> "Pick a picture"; "audio" -> "Open a recording"; else -> "Pick a file" }
        return native { CorePc.dialogOpen(title, kind) } ?: run {
            val d = java.awt.FileDialog(null as java.awt.Frame?, title, java.awt.FileDialog.LOAD)
            d.isVisible = true
            d.file?.let { java.io.File(d.directory, it).path } ?: ""
        }
    }
    // (a file that cannot be read: its name without the bytes; cancelled: neither)
    UiHooks.openFile = { mime, cb ->
        PcDialogs.ask("open", { pickPath(mime) }) { path ->
            val f = path.takeIf { it.isNotEmpty() }?.let(::File)
            val bytes = f?.let { runCatching { it.readBytes() }.onFailure { e -> AppLog.error("reading a picked file", e.javaClass.simpleName) }.getOrNull() }
            return@ask { cb(bytes, f?.name) }
        }
    }
    // one or more files (several: the transmit queue); only paths here, read at their turn
    UiHooks.openFiles = { mime, cb ->
        val kind = if (mime.startsWith("image")) "image" else "any"
        val title = if (kind == "image") "Pick pictures" else "Pick files"
        PcDialogs.ask("open", {
            native { CorePc.dialogOpenMany(title, kind) } ?: run {
                val d = java.awt.FileDialog(null as java.awt.Frame?, title, java.awt.FileDialog.LOAD)
                d.isMultipleMode = true
                d.isVisible = true
                d.files.joinToString("\n") { it.path }
            }
        }) { joined ->
            val items = joined.split('\n').filter { it.isNotBlank() }.map(::File).filter { it.isFile }
                .map { f -> Incoming.Item(f.name, f.length(), null) { java.io.BufferedInputStream(f.inputStream(), 65536) } };
            { cb(items) }
        }
    }
    // a recording as a stream (P6: never read whole)
    UiHooks.openStream = { mime, cb ->
        PcDialogs.ask("open", { pickPath(mime) }) { path ->
            val f = path.takeIf { it.isNotEmpty() }?.let(::File)
            val input = f?.let { runCatching { java.io.BufferedInputStream(java.io.FileInputStream(it), 65536) }.getOrNull() }
            val size = if (input != null) f.length() else -1L;
            { cb(input, f?.name, size) }
        }
    }
    UiHooks.saveFile = { name, _, bytes, done ->
        PcDialogs.ask("save", {
            native { CorePc.dialogSave("Save", name) } ?: run {
                val d = java.awt.FileDialog(null as java.awt.Frame?, "Save", java.awt.FileDialog.SAVE)
                d.file = name
                d.isVisible = true
                d.file?.let { java.io.File(d.directory, it).path } ?: ""
            }
        }) { path ->
            val said = if (path.isEmpty()) "Not saved"
                       else runCatching { File(path).writeBytes(bytes); "Saved: $path" }.getOrElse { "Not saved: ${it.message}" };
            { done(said) }
        }
    }
    // voice messages: played by the system's player (Java has no Opus); recording them on the
    // PC needs an Opus encoder (later), so voiceStart stays "cannot"
    UiHooks.camera = { done -> org.phonon.app.openPcCamera(photo = false, done) }
    UiHooks.photoCamera = { done -> org.phonon.app.openPcCamera(photo = true, done) }
    UiHooks.playAudio = { path -> runCatching { java.awt.Desktop.getDesktop().open(java.io.File(path)) } }
    UiHooks.showPlace = { p -> runCatching { java.awt.Desktop.getDesktop().browse(java.net.URI(p.page)) }.onFailure { AppLog.error("the map", it) }.isSuccess }
    // by this class's loader: the UI thread's context loader is not the app's in the packaged app
    // Windows draws the title bar: in the app's colours (the surface of the dark or light
    // theme) through the core's window_caption (DWM); the window may not exist yet on the
    // first call, so it tries for a few seconds
    // (the look of the settings comes a moment after the first one: the last asked for wins, not the thread that is last)
    val asked = java.util.concurrent.atomic.AtomicInteger()
    UiHooks.darkWindow = { dark, look ->
        val mine = asked.incrementAndGet()
        kotlin.concurrent.thread(isDaemon = true, name = "title-bar") {
            val (caption, text) = look.caption(dark)
            for (i in 0 until 30) {
                if (asked.get() != mine || runCatching { CorePc.windowCaption(dark, caption, text) }.getOrDefault(false)) break
                Thread.sleep(200)
            }
        }
    }
    UiHooks.pickFolder = { current, cb ->
        val path = native { CorePc.dialogFolder("Choose a folder", current) } ?: run {
            val ch = javax.swing.JFileChooser(current).apply {
                fileSelectionMode = javax.swing.JFileChooser.DIRECTORIES_ONLY
                dialogTitle = "Choose a folder"
            }
            if (ch.showOpenDialog(null) == javax.swing.JFileChooser.APPROVE_OPTION) ch.selectedFile.path else ""
        }
        cb(path.takeIf { it.isNotEmpty() })
    }
    UiHooks.testCard = { UiHooks::class.java.getResourceAsStream("/test_card.png")?.use { it.readBytes() } }
    UiHooks.clipboard = { fromTransferable(java.awt.Toolkit.getDefaultToolkit().systemClipboard.getContents(null)) }
    UiHooks.asset = { n -> UiHooks::class.java.getResourceAsStream("/$n")?.use { it.readBytes() } }
    // a bug report's zip: Explorer opens with the file selected, ready to drag into the
    // GitHub form ("/select," then the path: Explorer's own syntax). explorer.exe ends at
    // once; its pipes are closed so that nothing stays open.
    UiHooks.shareFile = { f, _ ->
        ProcessBuilder("explorer.exe", "/select,", f.absolutePath).start()
            .also { it.outputStream.close(); it.inputStream.close(); it.errorStream.close() }
        org.phonon.ui.tr("The zip is selected in Explorer: drag it into the GitHub form.")
    }
    application {
        val windowState = rememberWindowState(width = 1280.dp, height = 840.dp)
        var mainWindow by remember { mutableStateOf<java.awt.Window?>(null) }
        // the tray icon, there while the app runs (the author, 2026-12-05): Windows shows a
        // program's notifications only through one; its menu opens the window or stops sending
        val tray = rememberTrayState()
        fun toFront() { windowState.isMinimized = false; mainWindow?.apply { isVisible = true; toFront(); requestFocus() } }
        // Windows reports a click on the tray's notification as the icon's action (the same
        // as a double click on the icon): while the last notification is the update's, that
        // click opens the release page (once), else the window comes to the front
        var updateUrl by remember { mutableStateOf<String?>(null) }
        fun trayAction() {
            val url = updateUrl
            updateUrl = null
            if (url != null) runCatching { java.awt.Desktop.getDesktop().browse(java.net.URI(url)) }
                .onFailure { org.phonon.app.AppLog.error("open the release page", it) }
            else {
                val talk = Notices.unseen.firstOrNull()?.talk.orEmpty()
                toFront()
                if (talk.isNotEmpty()) Notices.open(talk)
            }
        }
        // the look of Settings; before they are read, the first one
        var icon by remember { mutableStateOf(org.phonon.ui.Look.Phosphor to false) }
        androidx.compose.runtime.DisposableEffect(Unit) {
            UiHooks.icon = { look, simple -> icon = look to simple }
            onDispose { UiHooks.icon = { _, _ -> } }
        }
        val iconPainter = painterResource("icons/${icon.first.id}/${if (icon.second) "small" else "full"}_256.png")
        Tray(icon = iconPainter, state = tray, tooltip = "Phonon", onAction = ::trayAction,
            menu = {
                Item(tr("Open Phonon"), onClick = ::toFront)
                Item(tr("Stop sending"), enabled = TxModel.playing || TxQueue.running, onClick = { Notices.stopSending() })
                Item(tr("Quit"), onClick = ::exitApplication)
            })
        // one Windows notification per reception while the window has no focus (Notices)
        androidx.compose.runtime.DisposableEffect(tray) {
            UiHooks.receivedChanged = {
                Notices.unseen.firstOrNull()?.let { g ->
                    updateUrl = null           // the newest notification is this one now
                    if (g.talk.isNotEmpty()) tray.sendNotification(Notification(g.talk, Notices.inChat(g), Notification.Type.Info))
                    else tray.sendNotification(Notification(tr(g.kind) + (if (g.ok) "" else " (" + tr("partial") + ")"), g.name, Notification.Type.Info))
                }
            }
            // a newer version (UpdateCheck): its notification, the click opens its page
            UiHooks.updateFound = { title, text, url ->
                updateUrl = url
                tray.sendNotification(Notification(title, text, Notification.Type.Info))
                true
            }
            onDispose { UiHooks.receivedChanged = {}; UiHooks.updateFound = { _, _, _ -> false } }
        }
        // (the taskbar shows the title: a minimised app that listens or sends says so)
        // derived: the window title changes with the file, not with every tenth of a second played
        val sending by remember { androidx.compose.runtime.derivedStateOf { Notices.sending()?.title } }
        val name = if (org.phonon.app.isDevBuild()) "${org.phonon.app.buildSuffix().trim()} · $about" else about   // two apps side by side
        val title = when {
            sending != null -> "▶ $sending · $name"
            RxModel.listening -> "● " + tr("Listening") + " · " + name
            else -> name
        }
        Window(onCloseRequest = ::exitApplication, title = title, icon = painterResource("phonon.png"),      // (its look: the set below)
            state = windowState,
            // Ctrl+V on Transmit: content from the clipboard. onKeyEvent (not the preview) comes
            // after the focused element, so a text field keeps its own paste
            onKeyEvent = { e ->
                if (e.type == KeyEventType.KeyDown && e.isCtrlPressed && e.key == Key.V && AppNav.screen == Screen.Transmit) {
                    IncomingContent.paste(); true
                } else false
            }) {
            // every size of the icon (docs/design/icon/make_icons.py): Windows takes the nearest,
            // so the title bar shows the small style (4 dots + pulse) sharp, not the full icon
            // shrunk to a blur (the author)
            androidx.compose.runtime.LaunchedEffect(icon) {
                val set = listOf(16, 20, 24, 32, 40, 48, 64, 128, 256).mapNotNull { s ->
                    UiHooks::class.java.getResourceAsStream("/icons/${icon.first.id}/${if (icon.second || s <= 40) "small" else "full"}_$s.png")?.use { javax.imageio.ImageIO.read(it) }
                }
                if (set.isNotEmpty()) window.iconImages = set
            }
            androidx.compose.runtime.DisposableEffect(Unit) {
                val w = this@Window.window
                mainWindow = w
                // in front = the window has the focus: what comes in then shows on the result
                // card, not as a notification
                val focus = object : java.awt.event.WindowFocusListener {
                    override fun windowGainedFocus(e: java.awt.event.WindowEvent?) = Notices.frontChanged(true)
                    override fun windowLostFocus(e: java.awt.event.WindowEvent?) = Notices.frontChanged(false)
                }
                w.addWindowFocusListener(focus)
                onDispose { w.removeWindowFocusListener(focus) }
            }
            TaskbarProgress(this@Window.window)
            DropArea { PhononMain(about) }
            if (System.getProperty("phonon.frames") != null) EveryFrame()
        }
    }
}

/** The window drawn anew at every frame of the screen, as an animation makes it: for python/tools/app_memory.py
 *  (-Dphonon.frames), which looks whether frames leave memory behind. */
@androidx.compose.runtime.Composable
private fun EveryFrame() {
    var t by remember { mutableStateOf(0L) }
    androidx.compose.runtime.LaunchedEffect(Unit) { while (true) androidx.compose.runtime.withFrameNanos { t = it } }
    androidx.compose.foundation.Canvas(Modifier) { drawCircle(Color.Transparent, (t % 2).toFloat()) }
}

/** While something is on air, its share on the window's taskbar button (green, like a
 *  download's; moving stripes while it is prepared or repeats as a beacon). Read once a second
 *  (Notices.sending); nothing where the system has no such taskbar. */
@androidx.compose.runtime.Composable
private fun TaskbarProgress(window: java.awt.Window) {
    val bar = remember {
        runCatching { java.awt.Taskbar.getTaskbar() }.getOrNull()
            ?.takeIf { it.isSupported(java.awt.Taskbar.Feature.PROGRESS_STATE_WINDOW) && it.isSupported(java.awt.Taskbar.Feature.PROGRESS_VALUE_WINDOW) }
    } ?: return
    val onAir = TxModel.playing || TxQueue.running
    androidx.compose.runtime.LaunchedEffect(onAir) {
        try {
            while (onAir) {
                val f = Notices.sending()?.fraction ?: -1.0
                if (f < 0) bar.setWindowProgressState(window, java.awt.Taskbar.State.INDETERMINATE)
                else { bar.setWindowProgressState(window, java.awt.Taskbar.State.NORMAL); bar.setWindowProgressValue(window, (f * 100).toInt()) }
                kotlinx.coroutines.delay(1000)
            }
        } finally { runCatching { bar.setWindowProgressState(window, java.awt.Taskbar.State.OFF) } }
    }
}

/** The whole window takes dropped files, pictures and text (to Transmit); while something is
 *  dragged over it, a frame and a line say so. */
@OptIn(ExperimentalComposeUiApi::class)
@androidx.compose.runtime.Composable
private fun DropArea(content: @androidx.compose.runtime.Composable () -> Unit) {
    var over by remember { mutableStateOf(false) }
    val target = remember {
        object : DragAndDropTarget {
            override fun onEntered(event: DragAndDropEvent) { over = true }
            override fun onExited(event: DragAndDropEvent) { over = false }
            override fun onEnded(event: DragAndDropEvent) { over = false }
            override fun onDrop(event: DragAndDropEvent): Boolean {
                over = false
                val inc = runCatching { fromTransferable(event.awtTransferable) }.getOrElse {
                    org.phonon.ui.TxModel.incomingNote = it.message ?: it.toString(); return false
                } ?: return false
                IncomingContent.accept(inc)
                return true
            }
        }
    }
    Box(Modifier.fillMaxSize().dragAndDropTarget(shouldStartDragAndDrop = { true }, target = target)) {
        content()
        if (over) Box(Modifier.fillMaxSize().background(Color(0x5520C080)).border(3.dp, Color(0xFF20C080)),
            contentAlignment = Alignment.Center) {
            BasicText(tr("Drop to send"), style = TextStyle(fontSize = 28.sp, color = Color.White))
        }
    }
}
