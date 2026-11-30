package org.phonon.app

import android.Manifest
import android.content.pm.PackageManager
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.ui.Modifier
import androidx.core.content.ContextCompat
import kotlin.concurrent.thread
import org.phonon.ui.PhononMain
import org.phonon.ui.UiHooks

/**
 * The new UI (android/shared, org.phonon.ui.PhononMain): the same screens as the PC app.
 * Its state lives outside this Activity (SettingsStore, RxModel), so a turn of the phone
 * keeps listening. This shell only gives the shared code what Android must do itself:
 * the microphone permission, the foreground service that keeps listening alive with the
 * screen off, and the file picker.
 */
class NewUiActivity : ComponentActivity() {
    private var micAnswer: ((Boolean) -> Unit)? = null
    private val askMic = registerForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        micAnswer?.invoke(ok)
        micAnswer = null
    }
    private var picked: ((ByteArray?, String?) -> Unit)? = null
    private val pickFile = registerForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        val cb = picked ?: return@registerForActivityResult
        picked = null
        if (uri == null) cb(null, null) else thread {
            val name = runCatching {
                contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)
                    ?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
            }.getOrNull() ?: uri.lastPathSegment
            cb(runCatching { contentResolver.openInputStream(uri)?.use { it.readBytes() } }.getOrNull(), name)
        }
    }

    private var streamPicked: ((java.io.InputStream?, String?, Long) -> Unit)? = null
    /** A file as a stream (a recording: never read whole, P6), with its name and size. */
    private val pickStream = registerForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        val cb = streamPicked ?: return@registerForActivityResult
        streamPicked = null
        if (uri == null) cb(null, null, -1L) else thread {
            var name: String? = null
            var size = -1L
            runCatching {
                contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME,
                                                   android.provider.OpenableColumns.SIZE), null, null, null)?.use { c ->
                    if (c.moveToFirst()) {
                        name = c.getString(0)
                        if (!c.isNull(1)) size = c.getLong(1)
                    }
                }
            }
            cb(runCatching { contentResolver.openInputStream(uri) }.getOrNull(), name ?: uri.lastPathSegment, size)
        }
    }

    private var toSave: Triple<ByteArray, (String) -> Unit, String>? = null
    private val saveDoc = registerForActivityResult(ActivityResultContracts.CreateDocument("*/*")) { uri ->
        val (bytes, done, _) = toSave ?: return@registerForActivityResult
        toSave = null
        if (uri == null) done("Not saved") else thread {
            done(runCatching { contentResolver.openOutputStream(uri)?.use { it.write(bytes) }; "Saved" }
                .getOrElse { "Not saved: ${it.message}" })
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        AppContext.context = applicationContext
        val app = applicationContext
        UiHooks.requestMic = { answer ->
            if (ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED)
                answer(true)
            else { micAnswer = answer; askMic.launch(Manifest.permission.RECORD_AUDIO) }
        }
        UiHooks.listeningChanged = { on -> if (on) ListenService.start(app) else ListenService.stop(app) }
        UiHooks.openFile = { mime, cb -> picked = cb; pickFile.launch(mime) }
        UiHooks.openStream = { mime, cb -> streamPicked = cb; pickStream.launch(mime) }
        UiHooks.saveFile = { name, mime, bytes, done -> toSave = Triple(bytes, done, mime); saveDoc.launch(name) }
        val voiceRec = VoiceRecorder(app)
        UiHooks.voiceStart = { voiceRec.start() }
        UiHooks.voiceStop = {
            val secs = voiceRec.stop()
            voiceRec.file.takeIf { it.length() > 0 }?.readBytes() to secs
        }
        UiHooks.playAudio = { path -> runCatching { VoicePlayer.play(path) } }
        UiHooks.testCard = { runCatching { assets.open("test_card.png").use { it.readBytes() } }.getOrNull() }
        UiHooks.asset = { n -> runCatching { assets.open(n).use { it.readBytes() } }.getOrNull() }
        enableEdgeToEdge()
        val about = runCatching { Core.str("about") }.getOrElse { "Phonon (core not loaded: ${it.message})" }
        setContent {
            Box(Modifier.windowInsetsPadding(WindowInsets.safeDrawing)) { PhononMain(about) }
        }
    }
}
