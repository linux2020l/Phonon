package org.phonon.app

import android.annotation.SuppressLint
import android.app.Activity
import android.graphics.ImageFormat
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.media.Image
import android.media.ImageReader
import android.os.Handler
import android.os.HandlerThread
import org.phonon.ui.tr
import kotlin.math.abs

/** The back camera (else any) through Camera2: only its newest picture is kept, made small when it is asked for. */
class PhoneCamera private constructor(private val screen: Activity, manager: CameraManager, id: String, held: Int) : LiveCamera {
    private val turn: Int                       // quarter turns clockwise to stand upright
    private val reader: ImageReader
    private val own = HandlerThread("phone-camera").apply { start() }
    private val handler = Handler(own.looper)
    private val lock = Any()
    private var now: Image? = null
    private var made: ByteArray? = null
    private var closed = false
    private var device: CameraDevice? = null
    @Volatile override var error: String? = null
        private set
    override val width: Int
    override val height: Int

    init {
        val c = manager.getCameraCharacteristics(id)
        val front = c.get(CameraCharacteristics.LENS_FACING) == CameraCharacteristics.LENS_FACING_FRONT
        val sensor = c.get(CameraCharacteristics.SENSOR_ORIENTATION) ?: 90
        turn = ((if (front) sensor + held else sensor - held + 360) % 360) / 90
        val sizes = c.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)?.getOutputSizes(ImageFormat.YUV_420_888).orEmpty()
        // 16:9 near 640 x 360: four points a side are left for each pixel sent, and no more is read
        val s = sizes.filter { it.height >= 288 }.minByOrNull { abs(it.width * 9 - it.height * 16) * 10L / it.height + abs(it.height - 360) / 10 }
            ?: sizes.maxByOrNull { it.height } ?: throw IllegalStateException(tr("This device has no camera"))
        width = if (turn % 2 == 1) s.height else s.width
        height = if (turn % 2 == 1) s.width else s.height
        // (one held here, one on its way, two for the camera to go on with)
        reader = ImageReader.newInstance(s.width, s.height, ImageFormat.YUV_420_888, 4)
        reader.setOnImageAvailableListener({ r ->
            synchronized(lock) {
                val i = if (closed) null else runCatching { r.acquireLatestImage() }.getOrNull()
                if (i != null) { now?.close(); now = i; made = null }
            }
        }, handler)
    }

    override fun frame(w: Int, h: Int): ByteArray? = synchronized(lock) {
        made ?: now?.let { smallRgb(it, w, h, turn, camera = true) }?.also { made = it }
    }

    override fun close() {
        synchronized(lock) {
            if (closed) return
            closed = true
            now?.close()
            now = null
        }
        awake(false)
        device?.close()
        reader.close()
        own.quitSafely()
    }

    /** (the screen gone dark would take the camera away) */
    private fun awake(on: Boolean) = screen.runOnUiThread {
        val flag = android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
        if (on) screen.window.addFlags(flag) else screen.window.clearFlags(flag)
    }

    private fun failed(why: String) { if (error == null) error = why }

    @SuppressLint("MissingPermission")          // (open: asked for before)
    private fun begin(manager: CameraManager, id: String, done: (LiveCamera?, String) -> Unit) {
        var told = false
        fun tell(why: String?) {
            if (why != null) failed(why)
            if (told) return
            told = true
            if (why == null) { awake(true); done(this, "") } else { close(); done(null, why) }
        }
        val gone = tr("The camera was taken by another app, or this one left the screen")
        manager.openCamera(id, object : CameraDevice.StateCallback() {
            override fun onOpened(d: CameraDevice) {
                device = d
                runCatching {
                    @Suppress("DEPRECATION")        // (its successor needs API 28)
                    d.createCaptureSession(listOf(reader.surface), object : CameraCaptureSession.StateCallback() {
                        override fun onConfigured(s: CameraCaptureSession) {
                            val r = d.createCaptureRequest(CameraDevice.TEMPLATE_RECORD).apply { addTarget(reader.surface) }
                            runCatching { s.setRepeatingRequest(r.build(), null, handler) }.fold({ tell(null) }, { tell(it.message ?: "$it") })
                        }
                        override fun onConfigureFailed(s: CameraCaptureSession) = tell(gone)
                    }, handler)
                }.onFailure { tell(it.message ?: "$it") }
            }
            override fun onDisconnected(d: CameraDevice) { d.close(); tell(gone) }
            override fun onError(d: CameraDevice, code: Int) { d.close(); tell("$gone ($code)") }
        }, handler)
    }

    companion object {
        /** [done]: the camera while it films, or why it does not (any thread). */
        fun open(a: Activity, done: (LiveCamera?, String) -> Unit) {
            try {
                val m = a.getSystemService(CameraManager::class.java)
                val ids = m.cameraIdList
                val id = ids.firstOrNull { m.getCameraCharacteristics(it).get(CameraCharacteristics.LENS_FACING) == CameraCharacteristics.LENS_FACING_BACK }
                    ?: ids.firstOrNull() ?: return done(null, tr("This device has no camera"))
                @Suppress("DEPRECATION")            // (Activity.display needs API 30)
                val held = a.windowManager.defaultDisplay.rotation * 90
                PhoneCamera(a, m, id, held).begin(m, id, done)
            } catch (e: Exception) {
                done(null, e.message ?: e.toString())
            }
        }
    }
}
