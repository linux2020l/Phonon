package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import org.phonon.app.AppLog
import org.phonon.app.AudioDevices
import org.phonon.app.CorePictures
import org.phonon.app.CoreReceiver
import org.phonon.app.CoreTransmitter
import org.phonon.app.Jobs
import org.phonon.app.LatestWorker
import org.phonon.app.LinkView
import org.phonon.app.PcmSink
import org.phonon.app.Pictures
import org.phonon.app.PlatformImages
import org.phonon.app.Player
import org.phonon.app.RxEvent
import org.phonon.app.SAMPLE_RATE
import org.phonon.app.SignalPlayback
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.ConcurrentLinkedQueue
import kotlin.math.ceil

/** One line of a talk on the Link screen: a message, a picture (its words are the caption), a file of ours or the
 *  partner's, or a note. */
data class LinkLine(
    val n: Long,
    /** "text", "picture", "file", "note" */
    val kind: String,
    val mine: Boolean,
    val text: String,
    val time: String,
    /** the core's number of ours; -1: not handed to it yet */
    val id: Int = -1,
    /** ours: "preparing", "waiting", "sending", "delivered", "failed" (then [why]); the partner's: "coming", "stopped" (the
     *  link ended before it was whole), "" (here) */
    val state: String = "",
    val why: String = "",
    /** the packets still lacking, of all (ours: at the partner's); 0 of 0: not known */
    val missing: Int = 0,
    val of: Int = 0,
    /** ours, waiting: the partner it is for */
    val to: String = "",
    val picture: ImageBitmap? = null,
    /** a picture, a file: where it is; "": nowhere */
    val file: String = "",
    /** it goes, or came, with that ("": not begun) */
    val modem: String = "",
    /** a coming picture's size: its place is there before it is */
    val size: List<Int> = listOf(0, 0),
)

/** A picture about to be sent, on its sheet: it is encoded as it will go while the caption is typed, so the sheet can
 *  say how long it takes. */
class LinkDraft internal constructor(internal val bytes: ByteArray, internal val name: String) {
    /** what goes, as the partner will see it; null: being encoded */
    var picture by mutableStateOf<ImageBitmap?>(null)
        internal set
    var size by mutableStateOf(listOf(0, 0))
        internal set
    /** bytes on air; 0: being encoded */
    var length by mutableStateOf(0L)
        internal set
    var error by mutableStateOf("")
        internal set
    internal var png = ByteArray(0)
}

/**
 * The two-way link (EXPERIMENT exp/two-way): a call, an answer, messages, files and pictures both ways. The
 * rules are the core's (phonon-core link.rs): what to say, when, how fast. Here: the listening receiver is its
 * station ([RxModel]'s, one microphone), what it wants sent is played, and what it tells is shown.
 *
 * Threads: every core call runs on RxModel's decoder thread, between two pieces of sound ([ask], [turn]): the
 * station's clock is the sound fed, and the UI never waits for the core. State for the screen changes on the UI
 * thread only (RxModel.post, one queue: in the order it was told).
 */
object LinkModel {
    /** Both sides must have the same: phonon-core link::KIND_RADIO, KIND_AIR. */
    const val RADIO = 0
    const val AIR = 1
    const val NAME_MAX = 9
    private const val LINES_MAX = 200
    /** Seconds of our sound that a goodbye waits for. */
    private const val CUT_S = 3.0
    /** Pictures go as AV1 in strips with a preview: all of it shows blurred first, then sharp from the top. */
    private const val PICTURE_MODE = "av1-8p"
    /** About a burst at its longest, and the turn to a receipt and back: for [seconds]. */
    private const val BURST_S = 45.0
    private const val REPLY_S = 4.0
    /** The pause before a reply without a radio: nothing has to be switched. */
    private const val PAUSE_AIR_S = 0.5
    private const val PICTURE_QUALITY = 50
    /** Bytes of UTF-8 a caption can have (the core's picture::CAPTION_MAX). */
    const val CAPTION_MAX = 255
    /** The sizes a picture can go in, at most (CorePictures.sizePresets). */
    val PICTURE_SIZES = listOf("240p", "480p", "720p")

