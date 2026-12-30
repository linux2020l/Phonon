package org.phonon.app

import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import java.io.File

/**
 * The protocol: the Rust core (../core, crate phonon-jni), shared by both apps. Android
 * loads libphonon_jni.so from the APK, the PC phonon_jni.dll (see [NativeLib]). The JNI
 * functions are named after this class (Java_org_phonon_app_Core_...), so its
 * package and name must stay as they are.
 *
 * Every call takes a moment (signals are built and decoded here): call these from a
 * background thread (Dispatchers.Default), never from the UI thread. The calls are those of
 * the former Python bridge (android_bridge.py), with the same names and JSON; [strWith] also
 * passes byte arrays (a file, a picture's parts). An error arrives as an exception with the
 * core's message.
 */
object Core {
    init {
        NativeLib.load()
    }

    @JvmStatic private external fun callStr(name: String, args: String, blobs: Array<ByteArray>?): String
    @JvmStatic private external fun callBytes(name: String, args: String, blobs: Array<ByteArray>?): ByteArray
    @JvmStatic external fun txNew(): Long
    @JvmStatic external fun txFree(handle: Long)
    @JvmStatic external fun txCallStr(handle: Long, name: String, args: String, blobs: Array<ByteArray>?): String
    @JvmStatic external fun txCallBytes(handle: Long, name: String, args: String, blobs: Array<ByteArray>?): ByteArray
    @JvmStatic external fun rxNew(): Long
    @JvmStatic external fun rxFree(handle: Long)
    @JvmStatic external fun rxFeed(handle: Long, pcm: ByteArray, listener: RxListener?)
    @JvmStatic external fun rxFeedWav(handle: Long, wav: ByteArray, listener: RxListener?)
    @JvmStatic external fun rxFeedWavChunk(handle: Long, bytes: ByteArray, listener: RxListener?)
    @JvmStatic external fun rxFeedWavEnd(handle: Long, listener: RxListener?)
    @JvmStatic external fun rxFlush(handle: Long, listener: RxListener?)
    @JvmStatic external fun rxCallStr(handle: Long, name: String, args: String): String
    @JvmStatic external fun rxCallBytes(handle: Long, name: String, args: String): ByteArray

    /** The arguments as the JSON array the core reads (null -> JSON null). */
    internal fun json(args: Array<out Any?>): String = buildJsonArray {
        for (a in args) add(
            when (a) {
                null -> JsonNull
                is JsonElement -> a
                is Number -> JsonPrimitive(a)
                is Boolean -> JsonPrimitive(a)
                else -> JsonPrimitive(a.toString())
            })
    }.toString()

    // The calls by name: internal (this module only, its tests included). The app outside it
    // and the shells use the typed classes below (CoreTransmitter, CoreKeys, ...; DECISIONS I2), so a
    // call or a field renamed in the core fails at compile time or in CoreContractTest.
    internal fun str(name: String, vararg args: Any?): String = callStr(name, json(args), null)

    internal fun strWith(name: String, blobs: Array<ByteArray>, vararg args: Any?): String =
        callStr(name, json(args), blobs)

    internal fun bytes(name: String, vararg args: Any?): ByteArray = callBytes(name, json(args), null)

    internal fun bytesWith(name: String, blobs: Array<ByteArray>, vararg args: Any?): ByteArray =
        callBytes(name, json(args), blobs)
}

/**
 * A transmitter of its own (DECISIONS I2 step 4): the content to send, its build, its
 * signal. Two of them do not touch each other (the Transmit screen has one, the queue
 * another). Like every core call: from a background thread. [close] frees what it holds
 * (an encoded picture is tens of MB).
 */
class CoreTransmitter : AutoCloseable {
    /** The core's transmitter (internal: the contract test reads its raw JSON). */
    internal val handle = Core.txNew()
    private val closed = java.util.concurrent.atomic.AtomicBoolean(false)

    internal fun str(name: String, vararg args: Any?): String = Core.txCallStr(handle, name, Core.json(args), null)
    internal fun strWith(name: String, blobs: Array<ByteArray>, vararg args: Any?): String =
        Core.txCallStr(handle, name, Core.json(args), blobs)
    private fun bytes(name: String, vararg args: Any?): ByteArray = Core.txCallBytes(handle, name, Core.json(args), null)
    private inline fun <reified T> typed(json: String): T = CoreJson.decodeFromString(json)

