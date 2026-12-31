package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import org.phonon.app.AppLog
import org.phonon.app.AudioDevices
import org.phonon.app.CoreLink
import org.phonon.app.CorePictures
import org.phonon.app.CoreReceiver
import org.phonon.app.CoreTransmitter
import org.phonon.app.Jobs
import org.phonon.app.LatestWorker
import org.phonon.app.LinkView
import org.phonon.app.LinkWords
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
    /** "text", "picture", "file"; "note", "beacon" (what happened: [note]); not shown, on their way to the partner: "edit" ([text] instead of our message [mark]),
     *  "delete" (that message away), "clear" (all of them); "signal": how the partner says it hears us */
    val kind: String,
    val mine: Boolean,
    val text: String,
    /** when, ms */
    val at: Long,
    /** the core's number of ours; -1: not handed to it (yet, or its station is gone) */
    val id: Int = -1,
    /** ours: "waiting", "sending", "delivered", "failed" (then [why]); the partner's: "coming", "stopped" (the
     *  link ended before it was whole), "soon" (the partner says that it comes after the messages below it), "" (here) */
    val state: String = "",
    val why: String = "",
    /** the packets still lacking, of all (ours: at the partner's); 0 of 0: not known */
    val missing: Int = 0,
    val of: Int = 0,
    val picture: ImageBitmap? = null,
    /** a picture, a file: where it is; "": nowhere */
    val file: String = "",
    /** it goes, or came, with that ("": not begun) */
    val modem: String = "",
    /** a coming picture's size: its place is there before it is */
    val size: List<Int> = listOf(0, 0),
    /** ours, not delivered yet: the file it is made from, and how a picture is encoded */
    val source: String = "",
    val form: PicForm = PicForm(),
    /** ours: the number the partner knows it by, once it was handed to the core ([id] is only until it is delivered) */
    val air: Int = -1,
    /** the line this one answers ([n]); 0: none */
    val re: Long = 0,
    val edited: Boolean = false,
    val mark: Int = -1,
    /** [mark] is a message of ours, not the partner's */
    val own: Boolean = true,
    /** ours, on its way: what the partner has of it, and the burst that sounds (LinkItem) */
    val cells: String = "",
    val first: Int = 0,
    val packets: Int = 0,
    /** ours, on its way: its packets sent so far (the first time: what is sent for lost ones is numbered after all of them) */
    val upTo: Int = 0,
    /** how it came, for each part of it: '1' at once, '2' lost on the way and made up for later; "": not known */
    val map: String = "",
) {
    /** The partner has told what it has ([cells]): what was sent and is not there is lost. */
    internal fun told(cells: String, of: Int): LinkLine {
        val upTo = maxOf(upTo, first + packets)
        if (cells.isEmpty() || of != this.of && this.of > 0) return copy(upTo = upTo, map = "")
        val n = cells.length
        return copy(upTo = upTo, map = String(CharArray(n) { c -> if (map.getOrNull(c) == '2' || cells[c] == '0' && (c + 1) * of / n <= upTo) '2' else '1' }))
    }

    /** The app's own words, nobody's message. */
    val note: Boolean get() = kind == "note" || kind == "beacon"
    val hidden: Boolean get() = kind == "edit" || kind == "delete" || kind == "clear"
    /** the number both sides know it by; -1: none yet */
    val key: Int get() = if (mine) air else id
    val time: String get() = clock(at)

    companion object {
        private val hm = SimpleDateFormat("HH:mm", Locale.US)
        fun clock(at: Long): String = synchronized(hm) { hm.format(Date(at)) }
    }
}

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
    /** how [png] was encoded */
    internal var form = PicForm()
    /** it looks like a document: so many times shorter as 1-bit; null: it does not, or it is 1-bit already */
    var asDocument by mutableStateOf<Double?>(null)
        internal set
    /** the sizes this device has no memory for, each with its reason (TxModel.sizeDisabled) */
    val tooLarge: Map<String, String> by lazy {
        val (w, h) = Pictures.editedBounds(bytes, org.phonon.app.PicEdit()) ?: return@lazy emptyMap()
        val budget = Pictures.pixelBudget()
        CorePictures.sizePresets().sizes.filter { Pictures.sentPixels(w, h, it.limit[0], it.limit[1]) > budget }
            .associate { it.name to trf("too large for this device's memory (up to %d Mpx)", budget / 1_000_000) }
    }

    private var tx: CoreTransmitter? = CoreTransmitter()
    /** [f] with what holds the encoded picture; null: it is gone. One at a time. */
    internal fun <T> use(f: (CoreTransmitter) -> T): T? = synchronized(this) { tx?.let(f) }
    /** Its memory in the core is let go (it waits for an encoding: not on the UI thread). */
    internal fun close() = synchronized(this) { tx?.close(); tx = null }
}

/**
 * The two-way link (EXPERIMENT exp/two-way): a call, an answer, messages, files and pictures both ways. The
 * rules are the core's (phonon-core link.rs): what to say, when, how fast. Here: the listening receiver is its
 * station ([RxModel]'s, one microphone), what it wants sent is played, and what it tells is shown.
 *
 * What is said is kept in a talk for each partner ([Talks]). What our user sends is a line of it first, linked or not;
 * linked with that partner, the lines that wait go to the station in their order, one by one ([next]).
 *
 * Threads: every core call runs on RxModel's decoder thread, between two pieces of sound ([ask], [turn]): the
 * station's clock is the sound fed, and the UI never waits for the core. State for the screen changes on the UI
 * thread only (RxModel.post, one queue: in the order it was told).
 */
object LinkModel {
    /** Both sides must have the same: phonon-core link::KIND_RADIO, KIND_AIR, KIND_ULTRA. */
    const val RADIO = 0
    const val AIR = 1
    const val ULTRA = 2
    const val NAME_MAX = 9
    /** Minutes after which a silent link closes, by the core's code for them (link::CLOSES_S); 0: never, by radio an hour. */
    val CLOSES = listOf(5, 15, 30, 60, 0)
    /** Parts of a packet map at most (phonon-core link.rs map_cells). */
    const val MAP_CELLS = 104
    /** Seconds of our sound that a goodbye waits for. */
    private const val CUT_S = 3.0
    /** Pictures go as AV1 in strips with a preview: all of it shows blurred first, then sharp from the top. */
    private const val PICTURE_MODE = "av1-8p"
    /** Documents, schematics: only black and white (codec 4), a few times shorter, no preview. */
    private const val PICTURE_DOCUMENT = "bw-8"
    /** About a burst at its longest, and the turn to a receipt and back: for [seconds]. */
    private const val BURST_S = 45.0
    private const val REPLY_S = 4.0
    /** The pause before a reply without a radio: nothing has to be switched. */
    private const val PAUSE_AIR_S = 0.2
    /** Bytes of UTF-8 a caption can have (the core's picture::CAPTION_MAX, less link::MARK_LETTERS). */
    const val CAPTION_MAX = 251
    /** The sizes a picture can go in, at most, as Transmit offers them (2K, 4K and 8K when Settings ask for them): name, label. */
    fun pictureSizes(): List<Pair<String, String>> = CorePictures.sizePresets().sizes
        .filter { SettingsStore.current.bigSizes || it.name == SettingsStore.current.linkForm.size || it.limit[0] !in 2560..7680 }.map { it.name to it.label }

