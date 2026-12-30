package org.phonon.ui

import java.util.Locale

/**
 * What the notifications say, the same on the phone and the PC (ROADMAP 1 item 2):
 *
 * - **sending**: what is on air now (the queue's file n of m, or the Transmit screen's
 *   signal), how far it got, and a Stop. Android shows it from TransmitService (the
 *   foreground service that keeps a long transmission going with the screen off); the PC
 *   shows the progress on its taskbar button and offers Stop in the tray menu.
 * - **received**: what came in while the app was not in front, in one notification that
 *   grows (Android), or one Windows notification per reception (the PC). Cleared when the
 *   app comes to the front: there the result card already shows it.
 *
 * Only texts and state live here, free of Android and AWT, so desktopTest checks them; the
 * platform shells (UiHooks.sendingChanged / receivedChanged) only show what this gives.
 * Everything here runs on the UI thread.
 */
object Notices {
    /** The sending notification. [fraction]: 0..1 of this transmission, or -1 when not known
     *  (being prepared, or a beacon that repeats until stopped). */
    data class Sending(val title: String, val text: String, val fraction: Double)

    /** What is on air now, read from the queue and the Transmit screen; null: nothing. The
     *  platform reads it about once a second while [UiHooks.sendingChanged] said "on". */
    fun sending(): Sending? {
        if (TxQueue.running) {
            val all = TxQueue.entries.toList()
            val i = all.indexOfFirst { it.state == QState.Sending || it.state == QState.Preparing }
            if (i < 0) return Sending(tr("Sending the queue"), "", -1.0)    // between two files
            val e = all[i]
            return sendingLine(e.item.name, i + 1, all.size,
                if (e.state == QState.Sending) e.played else -1.0, e.airtime)
        }
        if (LinkModel.active) {
            val v = LinkModel.view
            return Sending(tr("Two-way link"), if (v.state == "calling") tr("calling") + " " + v.partner else v.partner, -1.0)
        }
        if (CameraModel.on) return Sending(tr("Live"), tr("until stopped"), -1.0)
        if (TxModel.playing)
            return sendingLine(screenContent(), 0, 0, TxModel.position, TxModel.playingAirtime, loop = TxModel.beacon)
        return null
    }

    /**
     * The sending notification for one transmission: [index] of [total] in the queue (total
     * 0: the Transmit screen's own signal), [played] of [airtime] seconds ([played] < 0: it
     * is being prepared), [loop]: a beacon, which has no end.
     */
    fun sendingLine(name: String, index: Int, total: Int, played: Double, airtime: Double, loop: Boolean = false): Sending {
        val title = if (total > 0) trf("Sending %d of %d", index, total) else tr("Sending")
        val text = when {
            played < 0 -> "$name · " + tr("preparing")
            loop -> "$name · " + tr("repeating until stopped")
            airtime > 0 -> "$name · ${clock(played)} / ${clock(airtime)}"
            else -> name
        }
        val fraction = if (played >= 0 && airtime > 0 && !loop) (played / airtime).coerceIn(0.0, 1.0) else -1.0
        return Sending(title, text, fraction)
    }

    /** The Transmit screen's content, by name (a message has none of its own). */
    private fun screenContent(): String = when (TxModel.content) {
        "picture" -> TxModel.imageName.ifEmpty { tr("Picture") }
        "file" -> TxModel.fileName.ifEmpty { tr("File") }
        "voice" -> TxModel.voiceName.ifEmpty { tr("Voice message") }
        else -> tr("Message")
    }

    private fun clock(s: Double): String {
        val t = s.toInt().coerceAtLeast(0)
        return if (t >= 3600) String.format(Locale.US, "%d:%02d:%02d", t / 3600, t / 60 % 60, t % 60)
               else String.format(Locale.US, "%d:%02d", t / 60, t % 60)
    }

    private var wasSending = false

