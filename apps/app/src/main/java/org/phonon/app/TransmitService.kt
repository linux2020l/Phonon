package org.phonon.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import org.phonon.ui.Notices
import org.phonon.ui.tr

/**
 * Keeps a transmission going while the screen is off or another app is in front (ROADMAP 1
 * item 2), the way ListenService keeps listening.
 *
 * The audio itself stays where it is (TxModel's player, TxQueue's thread); this service tells
 * Android that the app plays something the user started (a foreground service of type
 * "mediaPlayback", which Android 15 does not limit in time) and holds a partial wake lock so
 * the CPU keeps feeding the speaker. Without it, Android may freeze the app minutes after the
 * screen goes off, in the middle of a transmission (a queue of 50 files, an 8K picture on
 * air-1024qam: ~33 min).
 * Started when something goes on air, stopped when nothing is (UiHooks.sendingChanged, set by
 * NewUiActivity). Its notification says what is sent, file n of m, how far (a bar), and has a
 * Stop button; it is refreshed once a second (Android drops faster updates anyway).
 */
class TransmitService : Service() {
    private var wake: PowerManager.WakeLock? = null
    private val main = Handler(Looper.getMainLooper())
    /** Once a second: the notification again, or the end when nothing is on air any more. */
    private val tick = object : Runnable {
        override fun run() {
            val s = Notices.sending() ?: return stopSelf()
            getSystemService(NotificationManager::class.java).notify(NOTIFICATION_ID, notification(this@TransmitService, s))
            main.postDelayed(this, 1000)
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {          // the notification's button
            Notices.stopSending()
            return START_NOT_STICKY
        }
        val n = notification(this, Notices.sending() ?: Notices.Sending(tr("Sending"), "", -1.0))
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(NOTIFICATION_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
        } else {
            startForeground(NOTIFICATION_ID, n)
        }
        if (Notices.sending() == null) {        // it ended before this service was up (see stop)
            stopSelf()
            return START_NOT_STICKY
        }
        up = true
        if (wake == null) {
            val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
            wake = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "phonon:transmit").apply {
                setReferenceCounted(false)
                acquire(MAX_SEND_MS)            // a time limit, in case the end never comes
            }
        }
        main.removeCallbacks(tick)
        main.postDelayed(tick, 1000)
        return START_NOT_STICKY                 // killed: do not restart without the app
    }

    override fun onDestroy() {
        up = false
        main.removeCallbacks(tick)
        wake?.let { if (it.isHeld) it.release() }
        wake = null
        super.onDestroy()
    }

    companion object {
        private const val CHANNEL = "transmit"
        private const val NOTIFICATION_ID = 3   // (1, 2: ListenService; 4: ReceivedNotice)
        private const val MAX_SEND_MS = 12L * 3600 * 1000
        private const val ACTION_STOP = "org.phonon.app.STOP_SENDING"

        fun start(context: Context) {
            val i = Intent(context, TransmitService::class.java)
            if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(i) else context.startService(i)
        }

        /** The service runs in the foreground (all of this on the UI thread). */
        private var up = false

        /** Not up yet (an output that fails at once): stopped now, Android would close the app, "did not
         *  then call startForeground"; it finds out by itself that nothing is on air. */
        fun stop(context: Context) {
            if (!up) return
            up = false
            context.stopService(Intent(context, TransmitService::class.java))
        }

        private fun notification(context: Context, s: Notices.Sending): Notification {
            val open = PendingIntent.getActivity(context, 0,
                Intent(context, NewUiActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_IMMUTABLE)
            val b = if (Build.VERSION.SDK_INT >= 26) {
                context.getSystemService(NotificationManager::class.java).createNotificationChannel(
                    NotificationChannel(CHANNEL, "Transmitting", NotificationManager.IMPORTANCE_LOW))   // no sound: the speaker is busy
                Notification.Builder(context, CHANNEL)
            } else {
                @Suppress("DEPRECATION") Notification.Builder(context)
            }
            b.setSmallIcon(R.drawable.ic_notify).setContentIntent(open)
                .setContentTitle("Phonon · " + s.title).setContentText(s.text)
                .setOngoing(true).setOnlyAlertOnce(true)
                // a bar of 1000 steps; moving stripes while the share is not known
                .setProgress(1000, (s.fraction.coerceAtLeast(0.0) * 1000).toInt(), s.fraction < 0)
                .addAction(Notification.Action.Builder(null as android.graphics.drawable.Icon?, tr("Stop"),
                    PendingIntent.getService(context, 0, Intent(context, TransmitService::class.java).setAction(ACTION_STOP),
                        PendingIntent.FLAG_IMMUTABLE)).build())
            if (Build.VERSION.SDK_INT >= 31) b.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
            return b.build()
        }
    }
}