    var view by mutableStateOf(LinkView())
        internal set                                     // (a test shows a state of its own)
    /** The talk on the screen; null: the list of them. */
    var open by mutableStateOf<Talk?>(null)
        private set
    /** The talk with the partner of the link that is on, or was the last. */
    @Volatile internal var talk: Talk? = null
        private set
    /** What went wrong last ("": nothing); the next call or message clears it. */
    var error by mutableStateOf("")
        private set
    /** What became of a call to somebody without a talk ("": nothing). */
    var said by mutableStateOf("")
        private set
    /** From the call or the answer until goodbye is said: the speaker is the link's. */
    val active: Boolean get() = view.state in ACTIVE
    private val ACTIVE = setOf("calling", "answering", "linked", "ending")
    /** Whose device has said that our call rings there: of a call to anybody the view has no name. */
    var rang by mutableStateOf("")
        private set
    val linked: Boolean get() = view.state == "linked"
    /** What our sound now on air goes with. */
    var onAir by mutableStateOf("")
        private set

    internal var sink: () -> PcmSink = { Player() }

    // ---- the user's taps (UI thread)

    fun open(t: Talk?) { open = t }

    /** Call [to] ("": anybody), by radio or through the air; starts listening first if it is off. */
    fun call(to: String, kind: Int = SettingsStore.current.linkWay) {
        if (RxModel.held(calls = true)) return RxModel.take(calls = true) { call(to, kind) }
        error = TxModel.soundWarning() ?: ""
        said = ""
        if (kind != SettingsStore.current.linkWay) { SettingsStore.update { it.copy(linkWay = kind) }; settingsChanged() }
        val f = { r: CoreReceiver -> show(r.linkCall(to.trim(), kind)) }
        if (!RxModel.listening) asked.clear()
        ask(f)
        if (!RxModel.listening) RxModel.listen(calls = true) { ok -> if (!ok) { asked.clear(); error = RxModel.noMicrophone() } }
    }

    /** The station has called and is silent: once more ([LinkView.again]). */
    fun callAgain() = ask { show(it.linkCallAgain()) }

    fun answer() {
        error = TxModel.soundWarning() ?: ""
        said = ""
        AppNav.screen = Screen.Link
        ask { show(it.linkAnswer()) }
    }

    fun ignore() = ask { show(it.linkIgnore()) }

    /** Say goodbye, or stop calling. A burst that would sound for long yet is cut (what is left of it goes on at the
     *  next link); a frame is let out. Before there is a link all of it is cut: nobody needs it, and the screen is free at once
     *  (run 64: a call given up sounded on for 6 s). */
    fun end() {
        if (linked) { note(tr("You ended the link")); saidLinked = false }
        ask {
            val before = state
            val v = it.linkEnd()
            show(v)
            val noLink = before != "idle" && v.state == "idle"
            player?.takeIf { p -> sending && (noLink || data && soundS - p.framesPlayed / SAMPLE_RATE.toDouble() > CUT_S) }?.stop()
        }
    }

    /** A picture or a file that came, to where the user chooses. */
    fun saveAs(l: LinkLine) {
        val f = File(l.file)
        if (!Jobs.submit("link-save-as") {
            val bytes = runCatching { f.readBytes() }.onFailure { AppLog.error("link: save as", it) }
            RxModel.post {
                val b = bytes.getOrNull() ?: return@post notKept(bytes.exceptionOrNull()?.message ?: "?")
                val mime = java.net.URLConnection.guessContentTypeFromName(f.name) ?: "application/octet-stream"
                // (the system's window has said that it is saved, or was closed: only a failure is news)
                UiHooks.saveFile(f.name, mime, b) { said -> if (said.startsWith("Not saved: ")) RxModel.post { notKept(said.removePrefix("Not saved: ")) } }
            }
        }) error = tr("Busy, try again")
    }

    /** Ours to the open talk: at once if it is linked, else when it will be. */
    fun sendText(text: String) {
        val t = open ?: return
        if (text.isBlank()) return
        error = ""
        val old = t.edits ?: return Command.of(text.trim())?.let { run(it, t) } ?: sendWords(text.trim())
        edit(t, old, text.trim())
        t.edits = null
        next()
    }

    /** What can be typed after a "/" instead of a message. */
    enum class Command(val word: String, val what: String) {
        Ping("/ping", "Is the partner there: 3-4 seconds"),
        Signal("/signal", "How the partner hears you: its answer comes by itself"),
        Test("/test", "Try the modems both ways, sturdy to fast: 1-2 minutes"),
        Clear("/clear", "Clear the chat"),
        Help("/help", "What the commands do");
        companion object {
            fun of(typed: String) = entries.firstOrNull { it.word == typed.lowercase() }
            /** Those that [typed] can become; none: it is a message. */
            fun like(typed: String) = if (typed.startsWith("/")) entries.filter { it.word.startsWith(typed.trim().lowercase()) } else emptyList()
        }
    }

    /** The question before the whole chat is cleared is on the screen. */
    var clearing by mutableStateOf<Talk?>(null)

    private fun run(c: Command, t: Talk) = when (c) {
        Command.Ping -> if (!linked || talk !== t) error = tr("A ping needs a link") else ask { r -> show(r.linkPing()) }
        Command.Signal -> sendWords(c.word)
        Command.Test -> if (!linked || talk !== t) error = tr("A test needs a link") else {
            add(t, "note", tr("Test of the channel: 1-2 minutes"), LinkLine(0, "", false, "", 0))
            ask { r -> show(r.linkTest()) }
        }
        Command.Clear -> clearing = t
        Command.Help -> { add(t, "note", Command.entries.joinToString("\n") { it.word + ": " + tr(it.what) }, LinkLine(0, "", false, "", 0)); Unit }
    }

    private fun sendWords(words: String) {
        val t = open ?: return
        error = ""
        add(t, "text", words, LinkLine(0, "", true, "", 0, re = answered(t)))
        next()
    }

    /** The message that this one answers; the next one answers nothing. */
    private fun answered(t: Talk): Long = (t.answers?.n ?: 0).also { t.answers = null }

    fun answerTo(line: LinkLine) { open?.let { it.edits = null; it.answers = line } }

    /** Its words into the field, to be changed there. */
    fun change(line: LinkLine) { open?.let { it.answers = null; it.edits = line; it.typed = line.text } }

    /** Neither an answer nor a change any more. */
    fun justWrite() { open?.let { if (it.edits != null) it.typed = ""; it.answers = null; it.edits = null } }

    /** Ours that did not go yet, or that the partner has and knows by its number: a text of ours half-way is neither. */
    fun canChange(l: LinkLine): Boolean = l.mine && l.kind == "text" && Place.of(l.text) == null && !leaving(l) && (notBegun(l) || atPartner(l))

    private fun notBegun(l: LinkLine) = l.mine && l.id < 0 && (l.state == "waiting" || l.state == "failed") && handing != l.n
    private fun atPartner(l: LinkLine) = l.mine && l.state == "delivered" && open?.named(l.key, true)?.n == l.n

