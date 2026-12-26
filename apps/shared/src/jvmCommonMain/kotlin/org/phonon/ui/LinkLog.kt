package org.phonon.ui

import org.phonon.app.AppLog
import org.phonon.app.appDataDir
import java.io.File
import java.io.Writer
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * The log of the two-way link (the author, 2026-12-25: a session that went wrong could not be looked at afterwards):
 * one text file for each listening in which a link did something, `links/DATE_TIME.txt` in the app's folder. A line:
 * the clock, the seconds of sound heard so far (the place in the recording of the same listening), what happened.
 * Frames, bursts, SNRs, our sounds; never a name or a content.
 *
 * Written from the decoder and the playback thread, line by line: what was written stays if the app dies.
 */
object LinkLog {
    private const val KEEP = 100
    /** Two hours of a busy link are ~0.5 MB. */
    private const val MAX_BYTES = 4_000_000L

    /** (a test has its own) */
    internal var dir: () -> File = { File(appDataDir(), "links") }
    private var out: Writer? = null
    private var written = 0L
    private var failed = false

    /** A new listening: its first line will make its file. */
    @Synchronized fun next() {
        runCatching { out?.close() }
        out = null
        written = 0
        failed = false
    }

    @Synchronized fun line(seconds: Double, text: String) {
        if (failed || written > MAX_BYTES) return
        try {
            val now = Date()
            val w = out ?: open(now).also { out = it }
            val s = String.format(Locale.US, "%tT.%<tL %8.2f  %s\n", now, seconds, text)
            w.write(s)
            w.flush()
            written += s.length
            if (written > MAX_BYTES) w.write("the log is full\n")
        } catch (e: java.io.IOException) {
            failed = true                                // (said once: a full disk must not stop the link)
            AppLog.error("link log", e)
        }
    }

    private fun open(now: Date): Writer {
        val d = dir().apply { mkdirs() }
        d.listFiles { f -> f.name.endsWith(".txt") }.orEmpty().sortedByDescending { it.name }.drop(KEEP - 1).forEach { it.delete() }
        val s = SettingsStore.current
        val w = File(d, SimpleDateFormat("yyyy-MM-dd_HH-mm-ss", Locale.US).format(now) + ".txt").bufferedWriter()
        w.write("${runCatching { org.phonon.app.CoreModems.about() }.getOrDefault("")}, ${org.phonon.app.platformInfo()}\n")
        w.write("by ${listOf("radio", "air", "ultrasound")[s.linkWay]}, PTT by ${if (s.linkHand) "hand" else "VOX"}, pause ${s.linkPauseS} s, pictures ${s.linkPicture} q${s.linkQuality}, level ${s.level}\n")
        return w
    }
}