    var view by mutableStateOf(LinkView())
        internal set                                     // (a test shows a state of its own)
    val lines = mutableStateListOf<LinkLine>()
    /** What went wrong last ("": nothing); the next call or message clears it. */
    var error by mutableStateOf("")
        private set
    /** A picture or a file is being encoded: the next one waits. */
    var preparing by mutableStateOf(false)
        private set
    /** From the call or the answer until goodbye is said: the speaker is the link's. */
    val active: Boolean get() = view.state == "calling" || view.state == "linked" || view.state == "ending"
    val linked: Boolean get() = view.state == "linked"
    /** What our sound now on air goes with. */
    var onAir by mutableStateOf("")
        private set

    internal var sink: () -> PcmSink = { Player() }

    // ---- the user's taps (UI thread)

    /** Call [to] ("": anybody); starts listening first if it is off. */
    fun call(to: String) {
        error = TxModel.soundWarning() ?: ""
        val kind = if (SettingsStore.current.linkRadio) RADIO else AIR
        val f = { r: CoreReceiver -> show(r.linkCall(to.trim(), kind)) }
        if (!RxModel.listening) asked.clear()
        ask(f)
        if (!RxModel.listening) RxModel.listen { ok -> if (!ok) { asked.clear(); error = RxModel.noMicrophone() } }
    }

    fun answer() {
        error = TxModel.soundWarning() ?: ""
        AppNav.screen = Screen.Link
        ask { show(it.linkAnswer()) }
    }

    fun ignore() = ask { show(it.linkIgnore()) }

    /** Say goodbye, or stop calling. A burst that would sound for long yet is cut (what is left of it goes on at the
     *  next link); a frame is let out. */
    fun end() {
        if (linked) note(tr("The link is over"))
        ask {
            show(it.linkEnd())
            player?.takeIf { p -> sending && data && soundS - p.framesPlayed / SAMPLE_RATE.toDouble() > CUT_S }?.stop()
        }
    }

    fun sendText(text: String) {
        val t = text.trim()
        if (t.isEmpty()) return
        error = ""
        hand(add("text", t)) { it.linkText(t) }
    }

    fun pickPicture() = UiHooks.openFile("image/*") { b, name -> if (b != null) RxModel.post { attach(b, name ?: "") } }

    fun pickFile() = UiHooks.openFile("*/*") { b, name -> if (b != null) RxModel.post { sendFile(b, name ?: "file") } }

    /** The picture on the sheet; null: no sheet. */
    var draft by mutableStateOf<LinkDraft?>(null)
        private set

    /** A picture was chosen: its sheet (the caption, the size, how long it goes). */
    fun attach(bytes: ByteArray, name: String) {
        if (preparing) return
        draft = LinkDraft(bytes, name).also(::encode)
    }

    fun draftSize(size: String) {
        SettingsStore.update { it.copy(linkPicture = size) }
        draft?.let(::encode)
    }

    fun draftAway() { draft = null }

    /** One at a time, the last asked for; [draftTx] holds what the sheet shows, until the station has taken it. */
    private fun encode(d: LinkDraft) {
        d.length = 0
        d.error = ""
        val size = SettingsStore.current.linkPicture
        drafts.submit {
            var why = ""
            try {
                val box = CorePictures.sizePresets().sizes.firstOrNull { it.name == size }?.limit ?: listOf(854, 480)
                val c = Pictures.encodePicture(draftTx, d.bytes, PICTURE_MODE, 0, 0, box[0], box[1], PICTURE_QUALITY, false, "")
                val png = c.previewPng()
                val small = png.takeIf { it.isNotEmpty() }?.let { PlatformImages.decode(it) }?.let(::thumbnail)
                RxModel.post {
                    if (draft === d && size == SettingsStore.current.linkPicture) {
                        d.picture = small; d.png = png; d.size = c.sent ?: listOf(0, 0); d.length = c.bytes
                    }
                }
            } catch (e: OutOfMemoryError) {
                why = tr("not enough memory")
            } catch (e: Exception) {
                AppLog.error("link: picture", e)
                why = e.message ?: "$e"
            }
            if (why.isNotEmpty()) RxModel.post { d.error = why }
        }
    }