    private fun edit(t: Talk, old: LinkLine, words: String) {
        val l = t.lines.firstOrNull { it.n == old.n } ?: return
        when {
            words == l.text -> {}
            // (other words are another message: the partner may have the first ones)
            notBegun(l) -> change(t, l.n) { it.copy(text = words, state = "waiting", why = "", air = -1) }
            atPartner(l) -> {
                change(t, l.n) { it.copy(text = words, edited = true) }
                tell(t, "edit", l, words)
            }
            else -> error = tr("The message is on its way: it can be changed when it is delivered")
        }
    }

    /** To the partner, when its turn comes: our message [l] is changed or away. Only the last word on it counts. */
    private fun tell(t: Talk, what: String, l: LinkLine, words: String) {
        t.lines.filter { it.hidden && it.mark == l.key && it.own == l.mine && it.id < 0 && handing != it.n }.forEach { Talks.remove(t, it) }
        add(t, what, words, LinkLine(0, "", true, "", 0, mark = l.key, own = l.mine))
    }

    /** Can the partner take it away too: it has it, and knows it by its number. */
    fun canDeleteThere(l: LinkLine) = !l.note && !l.hidden && l.kind != "signal" && l.key >= 0 && l.state == (if (l.mine) "delivered" else "") && open?.named(l.key, l.mine)?.n == l.n

    /** [l] is to go at the partner's too, and the partner has not answered for that yet (the author, 2026-12-30: it stays till then, and says so). */
    fun leaving(l: LinkLine) = !l.hidden && l.key >= 0 && open?.lines?.any {
        it.kind == "delete" && it.mark == l.key && it.own == l.mine || it.kind == "clear" && it.n > l.n } == true

    /** The words of [l], which the partner has, were changed here, and it has not answered for the change yet (the author, 2026-12-30: one tick till then). */
    fun changing(l: LinkLine) = l.mine && l.key >= 0 && open?.lines?.any { it.kind == "edit" && it.mark == l.key && it.own } == true

    /** The partner has done what our hidden line [h] asked for: now here too. */
    private fun doneThere(t: Talk, h: LinkLine) {
        val gone = when (h.kind) {
            "delete" -> listOfNotNull(t.named(h.mark, h.own))
            "clear" -> t.lines.filter { it.n < h.n && !(it.mine && it.state in OPEN) }
            else -> return
        }
        if (gone.any { it.n == t.answers?.n }) t.answers = null
        if (gone.any { it.n == t.edits?.n }) { t.edits = null; t.typed = "" }
        Talks.erase(t, gone, all = h.kind == "clear")
    }

    /** Lines [ns] away, ours and the partner's; [both]: there too, when a link lets us tell it (the author, 2026-12-30: as in Telegram, either of the
     *  two may): there first, [leaving] here till then. What is on its way is stopped. */
    fun delete(ns: Set<Long>, both: Boolean) {
        val t = open ?: return
        val all = t.lines.filter { it.n in ns }
        if (t.answers?.n in ns) t.answers = null
        if (t.edits?.n in ns) justWrite()
        val (goes, stays) = all.partition { it.mine && it.state in OPEN }
        val there = if (both) stays.filter(::canDeleteThere) else emptyList()
        goes.forEach(::drop)
        Talks.erase(t, stays - there.toSet())
        t.chosen = emptySet()
        there.forEach { tell(t, "delete", it, "") }
        if (there.isNotEmpty()) next()
    }

    /** The whole chat empty, with its pictures and files; [both]: at the partner's too, there first. The talk itself stays. */
    fun clear(t: Talk, both: Boolean) {
        clearing = null
        t.answers = null
        t.edits = null
        val open = t.lines.filter { it.mine && it.state in OPEN }
        // (the station has them: it is told one by one; the rest at once)
        open.filter { !it.hidden }.forEach { drop(it, t) }
        // (what we wanted to say of single ones needs no saying)
        if (both) {
            t.lines.filter { it.hidden && it.id < 0 && handing != it.n }.forEach { Talks.remove(t, it) }
            add(t, "clear", "")
            next()
        } else Talks.erase(t, t.lines.filter { it.id < 0 || it.state !in OPEN || !it.mine }, all = true)
    }

    /** The partner did not answer for it: once more, under the same number: what it has of it goes no second time. */
    fun again(line: LinkLine) {
        val t = open ?: return
        change(t, line.n) { it.copy(state = "waiting", why = "") }
        next()
    }

    fun pickPicture() = pick("image/*") { b, name -> attach(b, name ?: "") }

    fun pickFile() = pick("*/*") { b, name -> sendFile(b, name ?: "file") }

    private fun pick(mime: String, then: (ByteArray, String?) -> Unit) = UiHooks.openFile(mime) { b, name -> RxModel.post {
        // (a name without its bytes: it was chosen and cannot be read; neither: cancelled)
        if (b != null) then(b, name) else if (name != null) error = trf("Cannot read %s", name)
    } }

    /** The picture on the sheet; null: no sheet. */
    var draft by mutableStateOf<LinkDraft?>(null)
        private set

    /** A picture was chosen: its sheet (the caption, the size, how long it goes). */
    fun attach(bytes: ByteArray, name: String) {
        draftAway()
        draft = LinkDraft(bytes, name).also(::encode)
    }

    /** Its size, codec, quality ... changed: kept for the next one too. */
    fun draftForm(change: (PicForm) -> PicForm) {
        val new = change(SettingsStore.current.linkForm)
        if (new == SettingsStore.current.linkForm) return       // (a slider tells the same step many times)
        SettingsStore.update { it.copy(linkForm = new) }
        draft?.let(::encode)
    }

    // ---- our place, on a tap only: the partner and everybody who listens gets it

    /** Where we are, on its sheet; null: not asked. */
    var here by mutableStateOf<Place?>(null)
        private set
    /** The sheet is open: with no [here] yet the device looks for it, or [placeWhy] says why not. */
    var placing by mutableStateOf(false)
        private set
    var placeWhy by mutableStateOf("")
        private set

    fun askPlace() {
        val ask = UiHooks.place ?: return
        placing = true
        placeWhy = ""
        here = null                                      // (an old one is not where we are now)
        ask { p, why -> RxModel.post { if (placing) { here = p; placeWhy = if (p == null) why.ifEmpty { tr("The place is not known") } else "" } } }
    }

    fun placeAway() { placing = false }

    fun sendPlace() {
        val p = here ?: return
        placing = false
        sendWords(p.words)
    }

    fun draftAway() {
        draft?.let(::letGo)
        draft = null
    }

    private fun letGo(d: LinkDraft) { kotlin.concurrent.thread(name = "link-draft-end", isDaemon = true) { d.close() } }

    /** One at a time, the last asked for (a slider asks at every step: those passed already are left out). */
    private fun encode(d: LinkDraft) {
        d.length = 0
        d.error = ""
        val form = SettingsStore.current.linkForm
        drafts.submit {
            if (form != SettingsStore.current.linkForm) return@submit
            var why = ""
            try {
                val c = d.use { picture(it, d.bytes, form) } ?: return@submit
                val png = c.previewPng()
                val small = png.takeIf { it.isNotEmpty() }?.let { PlatformImages.decode(it) }?.let(::thumbnail)
                RxModel.post {
                    if (draft === d && form == SettingsStore.current.linkForm) {
                        d.asDocument = if (form.bw) null else c.bilevelBytes?.takeIf { it > 0 }?.let { c.bytes.toDouble() / it }
                        d.picture = small; d.png = png; d.form = form; d.size = c.sent ?: listOf(0, 0); d.length = c.bytes
                    }
                }
            } catch (e: OutOfMemoryError) {
                why = tr("not enough memory")
            } catch (e: Exception) {
                AppLog.error("link: picture", e)
                why = e.message ?: "$e"
            }
            if (why.isNotEmpty()) RxModel.post { if (form == SettingsStore.current.linkForm) d.error = why }
        }
    }