    /** Something started or stopped playing (TxModel.play / its end, the queue's start / end):
     *  tells the platform when the answer of "is anything on air" changes. */
    fun changed() {
        // (a link is "on air" from the call to its end, not frame by frame)
        val now = TxModel.playing || TxQueue.running || LinkModel.active
        if (now == wasSending) return
        wasSending = now
        UiHooks.sendingChanged(now)
    }

    /** The notification's Stop: the queue if it runs, else the Transmit screen's signal. [why]: not the
     *  user stopped it, the screen says what did. */
    fun stopSending(why: String = "") {
        if (TxQueue.running) TxQueue.stop(why) else if (TxModel.playing) TxModel.stop(why) else if (LinkModel.active) LinkModel.end()
    }

    /** Something about the sending that goes on, for the screen (on the UI thread). */
    fun whileSending(text: String) {
        if (TxQueue.running) TxQueue.note = text else if (TxModel.playing) TxModel.playNote = text
    }

    /** One reception: [kind] is "Picture", "Message", "Voice message", "File" or "Call" (English, as
     *  tr() takes it); [path]: where it was saved, or null (auto-save off). Of the two-way link: [talk], with whom, and [text], a message's words. */
    data class Got(val kind: String, val name: String, val ok: Boolean, val path: String?, val text: String = "", val talk: String = "")

    /** What was received while the app was not in front, newest first (at most [MAX_UNSEEN]). */
    val unseen = mutableListOf<Got>()
    const val MAX_UNSEEN = 50

    /** Whether the app is what the user looks at (Android: the Activity started; the PC:
     *  the window has the focus). Set by the platform. */
    var appInFront = true
        private set

    /** A reception ended with something (complete or partial). Only counted while the app is
     *  not in front: in front, the result card says it. */
    fun received(g: Got) {
        if (appInFront) return
        unseen.add(0, g)
        if (unseen.size > MAX_UNSEEN) unseen.removeAt(unseen.size - 1)
        UiHooks.receivedChanged()
    }

    /** The app came to the front or left it; to the front clears what it now shows itself. */
    fun frontChanged(front: Boolean) {
        appInFront = front
        if (front && unseen.isNotEmpty()) {
            unseen.clear()
            UiHooks.receivedChanged()
        }
    }

    /** A line of a talk as its notification says it, as a messenger does: the words; what it is, if it has none. */
    fun inChat(g: Got): String = g.text.replace('\n', ' ').ifEmpty { tr(if (g.kind == "Call") "calls you" else g.kind) }

    /** The received notification's title when all of it is one partner's: the name; null: it is not. */
    fun partner(items: List<Got>): String? = items.map { it.talk }.distinct().singleOrNull()?.ifEmpty { null }

    /** The notification was tapped: the talk it is about, else Receive. */
    fun open(name: String?) {
        if (name.isNullOrEmpty()) { AppNav.screen = Screen.Receive; return }
        AppNav.screen = Screen.Link
        Talks.load { Talks.find(name)?.let { LinkModel.open(it) } }
    }

    /** The received notification: a title with the count, a line by kind ("Pictures: 2 ·
     *  Messages: 1"; counts after a colon, so Ukrainian needs no plural forms), and one
     *  line per item, newest first. null: nothing to show. */
    data class Summary(val title: String, val kinds: String, val lines: List<String>)

    fun summary(items: List<Got>): Summary? {
        if (items.isEmpty()) return null
        val order = listOf("Call" to "Calls", "Picture" to "Pictures", "Message" to "Messages", "Voice message" to "Voice messages", "File" to "Files")
        val kinds = order.mapNotNull { (one, many) ->
            items.count { it.kind == one }.takeIf { it > 0 }?.let { trf("$many: %d", it) }
        }.joinToString(" · ")
        val lines = items.map { g -> if (g.talk.isNotEmpty()) g.talk + ": " + inChat(g) else tr(g.kind) + ": " + g.name + (if (g.ok) "" else " (" + tr("partial") + ")") }
        return Summary(trf("Received: %d", items.size), kinds, lines)
    }
}