    /** A file, text message or voice message to send ([data] = its bytes). */
    fun encodeFile(data: ByteArray, name: String, isText: Boolean, modem: String, isVoice: Boolean = false): ContentSet =
        typed(strWith("encode_file", arrayOf(data), name, isText, modem, isVoice))

    /** A picture as WebP parts: [objects] in object order, then [whole] = the whole picture. */
    fun setPicture(objects: List<ByteArray>, whole: ByteArray, layout: LayoutInfo, width: Int, height: Int): ContentSet =
        typed(strWith("set_picture", (objects + whole).toTypedArray(), layout.mode, width, height, layout.cols, layout.rows))

    /** An AV1 picture (codec 3, DECISIONS E9): [rgb] = width x height x 3 bytes, [quality]
     *  1..100, [strips] 1..15 (1 = whole). The core encodes it (all cores) and returns its
     *  preview: the stream decoded, what a receiver sees. [preview]: a quarter-size picture
     *  sent first with its own repair (layout 5, DESIGN E51). */
    fun setPictureAv1(rgb: ByteArray, width: Int, height: Int, quality: Int, strips: Int, preview: Boolean): ContentSet =
        typed(strWith("set_picture_av1", arrayOf(rgb), width, height, quality, strips, preview))

    /** A black-and-white picture (codec 4, DECISIONS E12): [rgb] as [setPictureAv1]; a pixel
     *  is black when it is [dark] % (1..50) darker than the mean around it; [clean]: a median
     *  first (no grain, but no one-pixel lines either). The preview: the stream decoded. */
    fun setPictureBilevel(rgb: ByteArray, width: Int, height: Int, dark: Int, clean: Boolean, strips: Int): ContentSet =
        typed(strWith("set_picture_bilevel", arrayOf(rgb), width, height, dark, clean, strips))

    /** A picture for an analog modem: [rgb] = width x height x 3 bytes. */
    fun setAnalog(rgb: ByteArray, width: Int, height: Int, grey: Boolean, quality: Int): ContentSet =
        typed(strWith("set_analog", arrayOf(rgb), width, height, grey, quality))

    /** A picture for a neural modem; [deferPreview]: its preview later from [neuralPreview]. */
    fun setNeural(rgb: ByteArray, modem: String, width: Int, height: Int, deferPreview: Boolean): ContentSet =
        typed(strWith("set_neural", arrayOf(rgb), modem, width, height, deferPreview))

    /** A picture for a classic SSTV mode, already at [CorePictures.sstvSize]. */
    fun setSstv(rgb: ByteArray, modem: String): ContentSet = typed(strWith("set_sstv", arrayOf(rgb), modem))

    fun neuralPreview(): NeuralPreview = typed(str("neural_preview"))

    /** Seconds on air of the content on [modem] (from the plan: nothing is coded), with the
     *  build's own choices ([fec] "auto", [depth] 0, [repairPct] < 0: the modem's defaults). */
    fun airtime(modem: String, fec: String = "auto", depth: Int = 0, repairPct: Double = -1.0): Double =
        str("airtime", modem, fec, depth, repairPct).toDouble()

    fun build(o: BuildOptions): BuildReport = typed(str("build", o.modem, o.fec, o.depth, o.repairPct,
        o.fmComp, o.passphrase, o.sign, o.leadInS, 0, o.endSound))

    /** "Send more": round [round] of extra repair packets. */
    fun buildMore(round: Int): MoreReport = typed(str("build_more", round))

    /** The built signal, opened to be read in pieces ([signalRead]). */
    fun signalOpen(speaker: String, level: Double, more: Boolean): SignalInfo =
        typed(str("signal_open", speaker, level, more))

    /** The next [frames] of the opened signal as 16-bit stereo PCM; empty: the end. */
    fun signalRead(frames: Int): ByteArray = bytes("signal_read", frames)

    /** The whole signal at once as 16-bit stereo PCM (short signals, tests). */
    fun signalPcm16(speaker: String, level: Double, more: Boolean): ByteArray =
        bytes("signal_pcm16", speaker, level, more)

    /** The signal written to a WAV file at [path], in pieces. */
    fun signalSave(path: String, speaker: String, level: Double, more: Boolean): SavedSignal =
        typed(str("signal_save", path, speaker, level, more))