    /** The sheet's Send. */
    fun sendDraft(caption: String) {
        val d = draft?.takeIf { it.length > 0 && !preparing } ?: return
        draft = null
        error = ""
        preparing = true
        val words = caption.trim()
        val n = add("picture", words)
        change(n) { it.copy(picture = d.picture, size = d.size) }
        val name = d.name.substringBeforeLast('.').ifEmpty { "picture" }
        val dir = Talks.folder(view.partner)
        ask { r -> try { take(r, n) { it.linkContent(draftTx, name, words) } } finally { RxModel.post { preparing = false } } }
        keep(n) { Talks.save(dir, "$name.png", d.png) }
    }

    /** A caption's end is cut where the core would refuse it. */
    fun captionOf(typed: String): String {
        var s = typed
        while (s.toByteArray().size > CAPTION_MAX) s = s.dropLast(if (s.last().isLowSurrogate()) 2 else 1)
        return s
    }

    /** Seconds [bytes] take with the modem our data go with now, about: the receipts too. */
    fun seconds(bytes: Long): Double? = view.speed.takeIf { it > 0 }?.let { v -> (bytes / v).let { it + REPLY_S * ceil(it / BURST_S) } }

    /** Line [n]'s picture or file on the disk; what fails there is told, the line stays. */
    private fun keep(n: Long, save: () -> File) {
        val job = {
            runCatching { save() }.onSuccess { f -> RxModel.post { change(n) { it.copy(file = f.path) } } }
                .onFailure { AppLog.error("link: save", it); RxModel.post { error = trf("Not saved: %s", it.message ?: "$it") } }
            Unit
        }
        if (!Jobs.submit("link-save", job)) error = trf("Not saved: %s", tr("Busy, try again"))
    }

    fun sendFile(bytes: ByteArray, name: String) = prepare("file", name) { tx, _ ->
        tx.encodeFile(bytes, TxModel.airName(name, SettingsStore.current.sendFileNames), false, "room-qpsk")
    }

    /** Not wanted any more: one that has not begun is taken back. */
    fun drop(line: LinkLine) = ask { r ->
        val v = r.linkDrop(line.id)
        show(v)
        if (v.items.none { it.id == line.id }) RxModel.post { lines.removeAll { it.n == line.n && it.state != "delivered" } }
    }

    /** The name or the pause was changed: from now on, or when this link is over. */
    fun settingsChanged() { if (rx != null) ask { open(it) } }

    // ---- the decoder thread

    private val asked = ConcurrentLinkedQueue<(CoreReceiver) -> Unit>()
    @Volatile private var rx: CoreReceiver? = null
    /** Seconds of sound [rx] was given: its clock. */
    @Volatile private var fed = 0.0
    /** In a link: the folder for what comes from the partner; null: receptions are not the link's. */
    @Volatile internal var folder: File? = null
        private set
    @Volatile private var old = false                    // the settings changed during a link
    /** Something of ours is on its way to the speaker. */
    @Volatile var sending = false
        private set

    private fun ask(f: (CoreReceiver) -> Unit) { asked.add(f) }

    /** A listening's receiver is made: it is our station from now on (with a name; without one nobody can call). */
    internal fun begun(r: CoreReceiver) {
        rx = r
        fed = 0.0
        LinkLog.next()
        tried { open(r) }
    }

    /** After each piece of sound given to [r], [seconds] in all. */
    internal fun turn(r: CoreReceiver, seconds: Double) {
        fed = seconds
        while (true) { val f = asked.poll() ?: break; tried { f(r) } }
    }

