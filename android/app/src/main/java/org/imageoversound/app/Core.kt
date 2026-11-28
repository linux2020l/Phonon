package org.imageoversound.app

import org.json.JSONArray
import org.json.JSONObject

/**
 * The protocol: the Rust core (../core, crate imgsound-jni, libimgsound_jni.so in the
 * APK). Every call takes a moment (signals are built and decoded here), so call these
 * from a background thread or Dispatchers.Default, never from the UI thread.
 *
 * The calls are those of the former Python bridge (android_bridge.py), with the same
 * names and the same JSON: [str] / [bytes] take the arguments as they come (numbers,
 * strings, booleans); [strWith] also passes byte arrays (a file, a picture's parts).
 * An error arrives as an exception with the core's message.
 */
object Core {
    init {
        System.loadLibrary("imgsound_jni")
    }

    @JvmStatic private external fun callStr(name: String, args: String, blobs: Array<ByteArray>?): String
    @JvmStatic private external fun callBytes(name: String, args: String, blobs: Array<ByteArray>?): ByteArray
    @JvmStatic external fun rxNew(): Long
    @JvmStatic external fun rxFree(handle: Long)
    @JvmStatic external fun rxFeed(handle: Long, pcm: ByteArray, listener: RxListener?)
    @JvmStatic external fun rxFeedWav(handle: Long, wav: ByteArray, listener: RxListener?)
    @JvmStatic external fun rxFlush(handle: Long, listener: RxListener?)
    @JvmStatic external fun rxCallStr(handle: Long, name: String, args: String): String
    @JvmStatic external fun rxCallBytes(handle: Long, name: String, args: String): ByteArray

    /** The arguments as the JSON array the core reads (null -> JSON null). */
    fun json(args: Array<out Any?>): String =
        JSONArray().apply { args.forEach { put(it ?: JSONObject.NULL) } }.toString()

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
 * One receive session on the core (the former android_bridge.Receiver): feed it audio,
 * its events go to [listener]; the listener may call back (fileInfo, picturePng).
 * Unfinished pictures are kept by the core between sessions (a later transmission
 * completes them).
 */
class CoreReceiver(private val listener: RxListener) {
    private val handle = Core.rxNew()

    /** 16-bit mono PCM, little endian (AudioRecord). */
    fun feedPcm16(pcm: ByteArray) = Core.rxFeed(handle, pcm, listener)

    /** A whole WAV file (any rate, mono or stereo): fed in 100 ms pieces, then flushed. */
    fun feedWav(wav: ByteArray) = Core.rxFeedWav(handle, wav, listener)

    fun flush() = Core.rxFlush(handle, listener)

    val receiving: Boolean get() = Core.rxCallStr(handle, "receiving", "[]") == "True"

    /** The lamps + SNR bar: JSON (see rx_status). levelDb below -119: not listening. */
    fun statusJson(levelDb: Double): String = Core.rxCallStr(handle, "status_json", Core.json(arrayOf(levelDb)))

    /** A file / message: what is known; complete: opened and saved into [saveDir]. */
    fun fileInfo(saveDir: String, passphrase: String): String =
        Core.rxCallStr(handle, "file_info", Core.json(arrayOf(saveDir, passphrase)))

    fun fileBytes(): ByteArray = Core.rxCallBytes(handle, "file_bytes", "[]")

    /** The picture from what arrived so far, as PNG (empty: nothing to show). */
    fun picturePng(): ByteArray {
        val parts = JSONObject(Core.rxCallStr(handle, "parts", "[]"))
        val bmp = if (parts.getBoolean("file")) {
            if (parts.getBoolean("file_image")) Pictures.decode(fileBytes()) else null   // an encrypted / signed picture
        } else Pictures.composeParts(parts)
        return bmp?.let { Pictures.png(it) } ?: ByteArray(0)
    }

    fun close() = Core.rxFree(handle)

    protected fun finalize() = close()
}