    /** A second close() does nothing; a call after it is an error ("closed"). */
    override fun close() { if (closed.compareAndSet(false, true)) Core.txFree(handle) }
}

/** What a picture may be sent as: sizes and layouts. Needs no transmitter. */
object CorePictures {
    private inline fun <reified T> typed(json: String): T = CoreJson.decodeFromString(json)

    /** The fixed picture size of an SSTV mode. */
    fun sstvSize(modem: String): Pair<Int, Int> {
        val s = typed<List<Int>>(Core.str("sstv_size", modem))
        return s[0] to s[1]
    }

    /** The largest part (bytes) one object may carry on this modem. */
    fun objectLimit(modem: String): Long = Core.str("object_limit", modem).toLong()

    /** The sent size and layout of a picture of [imageW] x [imageH]; cols 0: the mode's grid. */
    fun picturePlan(imageW: Int, imageH: Int, mode: String, cols: Int, rows: Int, maxW: Int, maxH: Int): PicturePlan =
        typed(Core.str("picture_plan", imageW, imageH, mode, cols, rows, maxW, maxH))

    fun sizePresets(): SizePresets = typed(Core.str("size_presets"))
}

/** Words that answer, change or take away an earlier message of the link (phonon-core link.rs Mark). */
object CoreLink {
    /** [mark]: "reply", "edit", "delete"; [re]: that message's number, [own]: it is ours. */
    fun mark(mark: String, re: Int, own: Boolean, text: String): String = CoreJson.decodeFromString(Core.str("link_mark", mark, re, own, text))
    fun unmark(text: String): LinkWords = CoreJson.decodeFromString(Core.str("link_unmark", text))
}

/**
 * The station's signing keys, typed (DECISIONS I2 step 3c): my key (made once, its secret
 * half never leaves the device) and the keys I trust (a signature from one shows green).
 * The keys live in the station's home folder (set_home).
 */
object CoreKeys {
    /** My key; null: none made yet. */
    fun mine(): KeyInfo? = Core.str("key_info").takeIf { it != "{}" }?.let { CoreJson.decodeFromString(it) }

    /** Make my key for [callsign] (refused when there is one). */
    fun make(callsign: String): KeyInfo = CoreJson.decodeFromString(Core.str("make_key", callsign))

    fun trusted(): List<KeyInfo> = CoreJson.decodeFromString(Core.str("trusted_keys"))

    /** What is wrong with the key files (a line that is not a key, a file that cannot be read). */
    fun problem(): KeyProblem = CoreJson.decodeFromString(Core.str("key_problem"))

    /** The callsign of this key when it already has another one ("": it has not): to ask before
     *  [trust] with another = true. */
    fun conflict(line: String): String = Core.str("key_conflict", line)

    /** Trust a key ("CALLSIGN KEY"); returns the callsign. One already trusted is not added twice.
     *  A second key for a callsign is refused unless the user was asked ([another]). */
    fun trust(line: String, another: Boolean = false): String =
        Core.str(if (another) "trust_another_key" else "trust_key", line)

    /** Stop trusting a key ("CALLSIGN KEY"); returns the callsign. */
    fun untrust(line: String): String = Core.str("untrust_key", line)
}

/** The station: where its keys live (DECISIONS I2 step 3e). */
object CoreStation {
    /** The folder of the signing key and the trusted keys (the app's own; a test's temporary one). */
    fun setHome(path: String) { Core.str("set_home", path) }
}

/** The neural modems' networks (ONNX), loaded into the core once (DECISIONS I2 step 3e). */
object CoreNets {
    fun loaded(name: String): Boolean = Core.str("jscc_loaded", name) == "True"

    /** Load the network [name] ("h16_enc") from its ONNX file's bytes. */
    fun load(name: String, onnx: ByteArray) { Core.strWith("jscc_load", arrayOf(onnx), name) }
}

/** How a modem is made (the core's modems::Kind; SSTV is none of the core's modems, but in the same lists). */
enum class ModemKind {
    FSK4, OFDM, /** one codeword a block: fsk16 and on */ MFSK, /** QPSK with every bit sent N times: room-qpsk-x3 */ REPEATED,
    /** the line scan */ ANALOG, /** a neural network's picture */ NEURAL, SSTV;

    /** A picture and nothing else: no packets, no error correction, no encryption. */
    val pictureOnly: Boolean get() = this == ANALOG || this == NEURAL || this == SSTV
}

