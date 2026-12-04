package org.phonon.ui

import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.phonon.app.CrashReport
import java.io.File

/** The last crash's report (CrashReport), shown once at the next start: Copy puts it on the
 *  clipboard to send to the developer, Close deletes it. Nothing is shown without one. */
@Composable
fun CrashDialog(file: File = remember { CrashReport.file() }) {
    var report by remember { mutableStateOf(CrashReport.pending(file)) }
    val text = report ?: return
    val clip = LocalClipboardManager.current
    var copied by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = {},                 // only Close ends it: the report is not lost by a stray tap
        title = { Text(tr("Error report")) },
        text = {
            androidx.compose.foundation.layout.Column {
                Text(tr("The app stopped because of an error last time. Copy the report and send it to the developer."))
                if (copied.isNotEmpty()) Text(copied, color = MaterialTheme.colorScheme.primary, fontSize = 13.sp)
                SelectionContainer(Modifier.heightIn(max = 320.dp).verticalScroll(rememberScrollState())) {
                    Text(text, fontFamily = FontFamily.Monospace, fontSize = 11.sp)
                }
            }
        },
        confirmButton = {
            // the clipboard can be busy (Windows: another program holds it): said, not thrown
            Button(onClick = {
                copied = runCatching { clip.setText(AnnotatedString(text)) }
                    .fold({ tr("Copied ✓") }, { trf("Cannot copy: %s", it.message ?: it.toString()) })
            }) { Text(tr("Copy")) }
        },
        dismissButton = {
            OutlinedButton(onClick = { CrashReport.dismiss(file); report = null }) { Text(tr("Close")) }
        },
    )
}
