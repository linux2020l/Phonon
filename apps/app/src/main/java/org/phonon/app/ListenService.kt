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
import org.phonon.ui.RxModel
import org.phonon.ui.tr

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
 * Its notification says how long it listens and what came last, and has a Stop button.
 */
class ListenService : Service() {
    private var wake: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // the notification's buttons, and its swipe
        if (intent?.action != null) {
            when (intent.action) {
                ACTION_STOP -> RxModel.stop()
                ACTION_KEEP -> RxModel.keepListening()
                // Android 14+ lets the user swipe away even an ongoing notification: it comes
                // back while the microphone is on (the author forgot a listening for a night)
                ACTION_SWIPED -> refresh(this)
            }
            if (!RxModel.listening) stopSelf()      // a button of a listening already over
            return START_NOT_STICKY
        }
        startedAt = System.currentTimeMillis()
        getSystemService(NotificationManager::class.java).cancel(STOPPED_ID)
        val n = notification(this)
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(NOTIFICATION_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE)
        } else {
            startForeground(NOTIFICATION_ID, n)
        }
        if (!RxModel.listening) {               // it ended before this service was up (see stop)
            stopSelf()
            return START_NOT_STICKY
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

    /** The app swiped away from the recent apps: the user closed it, so it stops listening
     *  (the Home button and the screen off do not come here: listening goes on). */
    override fun onTaskRemoved(rootIntent: Intent?) {
        RxModel.stop()
    }

    override fun onDestroy() {
        startedAt = 0L
        wake?.let { if (it.isHeld) it.release() }
        wake = null
        super.onDestroy()
    }

    companion object {
        private const val CHANNEL = "listen"
        private const val NOTIFICATION_ID = 1
        private const val STOPPED_ID = 2
        private const val MAX_LISTEN_MS = 12L * 3600 * 1000
        private const val ACTION_STOP = "org.phonon.app.STOP"
        private const val ACTION_KEEP = "org.phonon.app.KEEP"
        private const val ACTION_SWIPED = "org.phonon.app.SWIPED"

        /** When this listening began (the notification counts from it); 0: the service is not running. */
        @Volatile private var startedAt = 0L

        fun start(context: Context) {
            val i = Intent(context, ListenService::class.java)
            if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(i) else context.startService(i)
        }

        /** Not up yet (a microphone that fails at once): stopped now, Android would close the app, "did
         *  not then call startForeground"; it finds out by itself that nothing listens. */
        fun stop(context: Context) {
            if (startedAt == 0L) return
            startedAt = 0L
            context.stopService(Intent(context, ListenService::class.java))
        }

        /** Shows the notification again with what is true now (nothing while not listening). */
        fun refresh(context: Context) {
            if (startedAt == 0L || !RxModel.listening) return
            context.getSystemService(NotificationManager::class.java).notify(NOTIFICATION_ID, notification(context))
        }

        /** Listening ended by itself: an ordinary notification that says why. */
        fun sayStopped(context: Context, why: String) {
            context.getSystemService(NotificationManager::class.java).notify(STOPPED_ID,
                builder(context).setContentText(why).setAutoCancel(true).build())
        }

        private fun notification(context: Context): Notification {
            val b = builder(context)
                .setContentTitle("Phonon · " + tr("Listening"))
                .setContentText(RxModel.listenNote)
                .setWhen(startedAt).setShowWhen(true).setUsesChronometer(true)   // how long, counted by the system
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .setDeleteIntent(action(context, ACTION_SWIPED))
            if (RxModel.stopsSoon) b.addAction(button(context, tr("Keep listening"), ACTION_KEEP))
            b.addAction(button(context, tr("Stop"), ACTION_STOP))
            // at once (Android 12+ may wait 10 s before it shows a service's notification)
            if (Build.VERSION.SDK_INT >= 31) b.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
            return b.build()
        }

        private fun builder(context: Context): Notification.Builder {
            val open = PendingIntent.getActivity(context, 0,
                Intent(context, NewUiActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_IMMUTABLE)
            val b = if (Build.VERSION.SDK_INT >= 26) {
                context.getSystemService(NotificationManager::class.java).createNotificationChannel(
                    NotificationChannel(CHANNEL, "Listening", NotificationManager.IMPORTANCE_LOW))   // no sound: it is a listening app
                Notification.Builder(context, CHANNEL)
            } else {
                @Suppress("DEPRECATION") Notification.Builder(context)
            }
            return b.setContentTitle("Phonon").setSmallIcon(R.drawable.ic_notify)   // the small QPSK mark (docs/design/icon)
                .setContentIntent(open)
        }

        private fun action(context: Context, action: String): PendingIntent = PendingIntent.getService(context, 0,
            Intent(context, ListenService::class.java).setAction(action), PendingIntent.FLAG_IMMUTABLE)

        private fun button(context: Context, text: String, action: String): Notification.Action =
            Notification.Action.Builder(null as android.graphics.drawable.Icon?, text, action(context, action)).build()
    }
}