/** What a modem can do (the core's table, DECISIONS H6): never read it out of the name. [place]: "radio", "close" or "ultra";
 *  [profile]: the first part of the name ("ultra-room"), "" for one without. */
class ModemFacts(val kind: ModemKind, val place: String, val profile: String)

/** Modems that are one row of the list with a switch: the row's name in a folder by channel and by modulation, and the modems with
 *  the setting's title, the usual one first (make_modem_table.py GROUPS). */
class ModeGroup(val byChannel: String, val byModulation: String, val modes: List<Pair<String, String>>)

/** The modems, typed (DECISIONS I2 step 3d): what the lists offer and what a modem can do. */
object CoreModems {
    /** "Phonon vX ... Rust core": the app's and the core's version line. */
    fun about(): String = Core.str("about")

    /** Our modems: (id, label) in the core's table order. */
    fun choices(): List<Pair<String, String>> = pairs(Core.str("modem_choices"))

    private class Table(val modems: Map<String, ModemFacts>, val notOffered: Set<String>, val groups: List<ModeGroup>)
    private val table: Table by lazy {
        val o = CoreJson.parseToJsonElement(Core.str("modem_properties")).jsonObject
        fun JsonElement.text() = jsonPrimitive.content
        Table(o.getValue("modems").jsonObject.mapValues { (_, r) ->
                val (kind, place, profile) = r.jsonArray.map { it.text() }
                ModemFacts(ModemKind.valueOf(kind.uppercase()), place, profile)
            },
            o.getValue("not_offered").jsonArray.map { it.text() }.toSet(),
            o.getValue("groups").jsonArray.map { it.jsonArray }.map { g ->
                ModeGroup(g[0].text(), g[1].text(), g[2].jsonArray.map { it.jsonArray }.map { it[0].text() to it[1].text() })
            })
    }
    private val sstv = ModemFacts(ModemKind.SSTV, "", "")

    /** What modem [id] can do; narrow at another width ("narrow-16qam@4.2") as narrow; null: no modem. */
    fun facts(id: String): ModemFacts? = if (id.startsWith("sstv-")) sstv else table.modems[id.substringBefore('@')]

    fun kind(id: String): ModemKind? = facts(id)?.kind

    /** The core sends and receives them, the lists leave them out. */
    val notOffered: Set<String> get() = table.notOffered
    val groups: List<ModeGroup> get() = table.groups

    private val defaultFecs = java.util.concurrent.ConcurrentHashMap<String, String>()

    /** The FEC "auto" picks for [modem] ("ldpc23", ...; "" for one without: SSTV, analog,
     *  neural). A table lookup in the core, kept once asked. */
    fun defaultFec(modem: String): String = defaultFecs.getOrPut(modem) { runCatching { Core.str("default_fec", modem) }.getOrDefault("") }

    /** The classic SSTV modes: (id "sstv-...", label, family "Martin", "PD", ...). */
    fun sstvChoices(): List<Triple<String, String, String>> =
        CoreJson.decodeFromString<List<List<String>>>(Core.str("sstv_choices")).map { Triple(it[0], it[1], it[2]) }

    /** Net data rate, bit/s, with the modem's defaults. */
    fun netRate(modem: String): Double = Core.str("net_rate", modem).toDouble()

    private fun pairs(json: String): List<Pair<String, String>> =
        CoreJson.decodeFromString<List<List<String>>>(json).map { it[0] to it[1] }
}

/** The channel test, typed (DECISIONS I2 step 3d): the probe signal and its analysis. */
object CoreProbe {
    /** The probe (12.8 s) as 16-bit stereo PCM for [speaker] ("left", "right", "both"). */
    fun pcm16(speaker: String, level: Double): ByteArray = Core.bytes("probe_pcm16", speaker, level)

    /** A recording of the probe: 16-bit mono PCM at 48 kHz. */
    fun analyze(pcm16: ByteArray): ProbeView = CoreJson.decodeFromString(Core.strWith("probe_analyze", arrayOf(pcm16)))

    /** A recording of the probe as a WAV file (any rate, mono or stereo). */
    fun analyzeWav(wav: ByteArray): ProbeView = CoreJson.decodeFromString(Core.strWith("probe_analyze_wav", arrayOf(wav)))
}

