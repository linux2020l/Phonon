package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/**
 * Seconds on air of the list's modems for the content chosen now, worked out in the background and kept while the
 * encoded content has the same shape. State on the UI thread.
 */
object Airtimes {
    /** Modem id -> seconds; a missing one is not known (yet). */
    val seconds = mutableStateMapOf<String, Double>()

    /** The seconds are being worked out (new content or another list): a missing one is
     *  shown as a pulsing "…", not as a dash (UI fix 2026-12-02, the author: the old values
     *  stayed on screen while new ones were computed). */
    var pending by mutableStateOf(false)

    private var newest = 0

    /** Seconds on air for the modems of a list (in the background, one by one; one list at
     *  a time, the newest next: each change used to start one more thread). The core reads
     *  them from the plan without coding anything (C5a). */
    fun compute(list: List<ModemChoice>) {
        // only the modems not known yet for this content (the others stay valid until
        // keepOrClear / contentIs clear them)
        val todo = list.filter { it.id !in seconds }
        val seq = ++newest
        if (todo.isEmpty()) { pending = false; return }
        val version = TxModel.encodeVersion
        pending = true
        worker.submit {
            try {
                for (m in todo) {
                    if (TxModel.encodeVersion != version) return@submit
                    val s = runCatching { airtimeOf(m.id) }.getOrNull() ?: continue
                    TxModel.post { if (TxModel.encodeVersion == version) seconds[m.id] = s }
                }
            } finally {
                // only the newest list ends the wait (an older one may be skipped or stop early)
                TxModel.post { if (seq == newest) pending = false }
            }
        }
    }

    private val worker = org.phonon.app.LatestWorker("airtimes")

    /** A modem's airtime as the list shows it: the chosen modem with the choices made for it
     *  (error correction, block length, repair: what Build will use), every other modem with
     *  its defaults. */
    private fun airtimeOf(id: String): Double {
        if (id != TxModel.modem) return TxModel.tx.airtime(id)
        val o = TxModel.buildOptions(m = id)
        return TxModel.tx.airtime(id, o.fec, o.depth, o.repairPct)
    }

    /** The modem whose list entry was worked out with the choices made (not the defaults). */
    private var optionsAirtimeOf: String? = null

    /** Entries to put back to their defaults (UI thread). An id leaves only when its new time
     *  has arrived: the worker runs the newest request only, and a skipped one must not leave
     *  an entry with another modem's choices behind. */
    private val backToDefaults = mutableSetOf<String>()

    /**
     * After the error correction, block length or repair changed, or another modem was
     * chosen: only the entries this touches are worked out again (the author, 2026-12-20: a
     * changed FEC did not change the list): the chosen modem's with the choices, and the one
     * chosen before back to its defaults. The rest of the list stays.
     */
    fun refreshChosen() {
        optionsAirtimeOf?.takeIf { it != TxModel.modem }?.let { backToDefaults += it }
        backToDefaults -= TxModel.modem
        optionsAirtimeOf = TxModel.modem
        val ids = backToDefaults.toList() + TxModel.modem
        val version = TxModel.encodeVersion
        chosenWorker.submit {
            for (id in ids) {
                if (TxModel.encodeVersion != version) return@submit
                val s = runCatching { airtimeOf(id) }.getOrNull()
                TxModel.post {
                    if (TxModel.encodeVersion == version) {
                        if (s != null) seconds[id] = s else seconds.remove(id)
                        if (id != TxModel.modem) backToDefaults -= id
                    }
                }
            }
        }
    }

    private val chosenWorker = org.phonon.app.LatestWorker("airtime-chosen")

    /** What the content was made from when they were worked out (TxModel.contentKey). */
    private var made: List<Any?>? = null

    /** The content is made from [what] now: other content than before drops every airtime at once. True: it is other. */
    internal fun contentIs(what: List<Any?>): Boolean {
        if (what == made) return false
        seconds.clear(); made = what; shape = null
        return true
    }

    /** The encoded content's shape: an airtime is read from the plan, which depends only on
     *  the parts' sizes and form, not on the bytes in them. */
    private var shape: List<Any?>? = null

    /** After an encoding (on the UI thread): the seconds stay when the encoded content has
     *  the same shape as the one they were computed for (a modem change that did not change
     *  the content), else they go. */
    internal fun keepOrClear(o: org.phonon.app.ContentSet) {
        val print = listOf(TxModel.content, o.sent, o.bytes, o.parts, o.sizeText, o.autoGrid)
        if (print != shape) { seconds.clear(); shape = print }
    }
}
