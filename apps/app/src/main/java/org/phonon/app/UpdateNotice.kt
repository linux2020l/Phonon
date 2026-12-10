package org.phonon.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build

/**
 * "Phonon X is available" (UpdateCheck, DECISIONS I9): one quiet notification (no sound: it
 * is not urgent) whose tap opens the release page in the browser. The URL comes from
 * UpdateCheck.parse, which keeps it under the project's releases.
 */
object UpdateNotice {
    private const val CHANNEL = "updates"
    private const val NOTIFICATION_ID = 5

    fun post(context: Context, title: String, text: String, url: String) {
        val nm = context.getSystemService(NotificationManager::class.java)
        val open = PendingIntent.getActivity(context, 2,
            Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val b = if (Build.VERSION.SDK_INT >= 26) {
            nm.createNotificationChannel(NotificationChannel(CHANNEL, "Updates", NotificationManager.IMPORTANCE_LOW))
            Notification.Builder(context, CHANNEL)
        } else {
            @Suppress("DEPRECATION") Notification.Builder(context)
        }
        nm.notify(NOTIFICATION_ID, b.setSmallIcon(R.drawable.ic_notify).setContentTitle(title)
            .setContentText(text).setContentIntent(open).setAutoCancel(true).build())
    }
}