/** Called by the receiver (on the thread that feeds it) for every event. */
interface RxListener {
    fun onEvent(kind: String, json: String)
}

/**
 * Finds the core library. Android and a JVM started with java.library.path: by name. The
 * PC app: in its resources folder (Compose Desktop sets compose.application.resources.dir,
 * both for `gradlew :desktop:run` and the installed app); the tests: phonon.native.dir.
 */
internal object NativeLib {
    fun load() {
        try {
            System.loadLibrary("phonon_jni")
        } catch (e: UnsatisfiedLinkError) {
            val dir = System.getProperty("compose.application.resources.dir")
                ?: System.getProperty("phonon.native.dir") ?: throw e
            System.load(File(dir, System.mapLibraryName("phonon_jni")).absolutePath)
        }
    }
}

/**
 * One receive session on the core (the former android_bridge.Receiver): feed it audio,
 * its events go to [listener]; the listener may call back (fileInfo, picturePng).
 * Unfinished pictures are kept by the core between sessions (a later transmission
 * completes them).
 */
class CoreReceiver(private val listener: RxListener) {
    /** The core's receiver (internal: the contract test reads its raw JSON). */
    internal val handle = Core.rxNew()

    /** 16-bit mono PCM, little endian (the recorder's blocks). */
    fun feedPcm16(pcm: ByteArray) = Core.rxFeed(handle, pcm, listener)

    /** A whole WAV file (any rate, mono or stereo): fed in 100 ms pieces, then flushed. */
    fun feedWav(wav: ByteArray) = Core.rxFeedWav(handle, wav, listener)

    /** The next bytes of a WAV file being opened (any size; the file is never whole in
     *  memory, stability plan P6). The core decodes them as a file, not a microphone: it
     *  waits for its own threads, so this call may take seconds (never on the UI thread). */
    fun feedWavChunk(bytes: ByteArray) = Core.rxFeedWavChunk(handle, bytes, listener)

    /** The end of that WAV file: the rest, then flushed. */
    fun feedWavEnd() = Core.rxFeedWavEnd(handle, listener)

    fun flush() = Core.rxFlush(handle, listener)

    val receiving: Boolean get() = Core.rxCallStr(handle, "receiving", "[]") == "True"

    /** The lamps + SNR bar + progress line. levelDb below -119: not listening. */
    fun status(levelDb: Double): RxStatusView =
        CoreJson.decodeFromString(Core.rxCallStr(handle, "status_json", Core.json(arrayOf(levelDb))))

    /** A file / message: what is known; complete: opened and saved into [saveDir]. */
    fun fileInfo(saveDir: String, passphrase: String): FileInfo =
        CoreJson.decodeFromString(Core.rxCallStr(handle, "file_info", Core.json(arrayOf(saveDir, passphrase))))

    /** What arrived so far: the layout, the parts whole and cut off. */
    fun parts(): Parts = CoreJson.decodeFromString(Core.rxCallStr(handle, "parts", "[]"))

    fun fileBytes(): ByteArray = Core.rxCallBytes(handle, "file_bytes", "[]")

    /** The video that arrives or has arrived, as far as it can be shown; null: no such thing. */
    fun video(): VideoView? = CoreJson.decodeFromString(Core.rxCallStr(handle, "video", "[]"))
    /** The next frame of what [video] saw; null: none yet. */
    fun videoNext(): VideoFrame? = VideoFrame.of(Core.rxCallBytes(handle, "video_next", "[]"))
    /** The live video heard last; null: none. */
    fun live(): LiveView? = CoreJson.decodeFromString(Core.rxCallStr(handle, "live", "[]"))
    /** Its next frame; null: none yet. */
    fun liveNext(): VideoFrame? = VideoFrame.of(Core.rxCallBytes(handle, "live_next", "[]"))
    fun videoRewind() { Core.rxCallStr(handle, "video_rewind", "[]") }

    /** The last block's points (ask only while they are shown; never on the UI thread). */
    fun constellation(): ConstellationView = CoreJson.decodeFromString(Core.rxCallStr(handle, "constellation", "[]"))

    /** The classic SSTV picture being received (or the last one) as PNG; empty: none. */
    fun sstvPng(): ByteArray = Core.rxCallBytes(handle, "sstv_png", "[]")

    /** An AV1 picture (layout 4) as received so far, PNG: rows not exact mid-grey (empty:
     *  none). Decoded by the core, only the strips that got bytes since the last call. */
    fun av1Png(): ByteArray = Core.rxCallBytes(handle, "av1_png", "[]")