    /** The listening is over, and the link with it. */
    internal fun over() {
        rx = null
        asked.clear()
        // (the next listening's station is a new one: not in that link, nothing put off for it)
        busy = false
        folder = null
        old = false
        player?.stop()
        RxModel.post {
            if (view.state != "idle") note(tr("Listening stopped: the link is over"))
            view = LinkView()
            preparing = false
            coming(view)
            for (i in lines.indices) if (lines[i].state in OPEN) lines[i] = lines[i].copy(state = "failed", why = tr("not sent"))
            Notices.changed()
        }
    }

    private fun tried(f: () -> Unit) = try { f() } catch (e: Exception) {
        AppLog.error("link", e)
        LinkLog.line(fed, "ERROR ${e.message}")
        RxModel.post { error = e.message ?: "$e" }
    }

    private fun open(r: CoreReceiver) {
        val s = SettingsStore.current
        if (s.linkName.isBlank()) { r.linkClose(); show(LinkView()); return }
        // (during a link the core refuses other settings: again when it is over)
        old = busy
        if (old) return
        val vox = s.linkRadio && !s.linkHand
        show(r.linkOpen(s.linkName, if (s.linkRadio) s.linkPauseS.toDouble() else PAUSE_AIR_S,
            if (vox) maxOf(s.leadInMs, 500) / 1000.0 else 0.0, s.linkRadio && s.linkHand, s.linkRadio && s.fmEmphasisComp))
    }
    @Volatile private var busy = false                   // the station is not idle

    /** The core's word about the link, from RxModel.event. */
    internal fun event(r: CoreReceiver, e: RxEvent.OfLink) {
        when (e) {
            is RxEvent.LinkSend -> { RxModel.post { onAir = e.modem }; play(r, e.data) }
            is RxEvent.LinkState -> show(e.view)
            is RxEvent.LinkNews -> news(r, e)
            is RxEvent.LinkLog -> LinkLog.line(e.t, e.line)
            is RxEvent.Link -> {}
        }
    }

    private fun show(v: LinkView) {
        busy = v.state != "idle"
        folder = if (v.state == "linked" || v.state == "ending") folder ?: Talks.folder(v.partner) else null
        if (!busy && old) rx?.let { r -> old = false; ask { open(r) } }
        RxModel.post {
            view = v
            v.items.forEachIndexed { i, item ->
                val sends = i == 0 && v.state == "linked" && item.to.equals(v.partner, ignoreCase = true)
                changeOurs(item.id) { it.copy(state = if (sends) "sending" else "waiting", missing = item.missing, of = item.of, to = item.to, modem = item.modem) }
            }
            coming(v)
            Notices.changed()
        }
    }

    /** The partner's object on its way: its line stands from its header on, before any of it is here. One that an
     *  ended link broke off goes on in the same line. */
    private fun coming(v: LinkView) {
        val now = v.incoming
        for (i in lines.indices) if (lines[i].state == "coming" && lines[i].id != now?.id) lines[i] = lines[i].copy(state = "stopped")
        if (now == null) return
        var i = theirs(now.id)
        if (i < 0) {
            add("file", "", mine = false, state = "coming")
            i = lines.size - 1
        }
        // (an M-FSK block does not say what it is a part of until the fourth: what was known stays)
        lines[i] = lines[i].let { it.copy(id = now.id, state = "coming", missing = now.missing, of = now.of, modem = now.modem,
            kind = now.kind.ifEmpty { it.kind }, size = if (now.kind.isEmpty()) it.size else now.size) }
    }

    /** Where the line of the partner's object [id] is that is not here whole; -1: none. */
    private fun theirs(id: Int) = lines.indexOfLast { !it.mine && it.id == id && (it.state == "coming" || it.state == "stopped") }

    /** RxModel has drawn what there is of a picture (UI thread). */
    internal fun drawn(p: ImageBitmap, caption: String) {
        val i = lines.indexOfLast { it.state == "coming" && it.kind == "picture" }
        if (i >= 0) lines[i] = lines[i].copy(picture = p, text = caption.ifEmpty { lines[i].text })
    }

