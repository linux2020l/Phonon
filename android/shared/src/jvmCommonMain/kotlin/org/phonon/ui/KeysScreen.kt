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
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.phonon.app.Core

/** One trusted key: who, its short fingerprint, and the "CALLSIGN KEY" line it came from. */
data class TrustedKey(val callsign: String, val fingerprint: String, val line: String)

/**
 * Keys (ROADMAP 21, DESIGN 3.10): my signing key (callsign, fingerprint, the line to give
 * others) and the keys I trust (add a line someone gave me, remove one). Signing proves who
 * sent a transmission and is allowed on amateur bands; it does not hide anything (that is
 * encryption, which is not). The secret half never leaves this device.
 */
@Composable
fun KeysScreen(wide: Boolean) {
    // bumps after every change, so both cards read the core again
    var version by remember { mutableStateOf(0) }
    val mine = remember(version) { TxModel.keyInfo() }
    val trusted = remember(version) {
        runCatching {
            Json.parseToJsonElement(Core.str("trusted_keys")).jsonArray.map {
                val o = it.jsonObject
                TrustedKey(o["callsign"]!!.jsonPrimitive.content, o["fingerprint"]!!.jsonPrimitive.content, o["line"]!!.jsonPrimitive.content)
            }
        }.getOrDefault(emptyList())
    }
    Panes(wide, { MyKey(mine) { version++ } }, { Trusted(trusted) { version++ } })
}

@Composable
private fun MyKey(info: JsonObject, changed: () -> Unit) {
    val clip = LocalClipboardManager.current
    var copied by remember { mutableStateOf(false) }
    Section("My key") {
        val call = info["callsign"]?.jsonPrimitive?.content
        if (call != null) {
            Text(call, fontSize = 26.sp, fontWeight = FontWeight.Bold)
            Text("fingerprint " + (info["fingerprint"]?.jsonPrimitive?.content ?: ""), fontFamily = FontFamily.Monospace, fontSize = 13.sp)
            val line = info["line"]?.jsonPrimitive?.content ?: ""
            SelectionContainer { Text(line, fontFamily = FontFamily.Monospace, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            Button(onClick = { clip.setText(AnnotatedString(line)); copied = true }) { Text(if (copied) "Copied ✓" else "Copy my key") }
            Hint("Give this line to the people who should recognise your transmissions: they add it under Trusted keys. " +
                "It is the public half; the secret half stays on this device. Sign a transmission on Transmit → Sign.")
        } else {
            var newCall by remember { mutableStateOf("") }
            var error by remember { mutableStateOf("") }
            Text("No key yet.", fontWeight = FontWeight.SemiBold)
            OutlinedTextField(newCall, { newCall = it.uppercase().take(16); error = "" }, Modifier.fillMaxWidth(),
                label = { Text("Callsign") }, singleLine = true)
            Button(enabled = newCall.isNotBlank(), onClick = {
                runCatching { Core.str("make_key", newCall.trim()) }
                    .onSuccess { changed() }.onFailure { error = it.message ?: "cannot make the key" }
            }) { Text("Make key") }
            if (error.isNotEmpty()) Text(error, color = LocalSignal.current.bad)
            Hint("A signing key proves who sent a transmission (callsign + Ed25519). Legal on amateur bands: " +
                "it does not hide the content. Made once; kept only on this device.")
        }
    }
}

@Composable
private fun Trusted(keys: List<TrustedKey>, changed: () -> Unit) {
    val sig = LocalSignal.current
    var line by remember { mutableStateOf("") }
    var note by remember { mutableStateOf("") }
    var removing by remember { mutableStateOf<String?>(null) }    // the line asked about
    Section("Trusted keys") {
        if (keys.isEmpty()) Hint("None yet. A signed transmission from someone you trust shows their callsign in green.")
        keys.forEach { k ->
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(k.callsign, fontWeight = FontWeight.SemiBold)
                    Text(k.fingerprint, fontFamily = FontFamily.Monospace, fontSize = 12.sp,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                if (removing == k.line) {
                    // a second tap: removing is not undone by itself
                    TextButton(onClick = { removing = null }) { Text("Keep") }
                    TextButton(onClick = {
                        runCatching { Core.str("untrust_key", k.line) }
                            .onSuccess { note = "${k.callsign} removed"; changed() }
                            .onFailure { note = it.message ?: "cannot remove" }
                        removing = null
                    }) { Text("Remove", color = sig.bad) }
                } else TextButton(onClick = { removing = k.line }) { Text("Remove") }
            }
        }
    }
    Section("Add a key") {
        OutlinedTextField(line, { line = it; note = "" }, Modifier.fillMaxWidth(),
            label = { Text("CALLSIGN KEY (the line they gave you)") }, singleLine = true,
            textStyle = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(enabled = line.isNotBlank(), onClick = {
                runCatching { Core.str("trust_key", line.trim()) }
                    .onSuccess { call -> note = "$call trusted"; line = ""; changed() }
                    .onFailure { note = "Not added: ${it.message}" }
            }) { Text("Trust") }
        }
        if (note.isNotEmpty()) Text(note, color = if (note.startsWith("Not")) sig.bad else sig.ok)
        Hint("Only add a key you got from its owner directly (in person, a call you recognise): " +
            "anyone can make a key with any callsign. A received signed message also offers \"Trust this key\".")
    }
}