    private fun picture(tx: CoreTransmitter, bytes: ByteArray, f: PicForm): org.phonon.app.ContentSet {
        val box = CorePictures.sizePresets().sizes.firstOrNull { it.name == f.size }?.limit ?: listOf(854, 480)
        return Pictures.encodePicture(tx, bytes, if (f.bw) PICTURE_DOCUMENT else PICTURE_MODE, 0, 0, box[0], box[1], f.quality, f.grey, "", dark = f.dark, clean = f.clean)
    }

    /** The sheet's Send. */
    fun sendDraft(caption: String) {
        val t = open ?: return
        val d = draft?.takeIf { it.length > 0 } ?: return
        draft = null
        error = ""
        val n = add(t, "picture", caption.trim(), LinkLine(0, "", true, "", 0, picture = d.picture, size = d.size, form = d.form, re = answered(t)))
        ready?.let { letGo(it.second) }                  // (an earlier one goes from its file)
        ready = n to d
        val name = d.name.substringBeforeLast('.').ifEmpty { "picture" }
        val ext = d.name.substringAfterLast('.', "").ifEmpty { "img" }
        keep(t, n) { Talks.save(t.dir, "$name.png", d.png) to Talks.save(t.dir, "$name.source.$ext", d.bytes) }
        next()
    }

    /** A caption's end is cut where the core would refuse it. */
    fun captionOf(typed: String): String {
        var s = typed
        while (s.toByteArray().size > CAPTION_MAX) s = s.dropLast(if (s.last().isLowSurrogate()) 2 else 1)
        return s
    }

    /** Seconds [bytes] take with the modem our data go with now, about: the receipts too. */
    fun seconds(bytes: Long): Double? = view.speed.takeIf { it > 0 }?.let { v -> (bytes / v).let { it + REPLY_S * ceil(it / BURST_S) } }

    /** Line [n]'s files on the disk: what a tap opens, and what it is made from again ([LinkLine.source]; null: nothing). */
    private fun keep(t: Talk, n: Long, save: () -> Pair<File, File?>) {
        val job = {
            runCatching(save).onSuccess { (f, source) ->
                RxModel.post {
                    // (delivered before it was written: the source is needed no more)
                    var spare = source?.path?.takeIf { it != f.path }
                    change(t, n) { if (it.mine && it.state != "delivered") { spare = null; it.copy(file = f.path, source = source?.path ?: "") } else it.copy(file = f.path) }
                    spare?.let { File(it).delete() }
                    next()
                }
            }.onFailure { e ->
                AppLog.error("link: save", e)
                RxModel.post { notSaved(t, n, e.message ?: "$e") }
            }
            Unit
        }
        if (!Jobs.submit("link-save", job)) notSaved(t, n, tr("Busy, try again"))
    }

    /** (a picture still encoded can go without its file; anything else of ours has nothing to go from) */
    private fun notSaved(t: Talk, n: Long, why: String) {
        error = trf("Not saved: %s", why)
        if (ready?.first != n) change(t, n) { if (it.mine && it.id < 0) it.copy(state = "failed", why = error) else it }
    }

    fun sendFile(bytes: ByteArray, name: String) {
        val t = open ?: return
        error = ""
        val n = add(t, "file", name)
        keep(t, n) { Talks.save(t.dir, name, bytes).let { it to it } }
    }

    /** Not wanted any more: one that has not begun is taken back, one on its way is stopped (its burst is cut, and the partner
     *  is told that the rest will not come). */
    fun drop(line: LinkLine) { open?.let { drop(line, it) } }

    private fun drop(line: LinkLine, t: Talk) {
        // (its place is kept at the partner's, and nothing of it has gone)
        val told = placed.remove(line.n) && line.modem.isEmpty()
        if (line.id < 0) {
            if (handing == line.n) return
            ready?.takeIf { it.first == line.n }?.let { letGo(it.second); ready = null }
            Talks.remove(t, line)
            return
        }
        ask { r ->
            val v = r.linkDrop(line.id)
            if (sending && burstOf == line.id) player?.stop()
            show(v)
            if (v.items.none { it.id == line.id }) RxModel.post {
                t.lines.firstOrNull { it.n == line.n && it.state != "delivered" }?.let { Talks.remove(t, it) }
                if (told && t === talk) { tell(t, "delete", line, ""); next() }
            }
        }
    }

    /** The whole talk, with its pictures and files; not the one that is linked. */
    fun remove(t: Talk) {
        if (active && t === talk) return
        val ids = t.lines.filter { it.mine && it.id >= 0 && it.state in OPEN }.map { it.id }
        if (ids.isNotEmpty() && rx != null) ask { r -> ids.forEach { r.linkDrop(it) }; show(r.linkView()) }
        if (open === t) open = null
        if (talk === t) talk = null
        Talks.remove(t)
    }

    /** The name or the pause was changed: from now on, or when this link is over. */
    fun settingsChanged() { if (rx != null) ask { open(it) } }

    // ---- the decoder thread