    private fun news(r: CoreReceiver, e: RxEvent.LinkNews) {
        AppLog.event("link: ${e.what}")                  // (no name: it may be personal)
        if (e.what == "received") return received(r, e)
        RxModel.post {
            when (e.what) {
                "ringing" -> Notices.received(Notices.Got("Call", e.name, true, null))
                "linked" -> note(trf("Linked with %s", e.name.ifEmpty { "?" }))
                "no_answer" -> note(if (e.name.isEmpty()) tr("Nobody answered") else trf("%s does not answer", e.name))
                "delivered" -> changeOurs(e.id) { it.copy(state = "delivered", missing = 0, modem = e.modem) }
                "lost" -> note(trf("%s is not heard any more. What did not arrive goes on at the next link with them.", e.name))
                "ended" -> note(tr("The link is over"))
            }
        }
    }

    /** The partner's object is whole. A file is opened and saved already (RxModel, into [folder]). */
    private fun received(r: CoreReceiver, e: RxEvent.LinkNews) {
        // (a short text came in frames: RxModel knows nothing of it)
        if (e.text.isNotEmpty()) return RxModel.post {
            here(e, "text", e.text)
            Notices.received(Notices.Got("Message", e.name, true, null))
        }
        val dir = folder ?: Talks.folder(e.name)
        val info = runCatching { r.fileInfo(dir.path, "") }.getOrNull()?.takeIf { !it.isEmpty() }
        // (here, before a next picture can come into the receiver)
        val picture = if (info == null) runCatching { r.savePicture() }.onFailure { AppLog.error("link: picture", it) }.getOrNull() else null
        val words = if (info == null) runCatching { r.pictureCaption() }.getOrDefault("") else ""
        RxModel.post {
            when {
                info?.text == true -> here(e, "text", info.message ?: "")
                info != null -> {
                    val f = info.saved?.takeIf { it.isNotEmpty() }?.let(::File)
                    val n = here(e, "file", f?.name ?: info.name ?: tr("File"))
                    change(n) { it.copy(file = f?.path ?: "") }
                    info.saveError?.let { error = trf("Not saved: %s", it) }
                }
                else -> {
                    val n = here(e, "picture", words)
                    if (picture != null) keep(n) { Talks.save(dir, stamp() + "." + picture.second, picture.first) }
                    Jobs.submit("link-picture") {
                        val p = runCatching { r.picturePixels()?.let(::thumbnail) }.getOrNull()
                        RxModel.post { change(n) { it.copy(picture = p) } }
                    }
                }
            }
        }
    }

    /** The partner's object is whole: in the line it came in, or in a new one. */
    private fun here(e: RxEvent.LinkNews, kind: String, text: String): Long {
        val n = theirs(e.id).let { if (it >= 0) lines[it].n else add(kind, text, mine = false) }
        change(n) { it.copy(kind = kind, text = text, state = "", missing = 0, modem = e.modem) }
        return n
    }

    // ---- what is sent

    private val soundTx by lazy { CoreTransmitter() }
    private val contentTx by lazy { CoreTransmitter() }
    private val draftTx by lazy { CoreTransmitter() }
    private val drafts = LatestWorker("link-draft")
    @Volatile private var player: SignalPlayback? = null
    /** How long it is; infinite until it is open: an end asked for in that moment must cut it too. */
    @Volatile private var soundS = 0.0
    @Volatile private var data = false                   // a burst, not a frame

