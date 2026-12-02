package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/**
 * The UI's language (Settings -> Language): "en" or "uk". The English text is the key
 * (tr("Listen")): a missing translation shows the English one, and the code stays readable.
 * Lang.code is Compose state, so every text redraws at once when the language changes.
 * The translations: Strings.kt (one map per language; more languages = one more map).
 */
object Lang {
    var code by mutableStateOf("en")
}

/** [s] in the current language (s itself when there is no translation). */
fun tr(s: String): String = when (Lang.code) {
    "uk" -> UK[s] ?: s
    else -> s
}

/** A receive lamp's word in the current language (UK_LAMPS). */
fun lampWord(s: String): String = when (Lang.code) {
    "uk" -> UK_LAMPS[s] ?: s
    else -> s
}
