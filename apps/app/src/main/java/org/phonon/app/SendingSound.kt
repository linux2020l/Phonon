package org.phonon.app

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Build
import androidx.core.content.ContextCompat
import org.phonon.ui.Notices
import org.phonon.ui.SettingsStore
import org.phonon.ui.tr

/**
 * The phone's sound while something is on air (NewUiActivity, UiHooks.sendingChanged), both on the UI thread.
 *
 * - Audio focus, "exclusive": Android then plays no notification sounds, and a music player pauses until the
 *   end. A message tone used to be mixed into the transmission.
 * - A call, or a player the user starts meanwhile, takes the focus: sending goes on, and the screen says that a
 *   part may be lost (the author, 2026-12-23: only a pulled-out cable stops it). A call mutes it until it ends;
 *   the repair packets fill such a hole, a pause in the signal would not be shorter.
 * - The cable or the Bluetooth output goes away: sending stops. The rest used to play from the phone's own speaker.
 */
object SendingSound {
    private var focus: AudioFocusRequest? = null
    private var unplugged: BroadcastReceiver? = null

    fun begin(context: Context) {
        end(context)
        if (Build.VERSION.SDK_INT >= 26) {
            val r = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_EXCLUSIVE)
                .setAudioAttributes(AudioAttributes.Builder()          // (as the Player's track)
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
                // else Android turns OUR level down under a navigator's voice, without a word
                .setWillPauseWhenDucked(true)
                .setOnAudioFocusChangeListener { change ->
                    AppLog.event("send: audio focus $change")
                    if (change < 0) Notices.whileSending(tr("A call or another app uses the sound: a part of the transmission may be lost"))
                }.build()
            val got = context.getSystemService(AudioManager::class.java).requestAudioFocus(r)
            // (refused, for example during a call: it is sent as before)
            if (got != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) AppLog.event("send: no audio focus ($got)")
            focus = r
        }
        unplugged = object : BroadcastReceiver() {
            override fun onReceive(c: Context, i: Intent) {
                // the phone's own speaker was chosen: headphones pulled out change nothing
                if (SettingsStore.current.outputDevice.startsWith("speaker")) return
                AppLog.event("send: the output was unplugged")
                Notices.stopSending(tr("The output was unplugged: sending stopped"))
            }
        }.also {
            ContextCompat.registerReceiver(context, it, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
                ContextCompat.RECEIVER_NOT_EXPORTED)
        }
    }

    fun end(context: Context) {
        val am = context.getSystemService(AudioManager::class.java)
        focus?.let { if (Build.VERSION.SDK_INT >= 26) am.abandonAudioFocusRequest(it) }
        focus = null
        unplugged?.let { runCatching { context.unregisterReceiver(it) } }
        unplugged = null
    }
}
