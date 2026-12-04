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
import android.os.IBinder
import android.os.PowerManager

/**
 * Keeps live listening alive while the screen is off or another app is in front.
 *
 * The recording itself stays where it is (the shared RxModel's recorder and decoder threads);
 * this service only tells Android that the app is doing user-visible work with
 * the microphone (a foreground service of type "microphone", with a notification)
 * and holds a partial wake lock so the CPU keeps decoding with the screen off.
 * Without it, Android (Doze, app standby; Android 14+ strictly) may stop the
 * microphone or freeze the process minutes after the screen goes off.
 * Started when listening starts, stopped when it ends (UiHooks.listeningChanged, set by NewUiActivity).
 */
class ListenService : Service() {
    private var wake: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val n = notification()
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(NOTIFICATION_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE)
        } else {
            startForeground(NOTIFICATION_ID, n)
        }
        if (wake == null) {
            val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
            wake = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "phonon:listen").apply {
                setReferenceCounted(false)
                acquire(MAX_LISTEN_MS)          // a time limit, in case stop never comes
            }
        }
        return START_NOT_STICKY                 // killed: do not restart without the app
    }

    override fun onDestroy() {
        wake?.let { if (it.isHeld) it.release() }
        wake = null
        super.onDestroy()
    }

    private fun notification(): Notification {
        val open = PendingIntent.getActivity(this, 0,
            Intent(this, NewUiActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE)
        val b = if (Build.VERSION.SDK_INT >= 26) {
            val nm = getSystemService(NotificationManager::class.java)
            nm.createNotificationChannel(NotificationChannel(CHANNEL, "Listening",
                NotificationManager.IMPORTANCE_LOW))   // no sound: it is a listening app
            Notification.Builder(this, CHANNEL)
        } else {
            @Suppress("DEPRECATION") Notification.Builder(this)
        }
        return b.setContentTitle("Phonon")
            .setContentText("Listening for pictures")
            .setSmallIcon(R.drawable.ic_notify)   // the small QPSK mark (docs/design/icon)
            .setContentIntent(open)
            .setOngoing(true)
            .build()
    }

    companion object {
        private const val CHANNEL = "listen"
        private const val NOTIFICATION_ID = 1
        private const val MAX_LISTEN_MS = 12L * 3600 * 1000

        fun start(context: Context) {
            val i = Intent(context, ListenService::class.java)
            if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(i) else context.startService(i)
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, ListenService::class.java))
        }
    }
}
