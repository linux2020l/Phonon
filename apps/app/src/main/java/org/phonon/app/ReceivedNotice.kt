package org.phonon.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.os.Build
import org.phonon.ui.Notices

/**
 * One notification for everything received while the app was not in front (Notices.unseen;
 * ROADMAP 1 item 2): "Received: 3", the counts by kind, one line per item; a single picture
 * shows itself. It sounds (the author, 2026-12-05: that is what it is for), once per new
 * reception. Tapping it opens Receive; the app coming to the front clears it.
 * The lock screen shows only "Phonon · Received: N" (the names may be private).
 */
object ReceivedNotice {
    private const val CHANNEL = "received"
    private const val NOTIFICATION_ID = 4
    /** NewUiActivity opens this screen when started with it (the notification's tap). */
    const val EXTRA_SCREEN = "org.phonon.app.SCREEN"

    /** One worker thread for the app's life (not the Activity's: listening outlives it), so
     *  the notifications come in the order of the receptions. */
    private val worker = java.util.concurrent.Executors.newSingleThreadExecutor { r -> Thread(r, "notify").apply { isDaemon = true } }

    /** From the UI thread: [update] on the worker. */
    fun post(context: Context, items: List<Notices.Got>) { worker.execute { runCatching { update(context, items) }.onFailure { android.util.Log.w("phonon", "received notification", it) } } }

    /** Shows [items] (Notices.unseen, copied on the UI thread); none: the notification goes.
     *  Off the UI thread: a picture is read and made small here. */
    fun update(context: Context, items: List<Notices.Got>) {
        val nm = context.getSystemService(NotificationManager::class.java)
        val s = Notices.summary(items) ?: return nm.cancel(NOTIFICATION_ID)
        val from = Notices.partner(items)
        val open = PendingIntent.getActivity(context, 1,
            Intent(context, NewUiActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
                .putExtra(EXTRA_SCREEN, if (from == null) "receive" else "talk:$from"),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val b = builder(context).setContentTitle(from ?: ("Phonon · " + s.title)).setContentText(if (from == null) s.kinds else Notices.inChat(items.first()))
            .setContentIntent(open).setAutoCancel(true)
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setPublicVersion(builder(context).setContentTitle("Phonon · " + s.title).build())
        val one = items.singleOrNull()
        val picture = one?.takeIf { it.kind == "Picture" }?.path?.let(::thumbnail)
        if (picture != null) {
            b.setContentText(if (from == null) s.lines.first() else Notices.inChat(one)).setLargeIcon(picture)
                .setStyle(Notification.BigPictureStyle().bigPicture(picture))
        } else if (from != null) {
            // (one partner's: as a messenger shows it, the words themselves, the newest at the end)
            b.setStyle(if (one != null) Notification.BigTextStyle().bigText(one.text.ifEmpty { Notices.inChat(one) })
                else Notification.InboxStyle().also { box -> items.take(6).reversed().forEach { box.addLine(Notices.inChat(it)) } })
        } else {
            val inbox = Notification.InboxStyle().setSummaryText(s.kinds)
            s.lines.take(6).forEach { inbox.addLine(it) }     // Android shows at most ~6 lines
            b.setStyle(inbox)
        }
        nm.notify(NOTIFICATION_ID, b.build())
    }

    /** The saved picture made small (a 4K one whole would be ~50 MB as a bitmap). */
    private fun thumbnail(path: String): android.graphics.Bitmap? = runCatching {
        val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(path, size)
        var sample = 1
        while (maxOf(size.outWidth, size.outHeight) / (sample * 2) >= 512) sample *= 2
        BitmapFactory.decodeFile(path, BitmapFactory.Options().apply { inSampleSize = sample })
    }.getOrNull()

    private fun builder(context: Context): Notification.Builder {
        val b = if (Build.VERSION.SDK_INT >= 26) {
            context.getSystemService(NotificationManager::class.java).createNotificationChannel(
                NotificationChannel(CHANNEL, "Received", NotificationManager.IMPORTANCE_DEFAULT))   // with the system's sound
            Notification.Builder(context, CHANNEL)
        } else {
            @Suppress("DEPRECATION") Notification.Builder(context)
        }
        return b.setSmallIcon(R.drawable.ic_notify)
    }
}