    /** What the station asked for. Whatever happens to it, the station is told when it is over: until then it hears
     *  nothing (it would hear itself). */
    private fun play(r: CoreReceiver, burst: Boolean) {
        val s = SettingsStore.current
        if (TxModel.playing || TxQueue.running) {
            RxModel.post { error = tr("The speaker is busy with another transmission") }
            show(r.linkSent(0.0))
            return
        }
        sending = true
        soundS = Double.POSITIVE_INFINITY
        data = burst
        val p = SignalPlayback(soundTx, sink(), TxModel.signalDir().apply { mkdirs() }) { speaker, level, _ -> r.linkTake(soundTx, speaker, level).frames.also { soundS = it / SAMPLE_RATE.toDouble() } }
        player = p
        p.start(TxModel.speaker, s.level.toDouble(), false, AudioDevices.outputs().firstOrNull { it.label == s.outputDevice },
            onEnd = {
                // (where in the sound heard our own ends: the receiver may not have come to it yet)
                val end = RxModel.recordedS
                LinkLog.line(fed, String.format(java.util.Locale.US, "the speaker is quiet at %.2f, %.1f s of %.1f s played", end, p.framesPlayed / SAMPLE_RATE.toDouble(), soundS))
                ask { q -> if (q === r) show(q.linkSent(end - fed)) }
                sending = false
            },
            onError = { why -> AppLog.error("link: sound", why); LinkLog.line(fed, "ERROR sound: $why"); RxModel.post { error = trf("Error: %s", why) } })
    }

    private fun prepare(kind: String, name: String, encode: (CoreTransmitter, Long) -> Unit) {
        if (preparing) return
        preparing = true
        error = ""
        val n = add(kind, name, state = "preparing")
        val job = {
            try {
                encode(contentTx, n)
                // (contentTx keeps the content until the station has taken it: the next one waits for that)
                ask { r -> try { take(r, n) { it.linkContent(contentTx, name) } } finally { RxModel.post { preparing = false } } }
            } catch (e: OutOfMemoryError) {
                failed(n, tr("not enough memory"))
            } catch (e: Exception) {
                AppLog.error("link: prepare", e)
                failed(n, e.message ?: "$e")
            }
        }
        if (!Jobs.submit("link-prepare", job)) failed(n, tr("Busy, try again"))
    }

    private fun failed(n: Long, why: String) = RxModel.post {
        change(n) { it.copy(state = "failed", why = why) }
        preparing = false
    }

    /** Line [n] to the station, on the decoder thread. */
    private fun hand(n: Long, f: (CoreReceiver) -> LinkView) = ask { take(it, n, f) }

    private fun take(r: CoreReceiver, n: Long, f: (CoreReceiver) -> LinkView) {
        try {
            val v = f(r)
            val id = v.items.last().id                   // (the newest is the last)
            RxModel.post { change(n) { it.copy(id = id, state = "waiting") } }
            show(v)
        } catch (e: Exception) {
            RxModel.post { change(n) { it.copy(state = "failed", why = e.message ?: "$e") } }
        }
    }

    // ---- the lines (UI thread)

    private val OPEN = setOf("preparing", "waiting", "sending")
    private var count = 0L

    private fun add(kind: String, text: String, mine: Boolean = true, state: String = if (mine) "waiting" else ""): Long {
        lines.add(LinkLine(++count, kind, mine, text, SimpleDateFormat("HH:mm", Locale.US).format(Date()), state = state))
        if (lines.size > LINES_MAX) lines.removeAt(0)
        return count
    }

    /** A received picture has no name of its own. */
    private fun stamp() = SimpleDateFormat("yyyyMMdd_HHmmss", Locale.US).format(Date())

    private fun note(text: String) { add("note", text, mine = false) }

    private fun change(n: Long, f: (LinkLine) -> LinkLine) {
        val i = lines.indexOfFirst { it.n == n }
        if (i >= 0) lines[i] = f(lines[i])
    }

    /** Ours by the core's number, not delivered yet. */
    private fun changeOurs(id: Int, f: (LinkLine) -> LinkLine) {
        val i = lines.indexOfFirst { it.id == id && it.mine && it.state in OPEN }
        if (i >= 0) lines[i] = f(lines[i])
    }

    /** At most 480 px: a line's picture. */
    private fun thumbnail(p: org.phonon.app.Pixels): ImageBitmap {
        val k = 480.0 / maxOf(p.width, p.height)
        return PlatformImages.imageBitmap(if (k >= 1) p else Pictures.scale(p, maxOf(1, (p.width * k).toInt()), maxOf(1, (p.height * k).toInt())))
    }
}
