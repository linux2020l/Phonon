package org.phonon.ui

import org.phonon.app.AppLog
import org.phonon.app.CrashReport
import java.io.File
import java.net.URLEncoder
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

/**
 * What Settings -> Report a problem sends (ReportDialog): a text block with what a developer
 * needs to reproduce a problem, the link to the GitHub form, and the last recording as a zip.
 *
 * Privacy (CLAUDE.md: no personal data): the block holds the version, the system, the
 * device model, the audio settings and the app's recent events (AppLog). Never the content
 * (pictures, texts, keys), never a folder path, never the callsign; [scrub] then takes out
 * the user's home folder, the account name and the callsign wherever they still appear (a
 * stack trace can quote a path). The user sees the whole text before it goes anywhere.
 */
object BugReport {
    /** The GitHub forms (.github/ISSUE_TEMPLATE in the repository). */
    const val BUG = "bug.yml"
    const val RECEPTION = "reception.yml"

    /** GitHub takes attachments up to 25 MB (a little less here: MB vs MiB). */
    const val ATTACH_MAX = 25_000_000L

    /** The diagnostics block. Its parts are parameters so that a test can give its own. */
    fun diagnostics(
        about: String,
        platform: String = org.phonon.app.platformInfo(),
        s: Settings = SettingsStore.current,
        crash: String? = CrashReport.pending(),
        log: List<String> = AppLog.lines(),
        inputs: Int = runCatching { org.phonon.app.AudioDevices.inputs().size }.getOrDefault(-1),
        outputs: Int = runCatching { org.phonon.app.AudioDevices.outputs().size }.getOrDefault(-1),
    ): String {
        val b = StringBuilder()
        b.appendLine(about)
        b.appendLine(platform)
        b.appendLine("language ${s.language} · UI ${s.ui} · theme ${s.theme}")
        // the device labels are the system's names ("Microphone (Realtek)"); a Bluetooth one can
        // carry a name its owner gave it: the user reads the block before sending
        b.appendLine("input: ${s.inputDevice} (source ${s.micSource}, $inputs found) · output: ${s.outputDevice} ($outputs found) · level ${s.level}")
        b.appendLine("save audio ${s.saveAudio} · SSTV ${s.detectSstv} · auto-stop ${s.autoStop} · idle stop ${s.idleStopH} h" +
            " · VOX tone ${s.leadInMs} ms · FM comp ${s.fmEmphasisComp} · end sound ${s.endSound} · waterfall ${s.waterfall} ${s.waterfallFps} fps fft ${s.fftSize}")
        if (s.recentUse.isNotEmpty()) b.appendLine("recent modems: ${s.recentUse.take(3).joinToString()}")
        if (crash != null) {
            b.appendLine()
            b.appendLine("-- last crash --")
            b.appendLine(crash.trimEnd())
        }
        b.appendLine()
        b.appendLine("-- recent events (${log.size}) --")
        if (log.isEmpty()) b.appendLine("(none)") else log.forEach { b.appendLine(it) }
        return scrub(b.toString().trimEnd(), callsign = s.callsign)
    }

    /**
     * Takes the personal bits out of [text]: the home folder (C:\Users\NAME, /home/NAME,
     * with either slash) becomes "~", the account name and the callsign become "<user>" /
     * "<callsign>". A name of 1-2 letters or "root" (Android's) is left: replacing it would
     * cut up ordinary words.
     */
    fun scrub(
        text: String,
        home: String? = System.getProperty("user.home"),
        user: String? = System.getProperty("user.name"),
        callsign: String = "",
    ): String {
        var t = text
        if (!home.isNullOrBlank() && home.length > 3) {
            // a path can be written with \ or /, and Windows does not care about the case
            for (h in setOf(home, home.replace('\\', '/'), home.replace('/', '\\')))
                t = t.replace(h, "~", ignoreCase = true)
        }
        fun word(w: String?, by: String) {
            if (w.isNullOrBlank() || w.length < 3 || w.equals("root", true)) return
            // whole words only: "jdoe" goes, "jdoeque" stays
            t = Regex("(?i)(?<![\\p{L}\\p{N}])" + Regex.escape(w) + "(?![\\p{L}\\p{N}])").replace(t, by)
        }
        word(user, "<user>")
        word(callsign.trim(), "<callsign>")
        return t
    }

    /** The form on GitHub, with the version filled in (an issue form takes a field's value
     *  from the address by the field's id). The diagnostics go by the clipboard: an address
     *  is cut somewhere after ~8 kB. */
    fun issueUrl(template: String, about: String): String =
        "$PROJECT_URL/issues/new?template=$template&version=" + URLEncoder.encode(about, "UTF-8").replace("+", "%20")

    /** The newest recording (Settings -> "Save the audio heard": live_*.wav), or null. */
    fun lastRecording(dir: File = RxModel.recordDir): File? =
        dir.listFiles { f -> f.isFile && f.name.startsWith("live_") && f.name.endsWith(".wav") }
            ?.maxByOrNull { it.lastModified() }

    /**
     * [wav] packed into a zip in [outDir] (GitHub does not take .wav files), copied in
     * pieces: a recording can be hours long and is never read whole (RULES 1). An older
     * zip there is removed first, so the folder holds one at most. Slow for a big file:
     * call it off the UI thread.
     */
    fun zipRecording(wav: File, outDir: File = File(org.phonon.app.appDataDir(), "report")): File {
        outDir.mkdirs()
        outDir.listFiles { f -> f.name.endsWith(".zip") }?.forEach { it.delete() }
        val zip = File(outDir, "phonon_${wav.nameWithoutExtension}.zip")
        try {
            ZipOutputStream(zip.outputStream().buffered()).use { z ->
                z.putNextEntry(ZipEntry(wav.name))
                wav.inputStream().use { it.copyTo(z, 64 * 1024) }
                z.closeEntry()
            }
        } catch (e: Exception) {
            zip.delete()                         // no half-written zip left behind
            throw e
        }
        return zip
    }
}
