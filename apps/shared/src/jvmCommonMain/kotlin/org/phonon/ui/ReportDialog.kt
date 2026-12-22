package org.phonon.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import org.phonon.app.AppLog
import org.phonon.app.Jobs
import java.io.File
import java.util.Locale

/**
 * Settings -> Report a problem (and the crash dialog's Report): shows the diagnostics
 * (BugReport) the user is about to send, copies them and opens the GitHub form; shares the
 * last recording as a zip after saying what a recording can hold.
 */
@Composable
fun ReportDialog(about: String, onClose: () -> Unit) {
    val text = remember { BugReport.diagnostics(about) }
    val clip = LocalClipboardManager.current
    val uri = LocalUriHandler.current
    val scope = rememberCoroutineScope()
    var note by remember { mutableStateOf("") }
    var askShare by remember { mutableStateOf(false) }     // the recording's warning is shown
    var busy by remember { mutableStateOf(false) }
    val wav = remember { BugReport.lastRecording() }

    // copy, then open the form: the user pastes into its Diagnostics field. Each step that
    // fails is said (the clipboard can be held by another program; no browser)
    fun send(template: String) {
        note = runCatching { clip.setText(AnnotatedString(text)) }.fold({ tr("Copied: paste it into the form's Diagnostics field.") },
            { trf("Cannot copy: %s", it.message ?: it.toString()) })
        runCatching { uri.openUri(BugReport.issueUrl(template, about)) }.onFailure {
            AppLog.error("open the issue form", it)
            note += "\n" + trf("Cannot open the browser: %s", BugReport.issueUrl(template, about))
        }
    }

    fun share(f: File) {
        busy = true
        note = tr("Packing the recording…")
        val queued = Jobs.submit("report-zip") {
            val r = runCatching {
                val zip = BugReport.zipRecording(f)
                val big = zip.length() > BugReport.ATTACH_MAX
                val said = UiHooks.shareFile?.invoke(zip, "application/zip") ?: zip.path
                (if (big) trf("The zip is %.0f MB, more than GitHub takes (25 MB): share it through a cloud drive and put the link in the issue.",
                    zip.length() / 1e6) + "\n" else "") + said
            }
            r.exceptionOrNull()?.let { AppLog.error("share the recording", it) }
            scope.launch {
                busy = false
                note = r.fold({ it }, { trf("Cannot share: %s", it.message ?: it.toString()) })
            }
        }
        if (!queued) { busy = false; note = tr("Busy, try again") }
    }

    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(tr("Report a problem")) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (!askShare) {
                    Text(tr("Thank you! Pick what went wrong: the details below are copied and the form opens on GitHub (an account is needed). They hold no pictures, messages, keys or folders; read them first."),
                        fontSize = 13.sp)
                    SelectionContainer(Modifier.fillMaxWidth().heightIn(max = 220.dp).verticalScroll(rememberScrollState())) {
                        Text(text, fontFamily = FontFamily.Monospace, fontSize = 10.sp)
                    }
                    AppButton({ send(BugReport.BUG) }, Modifier.fillMaxWidth()) { Text(tr("Something is wrong in the app")) }
                    AppButton({ send(BugReport.RECEPTION) }, Modifier.fillMaxWidth()) { Text(tr("A transmission did not come through")) }
                    if (wav != null) AppOutlinedButton({ askShare = true; note = "" }, Modifier.fillMaxWidth(), enabled = !busy) {
                        Text(tr("Share the last recording…"))
                    } else Hint(tr("A recording helps most with a reception problem: turn on Settings → \"Save the audio heard\", receive again, then come back here."))
                } else if (wav != null) {
                    // (48 kHz, 16-bit, mono: 96 000 bytes a second after the 44-byte header)
                    val minutes = (wav.length() - 44).coerceAtLeast(0) / 96_000.0 / 60
                    Text(String.format(Locale.US, "%s · %.1f min · %.0f MB", wav.name, minutes, wav.length() / 1e6), fontSize = 13.sp)
                    Text(tr("A recording is what the microphone heard: voices in the room can be in it. Listen to it first if unsure."),
                        fontSize = 13.sp, color = MaterialTheme.colorScheme.error)
                    AppOutlinedButton({ UiHooks.playAudio(wav.path) }, Modifier.fillMaxWidth()) { Text(tr("Listen")) }
                    AppButton({ share(wav) }, Modifier.fillMaxWidth(), enabled = !busy) { Text(tr("Share as zip")) }
                    AppTextButton({ askShare = false; note = "" }) { Text(tr("Back")) }
                }
                if (note.isNotEmpty()) Text(note, color = MaterialTheme.colorScheme.primary, fontSize = 13.sp)
            }
        },
        confirmButton = { AppOutlinedButton(onClose) { Text(tr("Close")) } },
    )
}

/** A beta (version 0.x): what that means, once per version, after the settings are loaded. */
fun isBeta(about: String) = about.startsWith("Phonon v0.")

/** The settings file could not be read (SettingsStore.load): the defaults are in use, said once. */
@Composable
internal fun BadSettingsNotice() {
    if (!SettingsStore.damaged) return
    AlertDialog(
        onDismissRequest = {},
        title = { Text(tr("The settings could not be read")) },
        text = { Text(tr("Phonon starts with its default settings. The old file is kept as settings.bad.json in the app's folder.")) },
        confirmButton = { AppButton({ SettingsStore.damaged = false }) { Text(tr("OK")) } },
    )
}

/**
 * The beta notice at the first start of each 0.x version: bugs are expected, the UI is not
 * optimised yet, what comes before 1.0, and a request for reports (the author, 2026-12-05).
 * Closed with OK it stays closed until the next version.
 */
@Composable
fun BetaNotice(about: String) {
    val s = SettingsStore.current
    var report by remember { mutableStateOf(false) }
    if (report) { ReportDialog(about) { report = false }; return }
    if (!SettingsStore.ready || !isBeta(about) || s.betaNoticeSeen == about) return
    fun seen() = SettingsStore.update { it.copy(betaNoticeSeen = about) }
    AlertDialog(
        onDismissRequest = {},                 // only a button closes it: it is shown once
        title = { Text(tr("Phonon is a beta")) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(trf("This is a test version (%s). It can have bugs, and the interface is not optimised yet: on a weaker device some screens can be slow or stutter.",
                    about.substringBefore(" ·")))
                Text(tr("Before 1.0: the final interface with performance settings for weak and powerful devices, neural modems for radios, the channel test with a clear verdict, tests with real radios."))
                Text(tr("The on-air format can still change: use the same version on both sides."))
                Text(tr("Found a bug? Settings → Report a problem. Every report helps."), color = MaterialTheme.colorScheme.primary)
            }
        },
        confirmButton = { AppButton({ seen() }) { Text(tr("OK")) } },
        dismissButton = { AppOutlinedButton({ seen(); report = true }) { Text(tr("Report a problem")) } },
    )
}
