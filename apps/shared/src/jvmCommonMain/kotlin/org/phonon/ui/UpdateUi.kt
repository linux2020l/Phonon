package org.phonon.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * The update check's two places in the UI (UpdateCheck, DECISIONS I9): the question at the
 * first start, and the Settings section.
 */

/**
 * At the start: the question, once (after the beta notice, so that two dialogs never stand
 * on each other), then the day's check if it is due. Nothing is shown when this app's
 * version is not known (the core not loaded): there is nothing to compare.
 */
@Composable
fun UpdateAsk(about: String) {
    val s = SettingsStore.current
    val known = UpdateCheck.currentVersion(about) != null
    // the start-up check: once the settings are loaded, and again when the answer turns it on
    LaunchedEffect(SettingsStore.ready, s.updateAsked, s.updateCheck) {
        if (SettingsStore.ready && known) UpdateCheck.atStart(about)
    }
    if (!SettingsStore.ready || !known || s.updateAsked) return
    if (isBeta(about) && s.betaNoticeSeen != about) return
    fun answer(yes: Boolean) = SettingsStore.update { it.copy(updateAsked = true, updateCheck = yes) }
    AlertDialog(
        onDismissRequest = {},                 // only a button closes it: it is asked once
        title = { Text(tr("Notify about new versions?")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(tr("Once a day, at the start, Phonon can ask GitHub whether a newer version is out and show a notification. Nothing is downloaded or installed."))
                Text(tr("This needs internet access, and each check shows GitHub your IP address. Without internet nothing happens."))
                Text(tr("You can change it any time in Settings → Updates."), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
        confirmButton = { AppButton({ answer(true) }) { Text(tr("Yes, notify me")) } },
        dismissButton = { AppOutlinedButton({ answer(false) }) { Text(tr("No")) } },
    )
}

/** Settings → Updates: the switch, "Check now" and its result. */
@Composable
fun UpdatesSection(about: String) {
    val s = SettingsStore.current
    val uri = LocalUriHandler.current
    Section(tr("Updates")) {
        SwitchRow(tr("Notify about new versions"),
            tr("once a day at the start, asks GitHub (needs internet; GitHub sees your IP address); nothing is downloaded"),
            s.updateCheck) { v -> SettingsStore.update { it.copy(updateCheck = v, updateAsked = true) } }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            AppOutlinedButton({ UpdateCheck.now(about) }, enabled = !UpdateCheck.checking) { Text(tr("Check now")) }
            if (UpdateCheck.status.isNotEmpty()) Text(UpdateCheck.status, fontSize = 13.sp)
        }
        // the links come only from UpdateCheck.parse: the page under the project's releases,
        // the installer only at its one expected address; the browser downloads it
        UpdateCheck.found?.let { r ->
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                if (r.download != null) {
                    AppButton({ runCatching { uri.openUri(r.download) } }) { Text(trf("Download %s", r.download.substringAfterLast('/'))) }
                    AppOutlinedButton({ runCatching { uri.openUri(r.url) } }) { Text(tr("Release page")) }
                } else AppButton({ runCatching { uri.openUri(r.url) } }) { Text(trf("Open Phonon %s on GitHub", r.version)) }
            }
        }
    }
}
