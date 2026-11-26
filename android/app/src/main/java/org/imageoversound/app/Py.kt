package org.imageoversound.app

import com.chaquo.python.PyObject
import com.chaquo.python.Python

/**
 * Access to the Python side (app/src/main/python/android_bridge.py, which uses
 * the imgsound package from ../python). Every call can take a while (the
 * protocol runs in Python), so call these from a background thread or a
 * coroutine on Dispatchers.Default, never from the UI thread.
 */
object Py {
    private val bridge: PyObject by lazy { Python.getInstance().getModule("android_bridge") }

    // callAttr returns null (a Java null, not PyObject) when the Python function returns
    // None (set_home): calling toString() on it was a NullPointerException at start.
    fun str(name: String, vararg args: Any?): String = bridge.callAttr(name, *args)?.toString() ?: ""

    /** A Python function whose result does not matter (it may return None). */
    fun call(name: String, vararg args: Any?) {
        bridge.callAttr(name, *args)
    }

    fun bytes(name: String, vararg args: Any?): ByteArray =
        bridge.callAttr(name, *args).toJava(ByteArray::class.java)

    /** A Python android_bridge.Receiver that reports to [listener]; with
     *  [recordPath], everything it is fed live is also saved there as a WAV. */
    fun receiver(listener: RxListener, recordPath: String? = null): PyObject =
        bridge.callAttr("Receiver", listener, recordPath)
}

/** Called by the Python receiver (from the thread that feeds it) for every event. */
interface RxListener {
    fun onEvent(kind: String, json: String)
}