    private val asked = ConcurrentLinkedQueue<(CoreReceiver) -> Unit>()
    @Volatile private var rx: CoreReceiver? = null
    /** Seconds of sound [rx] was given: its clock. */
    @Volatile private var fed = 0.0
    /** "linked", as the core said last. */
    @Volatile private var up = false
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
        behind = 0.0
        stopAt = Double.POSITIVE_INFINITY
        ending = false
        LinkLog.next()
        tried { open(r) }
    }

    /** How far behind the receiver was told to be. */
    private var behind = 0.0

    /** Before each piece of sound: [waits] seconds more of it are recorded already. The station does not speak over what it has not
     *  heard yet (run 64: a PC 15 s behind). */
    internal fun behind(r: CoreReceiver, waits: Double) {
        val s = if (waits < 0.3) 0.0 else waits
        if (s != behind) { behind = s; r.linkBehind(s) }
    }

    /** What a piece of [piece] seconds cost when the receiver is more than a second behind: which part of our work held it. */
    internal fun slow(waits: Double, piece: Double, feed: Double, link: Double, status: Double) =
        LinkLog.line(fed, String.format(java.util.Locale.US, "BEHIND by %.1f s: a piece of %.2f s took the receiver %.2f s, the link %.2f, the status %.2f", waits, piece, feed, link, status))

    /** After each piece of sound given to [r], [seconds] in all. */
    internal fun turn(r: CoreReceiver, seconds: Double) {
        fed = seconds
        if ((seconds >= stopAt || RxModel.leaves) && !busy && !sending && asked.isEmpty()) {
            stopAt = Double.POSITIVE_INFINITY
            RxModel.post { if (!active && RxModel.listening) RxModel.stop() }
        }
        while (true) { val f = asked.poll() ?: break; tried { f(r) } }
    }

    /** The listening is over, and the link with it. */
    internal fun over() {
        rx = null
        RxModel.waterfall.linkBand = null
        asked.clear()
        // (the next listening's station is a new one: not in that link, nothing put off for it)
        busy = false
        state = "idle"
        folder = null
        up = false
        old = false
        player?.stop()
        RxModel.post {
            if (view.state == "linked" || view.state == "ending") note(tr("Listening stopped: the link is over"))
            view = LinkView()
            handing = 0
            coming(view)
            // (the next station does not know them: they go to it from the start; the partner keeps what it has of them)
            for (t in Talks.all) for (i in t.lines.indices) t.lines[i].let { if (it.mine && it.state in OPEN) Talks.set(t, i, it.copy(id = -1, state = "waiting", missing = 0, of = 0)) }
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
        val radio = s.linkWay == RADIO
        show(r.linkOpen(s.linkName, if (radio) s.linkPauseS.toDouble() else PAUSE_AIR_S,
            if (radio) maxOf(s.leadInMs, 500) / 1000.0 else 0.0, radio && s.fmEmphasisComp, s.linkCloses, s.linkRings, if (RxModel.forCalls) s.linkWaits + 2 else 0))
    }
    @Volatile private var busy = false                   // the station is not idle, or speaks yet
    @Volatile private var state = "idle"                 // the core's last word (LinkView.state)
    /** When the listening ends by itself, on [fed]'s clock: both have said goodbye, or nobody answered ours (the core says when:
     *  "ending" is over). */
    @Volatile private var stopAt = Double.POSITIVE_INFINITY
    @Volatile private var ending = false                 // goodbyes are being said

    /** The microphone's sound did not all come (the recorder's thread was late): in the session's log, beside the losses it makes. */
    internal fun soundLost(ms: Double) {
        if (view.state != "idle") LinkLog.line(fed, String.format(java.util.Locale.US, "%.0f ms of the microphone's sound are lost", ms))
    }

    /** The talk's last line about the link says that there is one (UI thread). */
    private var saidLinked = false
    /** The partner has said goodbye: with the end of our own the talk's screen closes. (UI thread) */
    private var leaves = false

    /** The core's word about the link, from RxModel.event. */
    internal fun event(r: CoreReceiver, e: RxEvent.OfLink) {
        when (e) {
            is RxEvent.LinkSend -> { RxModel.post { onAir = e.modem }; burstOf = if (e.packets > 0) e.id else -1; play(r, e.data) }
            is RxEvent.LinkState -> show(e.view)
            is RxEvent.LinkNews -> news(r, e)
            is RxEvent.LinkLog -> LinkLog.line(e.t, e.line)
            is RxEvent.Link -> {}
        }
    }

    private fun show(v: LinkView) {
        state = v.state
        RxModel.waterfall.linkBand = v.band?.takeIf { it.size == 2 && v.state in ACTIVE }?.toDoubleArray()
        // (a call given up: idle, and its goodbye sounds for 2 s; new settings wait for its end)
        busy = v.state != "idle" || v.sending
        if (busy) stopAt = Double.POSITIVE_INFINITY else if (ending) stopAt = fed
        ending = v.state == "ending"
        up = v.state == "linked"
        folder = if (v.state == "linked" || v.state == "ending") folder ?: Talks.folder(v.partner) else null
        if (!busy && old) rx?.let { r -> old = false; ask { open(r) } }
        RxModel.post {
            view = v
            if (leaves && v.state == "idle") part()
            if (v.state == "linked" && v.partner.isNotBlank() && talk?.let { Talks.same(it.name, v.partner) } != true) talk = Talks.with(v.partner)
            for (item in v.items) {
                val t = Talks.find(item.to) ?: continue
                // (several messages go in one object: each of them is on its way)
                val sends = item.with == v.items[0].with && v.state == "linked" && t === talk
                changeOurs(t, item.id) { (if (item.cells != it.cells || item.of != it.of) it.told(item.cells, item.of) else it.copy(upTo = maxOf(it.upTo, it.first + it.packets)))
                    .copy(state = if (sends) "sending" else "waiting", missing = item.missing, of = item.of, modem = item.modem, cells = item.cells, first = item.first, packets = item.packets) }
            }
            coming(v)
            Notices.changed()
            next()
        }
    }

    /** The partner's object on its way: its line stands from its header on, before any of it is here. One that an
     *  ended link broke off goes on in the same line. */
    private fun coming(v: LinkView) {
        val t = talk ?: return
        val now = v.incoming
        for (i in t.lines.indices) if (t.lines[i].state == "coming" && t.lines[i].id != now?.id) Talks.set(t, i, t.lines[i].copy(state = "stopped"))
        if (now == null) return
        var i = theirs(t, now.id)
        if (i < 0) {
            add(t, "file", "", LinkLine(0, "", false, "", 0, now.id, "coming"))
            i = t.lines.size - 1
        }
        // (an M-FSK block does not say what it is a part of until the fourth: what was known stays)
        Talks.set(t, i, t.lines[i].let { it.copy(id = now.id, state = "coming", missing = now.missing, of = now.of, modem = now.modem,
            kind = now.kind.ifEmpty { it.kind }, size = if (now.kind.isEmpty()) it.size else now.size) })
    }

    /** Where the line of the partner's object [id] is that is not here whole; -1: none. */
    private fun theirs(t: Talk, id: Int) = t.lines.indexOfLast { !it.mine && it.id == id && (it.state == "coming" || it.state == "stopped" || it.state == "soon") }

    /** RxModel has drawn what there is of a picture (UI thread). */
    internal fun drawn(p: ImageBitmap, caption: String) {
        val t = talk ?: return
        val i = t.lines.indexOfLast { it.state == "coming" && it.kind == "picture" }
        if (i >= 0) Talks.set(t, i, t.lines[i].copy(picture = p, text = (if (caption.isEmpty()) "" else CoreLink.unmark(caption).text).ifEmpty { t.lines[i].text }))
    }

    private fun news(r: CoreReceiver, e: RxEvent.LinkNews) {
        AppLog.event("link: ${e.what}")                  // (no name: it may be personal)
        if (e.what == "received") return received(r, e)
        if (e.what == "again") return RxModel.post { again(e) }
        RxModel.post {
            when (e.what) {
                "ringing" -> Notices.received(Notices.Got("Call", e.name, true, null, talk = e.name))
                "rings" -> rang = e.name
                "linked" -> {
                    val t = Talks.with(e.name.ifEmpty { "?" })
                    talk = t
                    open = t
                    Talks.way(t, view.kind)
                    note(trf(if (e.id == 1) "You called %s: linked" else "%s called you: linked", t.name))
                    saidLinked = true
                    leaves = false
                    next()
                }
                "no_answer", "other_version" -> {
                    val words = when {
                        e.what == "other_version" -> trf("%s has another version of Phonon: a link needs the same one on both", e.name.ifEmpty { "?" })
                        e.name.isEmpty() -> tr("Nobody answered")
                        else -> trf("%s does not answer", e.name)
                    }
                    val t = Talks.find(e.name)
                    if (t == null) said = words else add(t, "note", words, LinkLine(0, "", false, "", 0))
                }
                "missed" -> {
                    val words = trf(if (e.id == 1) "%s has stopped calling" else "Missed call from %s", e.name.ifEmpty { "?" })
                    val t = Talks.find(e.name)
                    if (t == null) said = words else add(t, "note", words, LinkLine(0, "", false, "", 0))
                }
                "tested" -> talk?.let { t -> testedAs(e.text, view.steps)?.let { add(t, "signal", trf("%s to you:", t.name) + "\n" + it, LinkLine(0, "", false, "", 0)) } }
                // (what our user does not see, nobody can send again: it goes by itself at the next link)
                "unsent" -> talk?.let { t -> changeOurs(t, e.id) { if (it.hidden) it.copy(id = -1, state = "waiting") else it.copy(id = -1, state = "failed", why = tr("no answer"), cells = "", first = 0, packets = 0) } }
                "cancelled" -> talk?.let { t -> theirs(t, e.id).let { i -> if (i >= 0) Talks.remove(t, t.lines[i]) } }
                "delivered" -> talk?.let { t ->
                    // (that our message was changed or taken away: said, and needed no more)
                    t.lines.firstOrNull { it.hidden && it.id == e.id }?.let { doneThere(t, it); return@post Talks.remove(t, it) }
                    var spare = ""
                    changeOurs(t, e.id) {
                        if (it.source != it.file) spare = it.source
                        it.copy(state = "delivered", missing = 0, modem = e.modem, source = "", cells = "", packets = 0,
                            // (nothing was asked for once more: it all came at once)
                            map = it.map.ifEmpty { if (it.of > 0) "1".repeat(minOf(it.of, MAP_CELLS)) else "" })
                    }
                    if (spare.isNotEmpty()) File(spare).delete()
                }
                "beacon" -> talk?.let(::beacon)
                "pinged" -> talk?.let { t -> add(t, "note", pingedAs(e.text, view.steps), LinkLine(0, "", false, "", 0)) }
                "parted" -> part()
                "lost" -> { saidLinked = false; note(trf("%s is not heard any more", e.name)) }
                // (after our own end nothing more)
                "ended", "goodbye" -> if (saidLinked) {
                    saidLinked = false
                    leaves = e.what == "goodbye"
                    note(if (e.what == "goodbye") trf("%s ended the link", talk?.name ?: e.name) else tr("The link is over: nothing was said for a long time"))
                }
            }
        }
    }

    /** Both have said goodbye: back to the list of talks (the author, 2026-12-26), unless another one is looked at. What is typed stays. */
    private fun part() {
        leaves = false
        if (open === talk) open = null
    }

    /** What came of a ping (LinkNews.text), in one line. */
    internal fun pingedAs(text: String, steps: List<String>): String {
        val w = text.split(' ')
        val step = w.getOrNull(2)?.toIntOrNull()?.let(steps::getOrNull) ?: return tr("Ping: no answer")
        return trf("Ping: %s s · %s dB here · our data go by %s", w[0], w[1], step) + if (w.getOrNull(3) == "1") "" else " · " + tr("only a slow frame was heard")
    }

    /** The partner is there. One line says when last: a new one only after other messages. */
    internal fun beacon(t: Talk) {
        val l = t.lines.lastOrNull { !it.hidden }
        if (l?.kind == "beacon") change(t, l.n) { it.copy(at = System.currentTimeMillis()) }
        else add(t, "beacon", trf("Beacon: %s is there", t.name), LinkLine(0, "", false, "", 0))
    }

    /** The partner's object is whole. A file is opened and saved already (RxModel, into [folder]). */
    private fun received(r: CoreReceiver, e: RxEvent.LinkNews) {
        // (a short text came in frames: RxModel knows nothing of it)
        if (e.text.isNotEmpty()) return CoreLink.unmark(e.text).let { w -> RxModel.post { said(e, w) } }
        val dir = folder ?: Talks.folder(e.name)
        val info = runCatching { r.fileInfo(dir.path, "") }.getOrNull()?.takeIf { !it.isEmpty() }
        // (here, before a next picture can come into the receiver)
        val picture = if (info == null) runCatching { r.savePicture() }.onFailure { AppLog.error("link: picture", it) }.getOrNull() else null
        val words = CoreLink.unmark(if (info == null) runCatching { r.pictureCaption() }.getOrDefault("") else info.message ?: "")
        RxModel.post {
            when {
                info?.text == true -> said(e, words)
                info != null -> {
                    val f = info.saved?.takeIf { it.isNotEmpty() }?.let(::File)
                    val n = here(e, "file", f?.name ?: info.name ?: tr("File"))
                    Notices.received(Notices.Got("File", e.name, true, f?.path, f?.name ?: info.name ?: "", e.name))
                    talk?.let { t -> change(t, n) { it.copy(file = f?.path ?: "") } }
                    info.saveError?.let { error = trf("Not saved: %s", it) }
                }
                else -> {
                    val n = here(e, "picture", words.text)
                    val t = talk
                    if (t != null) answers(t, n, words)
                    // (with the picture itself, once it is on the disk)
                    fun told(f: File?) = Notices.received(Notices.Got("Picture", e.name, true, f?.path, words.text, e.name))
                    if (picture != null && t != null) keep(t, n) { Talks.save(dir, stamp() + "." + picture.second, picture.first).also { f -> RxModel.post { told(f) } } to null }
                    else told(null)
                    Jobs.submit("link-picture") {
                        val p = runCatching { r.picturePixels()?.let(::thumbnail) }.getOrNull()
                        RxModel.post { if (t != null) change(t, n) { it.copy(picture = p) } }
                    }
                }
            }
        }
    }

    /** The partner's words are here (UI thread): a message, or what became of one of its earlier ones. */
    private fun said(e: RxEvent.LinkNews, w: LinkWords) {
        val t = talk ?: Talks.with(e.name.ifEmpty { "?" }).also { talk = it }
        // (nobody changes another's message; either may take one away for both)
        val old = if (w.mark == "delete") t.named(w.re, !w.own) else if (w.own && w.mark == "edit") t.named(w.re, false) else null
        if (w.mark in setOf("soon", "clear", "ask", "tell")) return stations(t, e, w)
        // (a long text comes as an object, with a line of its own)
        if (old != null || w.mark == "delete") theirs(t, e.id).let { i -> if (i >= 0) Talks.remove(t, t.lines[i]) }
        when {
            w.mark == "delete" -> old?.let { if (t.answers?.n == it.n) t.answers = null; if (t.edits?.n == it.n) justWrite(); Talks.erase(t, listOf(it)) }
            old != null -> change(t, old.n) { it.copy(text = w.text, edited = true) }
            else -> {
                answers(t, here(e, "text", w.text), w)
                Notices.received(Notices.Got("Message", e.name, true, null, Place.of(w.text)?.let { tr("Place") } ?: w.text, e.name))
            }
        }
    }

    /** What the partner's app says to ours, not its user to our user. */
    private fun stations(t: Talk, e: RxEvent.LinkNews, w: LinkWords) {
        // (a longer one comes as an object, with a line of its own)
        theirs(t, e.id).let { i -> if (i >= 0) Talks.remove(t, t.lines[i]) }
        when (w.mark) {
            "soon" -> if (t.lines.none { !it.mine && it.id == w.re && it.state in setOf("coming", "stopped", "soon") }) {
                val size = w.text.drop(1).split("x").mapNotNull { it.toIntOrNull()?.takeIf { n -> n in 1..65535 } }
                add(t, if (w.text.startsWith("p")) "picture" else "file", "", LinkLine(0, "", false, "", 0, w.re, "soon", size = if (size.size == 2) size else listOf(0, 0)))
            }
            "clear" -> {
                t.answers = null
                t.edits = null
                Talks.erase(t, t.lines.filter { !(it.mine && (it.state in OPEN || it.state == "failed")) }, all = true)
                add(t, "note", trf("%s cleared the chat", t.name), LinkLine(0, "", false, "", 0))
            }
            "ask" -> {
                add(t, "note", trf("%s asked how it is heard: answered", t.name), LinkLine(0, "", false, "", 0))
                val more = "${AudioDevices.outputVolume() ?: "-"} ${(SettingsStore.current.level * 100).toInt()} ${runCatching { org.phonon.app.CoreModems.about().split(" ")[1] }.getOrDefault("")}"
                ask { r -> show(r.linkTell(more)) }
            }
            "tell" -> if (w.text.startsWith("test ")) testedAs(w.text, view.steps)?.let { add(t, "signal", trf("You to %s:", t.name) + "\n" + it, LinkLine(0, "", false, "", 0)) }
            else heardAs(w.text, view.steps)?.let { add(t, "signal", it, LinkLine(0, "", false, "", 0)) }
        }
    }

    /** The core's "test STEP:PERCENT:SNR ..." for people: a line for each modem, and the fastest whole one. */
    internal fun testedAs(words: String, steps: List<String>): String? {
        val all = words.split(" ").drop(1).mapNotNull { w ->
            val f = w.split(":")
            val modem = f[0].toIntOrNull()?.let(steps::getOrNull) ?: return@mapNotNull null
            Triple(modem, f.getOrNull(1)?.toIntOrNull()?.coerceIn(0, 100) ?: return@mapNotNull null, f.getOrNull(2)?.toIntOrNull())
        }
        if (all.isEmpty()) return null
        val best = all.lastOrNull { it.second == 100 }?.first
        return (all.map { (modem, share, snr) -> "$modem: $share %" + (snr?.let { " · $it dB" } ?: "") } + (best?.let { trf("Fastest that came whole: %s", it) } ?: tr("None came whole"))).joinToString("\n")
    }

    /** The station's report (phonon-core Station::report and the app's words) for people; null: not one we can read. */
    internal fun heardAs(words: String, steps: List<String>): String? {
        val f = words.split(" ")
        if (f.size < 7) return null
        fun step(i: Int) = f[i].toIntOrNull()?.let(steps::getOrNull)
        return listOfNotNull(
            f[0].toIntOrNull()?.let { trf("SNR of your data: %d dB", it) },
            f[1].toIntOrNull()?.let { trf("SNR of your short frames: %d dB", it) },
            when (f[2]) { "1" -> tr("The channel is still"); "2" -> tr("The channel moves"); "3" -> tr("The channel moves fast"); else -> null },
            step(3)?.let { trf("Best for you now: %s", it) },
            step(4)?.let { trf("Fastest that came through: %s", it) },
            step(5)?.let { trf("Did not come through: %s", it) },
            step(6)?.let { trf("It sends to you with %s", it) },
            f.getOrNull(7)?.takeIf { it != "-" }?.let { trf("Its volume: %s", it) },
            f.getOrNull(8)?.toIntOrNull()?.takeIf { it < 100 }?.let { trf("Its signal level: %d %%", it) },
            f.getOrNull(9)?.let { "Phonon $it" }).joinToString("\n")
    }

    /** The partner sent once more what is whole here: it stands at its new place too, as on the partner's side (the author, 2026-12-29).
     *  The file twice: each line can be taken away with its own. */
    private fun again(e: RxEvent.LinkNews) {
        val t = talk ?: Talks.with(e.name.ifEmpty { "?" }).also { talk = it }
        val l = t.lines.lastOrNull { !it.mine && it.id == e.id && it.state == "" && it.kind in setOf("picture", "file") }
            // (it came without the link, or is out of the list)
            ?: return note(trf("%s sent once more what is here already", t.name))
        val modem = e.modem.ifEmpty { l.modem }
        // (its place was kept)
        val kept = theirs(t, e.id).takeIf { it >= 0 }?.let { t.lines[it] }
        val n = if (kept == null) add(t, l.kind, l.text, l.copy(file = "", re = 0, edited = false, modem = modem))
            else kept.n.also { n -> change(t, n) { l.copy(n = n, at = kept.at, file = "", re = 0, edited = false, modem = modem) } }
        val f = File(l.file)
        if (l.file.isNotEmpty()) keep(t, n) { f.copyTo(StorageModel.freeFile(f.parentFile, f.name)) to null }
    }

    /** Line [n] answers the message that [w] names. */
    private fun answers(t: Talk, n: Long, w: LinkWords) {
        if (w.mark == "reply") t.named(w.re, !w.own)?.let { to -> change(t, n) { it.copy(re = to.n) } }
    }

    /** The partner's object is whole: in the line it came in, or in a new one. */
    private fun here(e: RxEvent.LinkNews, kind: String, text: String): Long {
        val t = talk ?: Talks.with(e.name.ifEmpty { "?" }).also { talk = it }
        val n = theirs(t, e.id).let { if (it >= 0) t.lines[it].n else add(t, kind, text, LinkLine(0, "", false, "", 0, e.id)) }
        change(t, n) { it.copy(kind = kind, text = text, state = "", missing = 0, modem = e.modem) }
        if (kind != "text" || e.text.isEmpty()) RxModel.howItCame()?.let { (of, map) -> change(t, n) { it.copy(of = of, map = map) } }
        return n
    }

    // ---- what is sent

    private val soundTx by lazy { CoreTransmitter() }
    private val contentTx by lazy { CoreTransmitter() }
    private val drafts = LatestWorker("link-draft")
    @Volatile private var player: SignalPlayback? = null
    /** How long it is; infinite until it is open: an end asked for in that moment must cut it too. */
    @Volatile private var soundS = 0.0
    @Volatile private var data = false                   // a burst, not a frame
    @Volatile private var burstOf = -1                   // ... of that object
    /** How much of the sound on air is played, 0..1 (read while drawing). */
    val played: Float get() = player?.let { (it.framesPlayed / SAMPLE_RATE / soundS).toFloat().coerceIn(0f, 1f) } ?: 0f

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

    /** Pictures and files whose place the partner was told of (UI thread): our user's words after them go before them. */
    private val placed = LinkedHashSet<Long>()
    /** The line being handed to the station now; 0: none. */
    @Volatile private var handing = 0L
    /** The last picture sent and not handed yet, still encoded: it needs not be made from its file. */
    private var ready: Pair<Long, LinkDraft>? = null

    /** Linked: the first line that waits goes to the station, then the next one. (UI thread) */
    private fun next() {
        val t = talk ?: return
        if (!linked || handing != 0L) return
        // (a picture or a file is being written to the disk yet: it comes here again)
        val l = t.lines.firstOrNull { it.mine && it.state == "waiting" && it.id < 0 } ?: return
        val made = ready?.takeIf { it.first == l.n }?.second
        val words = l.kind == "text" || l.hidden
        if (l.air >= 0 && !l.hidden) return askAgain(t, l)
        if (!words && made == null && l.source.isEmpty()) return
        handing = l.n
        when {
            words -> onAir(t, l).let { s ->
                val before = if (l.hidden) emptyList() else places(t, l)
                ask { r -> take(r, t, l.n) { before.forEach { p -> it.linkText(p) }; it.linkText(s) } }
            }
            made != null -> {
                ready = null
                val s = onAir(t, l)
                ask { r -> take(r, t, l.n) { made.use { tx -> it.linkContent(tx, "picture", s, l.modem.isNotEmpty()) } ?: it.linkView() }; letGo(made) }
            }
            else -> onAir(t, l).let { s -> if (!Jobs.submit("link-prepare") { fromFile(t, l, s) }) failed(t, l.n, tr("Busy, try again")) }
        }
    }

    /** The pictures and files before [l] that have not begun: words go first, so the partner is told that a place is theirs. Once for each. */
    private fun places(t: Talk, l: LinkLine): List<String> = t.lines.takeWhile { it.n != l.n }
        .filter { it.mine && it.state in OPEN && it.air >= 0 && it.modem.isEmpty() && it.kind in setOf("picture", "file") && placed.add(it.n) }
        .map { CoreLink.mark("soon", it.air, true, if (it.kind == "picture") "p${it.size[0]}x${it.size[1]}" else "f") }
        .also { while (placed.size > 64) placed.remove(placed.first()) }

    /** The station may have it yet, as the partner did not answer for it; if not, it goes to it anew. */
    private fun askAgain(t: Talk, l: LinkLine) {
        handing = l.n
        ask { r ->
            val v = if (up && talk === t) runCatching { r.linkAgain(l.air) }.getOrNull() else null
            RxModel.post {
                handing = 0
                if (v == null) { if (linked && talk === t) change(t, l.n) { it.copy(air = -1) } }
                // (messages that went together go together again)
                else for (item in v.items) for (i in t.lines.indices) t.lines[i].let {
                    if (it.mine && it.id < 0 && it.air == item.id && it.state in setOf("waiting", "failed")) Talks.set(t, i, it.copy(id = item.id, state = "waiting", why = ""))
                }
                next()
            }
            if (v != null) show(v)
        }
    }

    /** Its words as the partner gets them: with a mark, if they are about an earlier message that the partner knows. */
    private fun onAir(t: Talk, l: LinkLine): String {
        if (l.kind == "clear") return CoreLink.mark("clear", 0, true, "")
        if (l.hidden) return CoreLink.mark(l.kind, l.mark, l.own, l.text)
        if (l.text == Command.Signal.word) return CoreLink.mark("ask", 0, true, "signal")
        val to = t.lines.firstOrNull { it.n == l.re }?.takeIf { t.named(it.key, it.mine)?.n == it.n } ?: return l.text
        return CoreLink.mark("reply", to.key, to.mine, l.text)
    }

    /** A picture or a file that waited, from its file on the disk; [caption]: a picture's, as it goes. */
    private fun fromFile(t: Talk, l: LinkLine, caption: String) {
        try {
            val bytes = File(l.source).readBytes()
            if (l.kind == "picture") picture(contentTx, bytes, l.form)
            else contentTx.encodeFile(bytes, TxModel.airName(l.text, SettingsStore.current.sendFileNames), false, "room-qpsk")
            // (contentTx keeps it until the station has taken it: the next line waits for that)
            ask { r -> take(r, t, l.n) { it.linkContent(contentTx, l.kind, if (l.kind == "picture") caption else "", l.modem.isNotEmpty()) } }
        } catch (e: OutOfMemoryError) {
            failed(t, l.n, tr("not enough memory"))
        } catch (e: Exception) {
            AppLog.error("link: prepare", e)
            failed(t, l.n, e.message ?: "$e")
        }
    }

    private fun failed(t: Talk, n: Long, why: String) = RxModel.post {
        change(t, n) { it.copy(state = "failed", why = why) }
        handing = 0
        next()
    }

    /** Line [n] to the station, on the decoder thread; the link can be over by now, or be another one: then it waits on. */
    private fun take(r: CoreReceiver, t: Talk, n: Long, f: (CoreReceiver) -> LinkView) {
        if (handing != n) return
        if (!up || talk !== t) return RxModel.post { handing = 0; next() }
        try {
            val v = f(r)
            val id = v.items.last().id                   // (the newest is the last)
            RxModel.post { change(t, n) { it.copy(id = id, air = id) }; handing = 0 }
            show(v)
        } catch (e: Exception) {
            failed(t, n, e.message ?: "$e")
        }
    }

    // ---- the lines (UI thread)

    private val OPEN = setOf("waiting", "sending")
    /** A chat's picture in memory, its longer side: ~1.9 MB, a talk's last few (480 was coarse on the phone's screen; run 75) */
    const val PHOTO_PX = 800
    private val last = java.util.concurrent.atomic.AtomicLong()

    /** A new line, numbered by the time; [like] says the rest of it. Never twice the same number, whatever thread asks: of
     *  two lines with one number the wrong one was marked as handed over, and the same text went to the station for ever. */
    private fun add(t: Talk, kind: String, text: String, like: LinkLine = LinkLine(0, "", true, "", 0)): Long {
        val now = System.currentTimeMillis()
        val n = last.updateAndGet { maxOf(it + 1, now) }
        Talks.add(t, like.copy(n = n, kind = kind, text = text, at = now, state = if (like.mine) "waiting" else like.state))
        return n
    }

    /** What happened, in the talk of the link. */
    private fun note(text: String) { talk?.let { add(it, "note", text, LinkLine(0, "", false, "", 0)) } }

    /** (what the screen could not do) */
    fun trouble(why: String) { error = why }

    /** (Talks: the disk did not take a line) */
    internal fun notKept(why: String) { error = trf("Not saved: %s", why) }

    /** A received picture has no name of its own. */
    private fun stamp() = SimpleDateFormat("yyyyMMdd_HHmmss", Locale.US).format(Date())

    private fun change(t: Talk, n: Long, f: (LinkLine) -> LinkLine) {
        val i = t.lines.indexOfLast { it.n == n }
        if (i >= 0) Talks.set(t, i, f(t.lines[i]))
    }

    /** Ours by the core's number, not delivered yet. */
    private fun changeOurs(t: Talk, id: Int, f: (LinkLine) -> LinkLine) {
        val i = t.lines.indexOfFirst { it.id == id && it.mine && it.state in OPEN }
        if (i >= 0) Talks.set(t, i, f(t.lines[i]))
    }

    /** At most [PHOTO_PX]: a line's picture. */
    private fun thumbnail(p: org.phonon.app.Pixels): ImageBitmap {
        val k = PHOTO_PX.toDouble() / maxOf(p.width, p.height)
        return PlatformImages.imageBitmap(if (k >= 1) p else Pictures.scale(p, maxOf(1, (p.width * k).toInt()), maxOf(1, (p.height * k).toInt())))
    }
}
