package org.phonon.app

import java.util.concurrent.atomic.AtomicBoolean
import javax.swing.SwingUtilities
import kotlin.concurrent.thread

/**
 * The PC's file dialogs, on a thread of their own: the window goes on drawing behind an open one, and Windows gets a thread
 * prepared the way its dialog wants it (the UI thread belongs to Java).
 */
object PcDialogs {
    /** Nobody closes a dialog so fast: it closed by itself (run 60: it showed for a part of a second and was gone). */
    private const val BY_ITSELF_MS = 400L
    private val open = AtomicBoolean()

    /** [dialog] gives a path or several, "" when cancelled; [work] is done with that beside the UI (a file is read), and
     *  what it returns is run on the UI thread. One dialog at a time: a second tap does nothing. */
    fun ask(name: String, dialog: () -> String, work: (String) -> () -> Unit) {
        if (!open.compareAndSet(false, true)) return
        thread(isDaemon = true, name = "file-dialog") {
            var after: () -> Unit = {}
            try { after = work(try { answer(name, dialog) } finally { open.set(false) }) }
            catch (e: Exception) { AppLog.error("$name dialog", e) }
            SwingUtilities.invokeLater(after)
        }
    }

    /** One that closed by itself is opened once more. */
    internal fun answer(name: String, dialog: () -> String, nowMs: () -> Long = { System.nanoTime() / 1_000_000 }): String {
        val from = nowMs()
        val first = dialog()
        val ms = nowMs() - from
        if (first.isNotEmpty() || ms >= BY_ITSELF_MS) return first
        AppLog.event("$name dialog: closed by itself after $ms ms, opened again")
        return dialog()
    }
}
