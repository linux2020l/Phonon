package org.phonon.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.phonon.app.CoreKeys
import org.phonon.app.KeyInfo

/** One trusted key: who, its short fingerprint, and the "CALLSIGN KEY" line it came from. */

/**
 * Keys (ROADMAP 21, DESIGN T8): my signing key (callsign, fingerprint, the line to give
 * others) and the keys I trust (add a line someone gave me, remove one). Signing proves who
 * sent a transmission and is allowed on amateur bands; it does not hide anything (that is
 * encryption, which is not). The secret half never leaves this device.
 */
@Composable
fun KeysScreen(wide: Boolean) {
    // bumps after every change, so both cards read the core again
    var version by remember { mutableStateOf(0) }
    val mine = remember(version) { TxModel.keyInfo() }
    val trusted = remember(version) { runCatching { CoreKeys.trusted() }.getOrDefault(emptyList()) }
    val problem = remember(version) { runCatching { CoreKeys.problem() }.getOrDefault(org.phonon.app.KeyProblem()) }
    Panes(wide, { MyKey(mine, problem.ownKey) { version++ } }, { Trusted(trusted, problem) { version++ } })
}

@Composable
private fun MyKey(info: KeyInfo?, unreadable: Boolean, changed: () -> Unit) {
    val clip = LocalClipboardManager.current
    var copied by remember { mutableStateOf(false) }
    Section(tr("My key")) {
        if (info != null) {
            Text(info.callsign, fontSize = 26.sp, fontWeight = FontWeight.Bold)
            Text(tr("fingerprint ") + info.fingerprint, fontFamily = FontFamily.Monospace, fontSize = 13.sp)
            val line = info.line
            SelectionContainer { Text(line, fontFamily = FontFamily.Monospace, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            // the system clipboard can be busy (Windows: another program holds it open): a
            // failed copy is said, it does not throw out of the click (found by MonkeyTest)
            var copyError by remember { mutableStateOf("") }
            AppButton(onClick = {
                runCatching { clip.setText(AnnotatedString(line)) }
                    .onSuccess { copied = true; copyError = "" }
                    .onFailure { copied = false; copyError = trf("Cannot copy: %s", it.message ?: it.toString()) }
            }) { Text(if (copied) tr("Copied ✓") else tr("Copy my key")) }
            if (copyError.isNotEmpty()) Text(copyError, color = MaterialTheme.colorScheme.error, fontSize = 13.sp)
            Hint(tr("Give this line to the people who should recognise your transmissions: they add it under Trusted keys. It is the public half; the secret half stays on this device. Sign a transmission on Transmit → Sign."))
        } else {
            var newCall by remember { mutableStateOf("") }
            var error by remember { mutableStateOf("") }
            if (unreadable) Text(tr("The key file signing_key is damaged: put back a copy of it, or move it away to make a new key."),
                color = LocalSignal.current.bad)
            else Text(tr("No key yet."), fontWeight = FontWeight.SemiBold)
            OutlinedTextField(newCall, { newCall = it.uppercase().take(16); error = "" }, fieldHeight.fillMaxWidth(),
                label = { Text(tr("Callsign")) }, singleLine = true)
            AppButton(enabled = newCall.isNotBlank() && !unreadable, onClick = {
                runCatching { CoreKeys.make(newCall.trim()) }
                    .onSuccess { changed() }.onFailure { error = it.message ?: "cannot make the key" }
            }) { Text(tr("Make key")) }
            if (error.isNotEmpty()) Text(error, color = LocalSignal.current.bad)
            Hint(tr("A signing key proves who sent a transmission (callsign + Ed25519). Legal on amateur bands: it does not hide the content. Made once; kept only on this device."))
        }
    }
}

@Composable
private fun Trusted(keys: List<KeyInfo>, problem: org.phonon.app.KeyProblem, changed: () -> Unit) {
    val sig = LocalSignal.current
    var line by remember { mutableStateOf("") }
    var note by remember { mutableStateOf("") }
    var noteBad by remember { mutableStateOf(false) }
    var removing by remember { mutableStateOf<String?>(null) }    // the line asked about
    var other by remember { mutableStateOf(false) }               // asked: this callsign has another key
    Section(tr("Trusted keys")) {
        // (the good keys of the file count, whatever is wrong with the others)
        if (problem.error.isNotEmpty()) Text(trf("The trusted keys cannot be read: %s", problem.error), color = sig.bad, fontSize = 13.sp)
        if (problem.badLines.isNotEmpty()) Text(trf("trusted_keys.txt: not a key, skipped: line %s",
            problem.badLines.take(10).joinToString(", ") + if (problem.badLines.size > 10) ", …" else ""), color = sig.bad, fontSize = 13.sp)
        if (keys.isEmpty()) Hint(tr("None yet. A signed transmission from someone you trust shows their callsign in green."))
        keys.forEach { k ->
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(k.callsign, fontWeight = FontWeight.SemiBold)
                    Text(k.fingerprint, fontFamily = FontFamily.Monospace, fontSize = 12.sp,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                if (removing == k.line) {
                    // a second tap: removing is not undone by itself
                    AppTextButton(onClick = { removing = null }) { Text(tr("Keep")) }
                    AppTextButton(onClick = {
                        runCatching { CoreKeys.untrust(k.line) }
                            .onSuccess { note = trf("%s removed", k.callsign); noteBad = false; changed() }
                            .onFailure { note = it.message ?: tr("cannot remove"); noteBad = true }
                        removing = null
                    }) { Text(tr("Remove"), color = sig.bad) }
                } else AppTextButton(onClick = { removing = k.line }) { Text(tr("Remove")) }
            }
        }
    }
    Section(tr("Add a key")) {
        OutlinedTextField(line, { line = it; note = ""; other = false }, Modifier.fillMaxWidth(),
            label = { Text(tr("CALLSIGN KEY (the line they gave you)")) }, singleLine = true,
            textStyle = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            fun trust(another: Boolean) {
                runCatching { CoreKeys.trust(line.trim(), another) }
                    .onSuccess { call -> note = trf("%s trusted", call); noteBad = false; line = ""; changed() }
                    .onFailure { note = trf("Not added: %s", it.message); noteBad = true }
                other = false
            }
            if (other) {
                // a second tap: from now on two keys would count as this person
                AppButton(onClick = { other = false; note = "" }) { Text(tr("Cancel")) }
                AppTextButton(onClick = { trust(true) }) { Text(tr("Trust both keys"), color = sig.bad) }
            } else AppButton(enabled = line.isNotBlank(), onClick = {
                val call = runCatching { CoreKeys.conflict(line.trim()) }.getOrDefault("")
                if (call.isEmpty()) trust(false)
                else {
                    note = trf("%s already has another key here. Someone else may be using this callsign: ask its owner first.", call)
                    noteBad = true
                    other = true
                }
            }) { Text(tr("Trust")) }
        }
        Text(note, color = if (noteBad) sig.bad else sig.ok)      // (its line is kept while empty: RULES 5)
        Hint(tr("Only add a key you got from its owner directly (in person, a call you recognise): anyone can make a key with any callsign. A received signed message also offers \"Trust this key\"."))
    }
}