    /** Layout 5, after [av1Png]: the row where the exact rows end and the preview shows
     *  below; -1: none (complete, no preview yet, or no preview in this picture). */
    fun av1Front(): Int = Core.rxCallStr(handle, "av1_front", "[]").trim().toIntOrNull() ?: -1

    /** A received picture file that is an .avif (sealed / signed AV1) as PNG, decoded by the
     *  core (empty: not an .avif: the platform decodes the file itself). */
    fun fileAvifPng(): ByteArray = Core.rxCallBytes(handle, "file_avif_png", "[]")

    // --- the two-way link (EXPERIMENT exp/two-way, phonon-api link.rs). Its clock is the sound fed, so it does
    // nothing without feed; every call gives the link as it is after it.

    private fun link(name: String, vararg args: Any?): LinkView = CoreJson.decodeFromString(Core.rxCallStr(handle, name, Core.json(args)))

    /** This receiver is a station called [name] (up to 9 letters) from now on; already one: other settings, refused
     *  during a link. [pauseS]: from the partner's end to our first block; [leadInS]: a tone within it, for a VOX;
     *  [hand]: the PTT is pressed by hand; [rings]: a call is answered with "it rings" by the device itself (never by radio);
     *  [receipts]: how our "all of it is here" goes: 0 as any frame, 5 or 4 short, QPSK's of so many symbols;
     *  [waits]: without a link 0 everything is received, 1 calls alone in every kind of link, 2 + a kind: in that one. */
    fun linkOpen(name: String, pauseS: Double, leadInS: Double, hand: Boolean, fmComp: Boolean, closes: Int = 1, rings: Boolean = true, receipts: Int = 5, waits: Int = 0): LinkView =
        link("link_open", name, pauseS, leadInS, hand, fmComp, closes, rings, receipts, waits)

    fun linkClose() { Core.rxCallStr(handle, "link_close", "[]") }

    /** Call [to] ("": anybody) with the ladder [kind] (LinkModel.RADIO, AIR, ULTRA). */
    fun linkCall(to: String, kind: Int): LinkView = link("link_call", to, kind)
    /** The call once more ([LinkView.again]). */
    fun linkCallAgain(): LinkView = link("link_call_again")
    fun linkAnswer(): LinkView = link("link_answer")
    fun linkIgnore(): LinkView = link("link_ignore")
    fun linkEnd(): LinkView = link("link_end")

    /** Our object [id] is not wanted any more (one on its way goes on). */
    fun linkDrop(id: Int): LinkView = link("link_drop", id)
    fun linkText(text: String): LinkView = link("link_text", text)
    /** What the partner did not answer for ("unsent"), once more; an exception: the core does not have it any more. */
    fun linkAgain(id: Int): LinkView = link("link_again", id)
    /** How the partner is heard here, to the partner, with [more] of the app's own words after it. */
    fun linkTell(more: String): LinkView = link("link_tell", more)
    /** A test of the channel, both ways; its results: LinkNews "tested" and a Tell. */
    fun linkTest(): LinkView = link("link_test")

    /** The picture or file [tx] holds, as one object; [caption]: words that come with a picture; [begun]: some of it may be at
     *  the partner's since an earlier run of the app: it is asked first. */
    fun linkContent(tx: CoreTransmitter, label: String, caption: String = "", begun: Boolean = false): LinkView = link("link_content", tx.handle, label, caption, begun)

    fun linkView(): LinkView = link("link_view")

    /** The words that came with the link's picture; "": none, or not here yet. */
    fun pictureCaption(): String = CoreJson.decodeFromString<String>(Core.rxCallStr(handle, "picture_caption", "[]"))

    /** The sound asked for by RxEvent.LinkSend, opened in [tx] to be read (signalRead). */
    fun linkTake(tx: CoreTransmitter, speaker: String, level: Double): SignalInfo =
        CoreJson.decodeFromString(Core.rxCallStr(handle, "link_take", Core.json(arrayOf(tx.handle, speaker, level))))

    /** So much sound is recorded and not fed yet: the station says nothing until it is heard. Told before a piece is fed. */
    fun linkBehind(behindS: Double) { Core.rxCallStr(handle, "link_behind", Core.json(arrayOf(behindS))) }

