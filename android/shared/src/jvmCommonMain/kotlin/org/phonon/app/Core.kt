package org.phonon.app

import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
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
    fun json(args: Array<out Any?>): String = buildJsonArray {
        for (a in args) add(
            when (a) {
                null -> JsonNull
                is JsonElement -> a
                is Number -> JsonPrimitive(a)
                is Boolean -> JsonPrimitive(a)
                else -> JsonPrimitive(a.toString())
            })
    }.toString()

    fun str(name: String, vararg args: Any?): String = callStr(name, json(args), null)

    fun strWith(name: String, blobs: Array<ByteArray>, vararg args: Any?): String =
        callStr(name, json(args), blobs)

    /** A call whose result does not matter. */
    fun call(name: String, vararg args: Any?) {
        callStr(name, json(args), null)
    }

    fun bytes(name: String, vararg args: Any?): ByteArray = callBytes(name, json(args), null)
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
    private val handle = Core.rxNew()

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

    /** The lamps + SNR bar + progress line: JSON (see rx_status). levelDb below -119: not listening. */
    fun statusJson(levelDb: Double): String = Core.rxCallStr(handle, "status_json", Core.json(arrayOf(levelDb)))

    /** A file / message: what is known; complete: opened and saved into [saveDir]. */
    fun fileInfo(saveDir: String, passphrase: String): String =
        Core.rxCallStr(handle, "file_info", Core.json(arrayOf(saveDir, passphrase)))

    fun fileBytes(): ByteArray = Core.rxCallBytes(handle, "file_bytes", "[]")

    /** The classic SSTV picture being received (or the last one) as PNG; empty: none. */
    fun sstvPng(): ByteArray = Core.rxCallBytes(handle, "sstv_png", "[]")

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
    fun picturePixels(full: Boolean = false): Pixels? {
        val parts = Core.rxCallStr(handle, "parts", "[]")
        val json = kotlinx.serialization.json.Json.parseToJsonElement(parts) as kotlinx.serialization.json.JsonObject
        fun flag(k: String) = (json[k] as? kotlinx.serialization.json.JsonPrimitive)?.content == "true"
        val pic = if (flag("file")) {
            if (flag("file_image")) {                   // an encrypted / signed picture
                val data = fileBytes()
                val (w, h) = PlatformImages.bounds(data) ?: return null
                PlatformImages.decode(data, if (full) 1 else Pictures.displaySample(w, h))
            } else null
        } else {
            val layout = json["layout"] as? kotlinx.serialization.json.JsonObject ?: return null
            fun int(k: String) = (layout[k] as kotlinx.serialization.json.JsonPrimitive).content.toInt()
            Pictures.composeParts(parts, if (full) 1 else Pictures.displaySample(int("width"), int("height")))
        }
        return pic
    }

    /**
     * The picture to save at full size: (bytes, extension). A complete picture sent whole is
     * saved as the received WebP itself (exact, small, no decoding: an 8K picture never has
     * to fit in memory); a composed or partial one as PNG at full size, or at display size
     * when that does not fit in memory. null: nothing to save.
     */
    fun savePicture(): Pair<ByteArray, String>? {
        val parts = Core.rxCallStr(handle, "parts", "[]")
        val json = kotlinx.serialization.json.Json.parseToJsonElement(parts) as kotlinx.serialization.json.JsonObject
        val layout = json["layout"] as? kotlinx.serialization.json.JsonObject
        val objects = json["objects"] as? kotlinx.serialization.json.JsonObject
        val partial = json["partial"] as? kotlinx.serialization.json.JsonObject
        if (layout != null && objects != null && objects.size == 1 && (partial?.isEmpty() != false) &&
            (layout["mode"] as kotlinx.serialization.json.JsonPrimitive).content.toInt() == 1 &&
            (layout["boxes"] as kotlinx.serialization.json.JsonArray).size == 1) {
            @OptIn(kotlin.io.encoding.ExperimentalEncodingApi::class)
            val webp = kotlin.io.encoding.Base64.decode((objects.values.first() as kotlinx.serialization.json.JsonPrimitive).content)
            return webp to "webp"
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