    /** That sound is over, or was not played; [behindS]: the sound recorded up to its end and not fed yet. */
    fun linkSent(behindS: Double): LinkView = link("link_sent", behindS)

    /** Classic SSTV next to Phonon on / off (Settings). */
    fun detectSstv(on: Boolean) { Core.rxCallStr(handle, "detect_sstv", Core.json(arrayOf(on))) }

    /** The raw audio the post-processing may need goes to files in [dir] (deleted with the
     *  receiver), in [format]: "i16" for the recorder's 16-bit blocks, "f32" for a file
     *  (any format, resampled). Without it the core keeps that audio in memory. Call it
     *  before the first feed. A failure (no such folder) leaves it in memory. */
    fun spool(dir: File, format: String) {
        runCatching { Core.rxCallStr(handle, "spool", Core.json(arrayOf(dir.absolutePath, format))) }
    }

    /** The picture from what arrived so far, as PNG (empty: nothing to show), at most
     *  [Pictures.DISPLAY_MAX_SIDE] (full = true: the full size, for saving; may not fit a
     *  phone's memory for 8K: [savePicture] prefers the received file itself). */
    fun picturePng(full: Boolean = false): ByteArray =
        picturePixels(full)?.let { PlatformImages.png(it) } ?: ByteArray(0)

    /** The same picture as pixels (null: nothing to show), for the screen: no PNG made
     *  and read back (stability plan C4c). */
    fun picturePixels(full: Boolean = false, fronts: MutableMap<Int, PictureFront>? = null): Pixels? {
        val parts = parts()
        if (parts.file) {
            if (!parts.fileImage) return null
            // a sealed / signed AV1 picture: an .avif, which only the core decodes everywhere
            fileAvifPng().takeIf { it.isNotEmpty() }?.let { png ->
                val (w, h) = PlatformImages.bounds(png) ?: return null
                return PlatformImages.decode(png, if (full) 1 else Pictures.displaySample(w, h))
            }
            val data = fileBytes()                          // an encrypted / signed picture
            val (w, h) = PlatformImages.bounds(data) ?: return null
            return PlatformImages.decode(data, if (full) 1 else Pictures.displaySample(w, h))
        }
        val layout = parts.layout ?: return null
        if (Pictures.isStream(layout.mode)) {
            // an AV1 picture (codec 3): the core assembles and decodes it (rows not exact grey,
            // or the preview scaled up: layout 5)
            val png = av1Png().takeIf { it.isNotEmpty() } ?: return null
            val y = av1Front()
            if (fronts != null && y >= 0) fronts[-1] = PictureFront(-1, listOf(0, 0, layout.width, layout.height), y,
                layout.width, layout.height, fixed = true)
            return PlatformImages.decode(png, if (full) 1 else Pictures.displaySample(layout.width, layout.height))
        }
        return Pictures.composeParts(parts, if (full) 1 else Pictures.displaySample(layout.width, layout.height), fronts)
    }

    /**
     * The picture to save at full size: (bytes, extension). A complete picture sent whole is
     * saved as the received WebP itself (exact, small, no decoding: an 8K picture never has
     * to fit in memory); a composed or partial one as PNG at full size, or at display size
     * when that does not fit in memory. null: nothing to save.
     */
    fun savePicture(): Pair<ByteArray, String>? {
        val parts = parts()
        val layout = parts.layout
        if (layout != null && parts.objects.size == 1 && parts.partial.isEmpty() &&
            layout.mode == Pictures.LAYOUT_IMAGE && layout.boxes.size == 1) {
            return parts.objectBytes().values.first() to "webp"
        }
        val png = try { picturePng(full = true) } catch (e: OutOfMemoryError) { picturePng() }
        return if (png.isEmpty()) null else png to "png"
    }

    @Volatile private var closed = false

    /** Frees the core's receiver: its buffers, its partly received picture's state, its
     *  spool files. Call it when the receiver is replaced (each Listen / Open recording
     *  makes a new one). There is no finalize() any more: the GC saw only this small
     *  object and freed the core's tens of MB late, and on Android a finalize() waiting
     *  for the core's lock (a long decode holds it) is killed after 10 s by the system's
     *  finalizer watchdog, taking the app with it. A second close() does nothing. */
    fun close() {
        if (closed) return
        closed = true
        Core.rxFree(handle)
    }
}
