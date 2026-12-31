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
import androidx.compose.ui.graphics.toArgb
import androidx.core.content.ContextCompat
import kotlin.concurrent.thread
import org.phonon.ui.Incoming
import org.phonon.ui.AppNav
import org.phonon.ui.IncomingContent
import org.phonon.ui.Notices
import org.phonon.ui.Screen
import org.phonon.ui.PhononMain
import org.phonon.ui.UiHooks

/**
 * The new UI (apps/shared, org.phonon.ui.PhononMain): the same screens as the PC app.
 * Its state lives outside this Activity (SettingsStore, RxModel), so a turn of the phone
 * keeps listening. This shell only gives the shared code what Android must do itself:
 * the microphone permission, the foreground service that keeps listening alive with the
 * screen off, and the file picker.
 */
class MainActivity : ComponentActivity() {
    /**
     * What waits for the answer of a system window (the file picker, "save as", a permission), and the
     * voice message being recorded. Not in the Activity: Android makes a new one when the phone is turned,
     * or when memory ran short behind that window, and gives the answer to the new one. It knew nothing of
     * the question: a picture picked did not come, "Save as" left an empty file, and a voice message was cut
     * while the old recorder kept the microphone.
     */
    private companion object Waiting {
        var micAnswer: ((Boolean) -> Unit)? = null
        var placeAnswer: ((Boolean) -> Unit)? = null
        var cameraAnswer: ((Boolean) -> Unit)? = null
        var picked: ((ByteArray?, String?) -> Unit)? = null
        var manyPicked: ((List<Incoming.Item>) -> Unit)? = null
        var streamPicked: ((java.io.InputStream?, String?, Long) -> Unit)? = null
        var toSave: Pair<ByteArray, (String) -> Unit>? = null
        val voiceRec by lazy { VoiceRecorder(AppContext.context) }

        /** The window the user looks at. Two can live at once: "Share -> Phonon" may open a second one inside
         *  the other app's task. */
        var front: MainActivity? = null
    }

    private val askMic = registerForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        micAnswer?.invoke(ok)
        micAnswer = null
    }
    private val askCamera = registerForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        cameraAnswer?.invoke(ok)
        cameraAnswer = null
    }
    /** One photo by the phone's own camera app, into one file of ours. The answer needs nothing kept in memory: this
     *  app may be closed behind the camera and started again for it. */
    private val photo get() = java.io.File(appDataDir(), "photo/photo.jpg")
    private val takePhoto = registerForActivityResult(ActivityResultContracts.TakePicture()) { taken ->
        thread {
            val bytes = photo.takeIf { taken && it.length() > 0 }?.let { f -> runCatching { f.readBytes() }.onFailure { AppLog.error("photo", it) }.getOrNull() }
            photo.delete()
            if (bytes != null) org.phonon.ui.TxModel.post {
                org.phonon.ui.IncomingContent.accept(org.phonon.ui.Incoming.Picture(bytes, org.phonon.ui.PhotoTaker.name() + ".jpg"))
            }
        }
    }
    /** (Android asks: exact, approximate, or not at all; approximate will do) */
    private val askPlace = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { got ->
        placeAnswer?.invoke(got.values.any { it })
        placeAnswer = null
    }
    /** Android 13+: without this permission the listening notification stays hidden. */
    private val askNotify = registerForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        if (ok) ListenService.refresh(applicationContext)
    }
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

    /** One or more files (several: the transmit queue); their names and sizes looked up off
     *  the UI thread, the contents read only at their turn. */
    private val pickMany = registerForActivityResult(ActivityResultContracts.GetMultipleContents()) { uris ->
        val cb = manyPicked ?: return@registerForActivityResult
        manyPicked = null
        thread { cb(uris.map(::item)) }
    }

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

    private val saveDoc = registerForActivityResult(ActivityResultContracts.CreateDocument("*/*")) { uri ->
        val (bytes, done) = toSave ?: run {
            // the whole app was closed behind that window, the bytes are gone: no empty file is left
            uri?.let { thread { runCatching { android.provider.DocumentsContract.deleteDocument(contentResolver, it) } } }
            return@registerForActivityResult
        }
        toSave = null
        if (uri == null) done("Not saved") else thread {
            done(runCatching { (contentResolver.openOutputStream(uri) ?: throw java.io.IOException("cannot write there")).use { it.write(bytes) }; "Saved" }
                .getOrElse { "Not saved: ${it.message}" })
        }
    }

    /** A content URI as an incoming item: its display name, size and MIME type from the
     *  system; opened only when it is read. */
    private fun item(uri: android.net.Uri): Incoming.Item {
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
        val mime = runCatching { contentResolver.getType(uri) }.getOrNull()
        return Incoming.Item(name ?: uri.lastPathSegment ?: "file", size, mime) {
            contentResolver.openInputStream(uri) ?: throw java.io.IOException("cannot open $uri")
        }
    }

    /** What the system clipboard holds: files / pictures (content URIs), else text. */
    private fun clipboard(): Incoming? {
        val clip = getSystemService(android.content.ClipboardManager::class.java)?.primaryClip ?: return null
        if (clip.itemCount == 0) return null
        val uris = (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
        if (uris.isNotEmpty()) return Incoming.Files(uris.map(::item))
        val text = clip.getItemAt(0).coerceToText(this)?.toString()
        return if (text.isNullOrBlank()) null else Incoming.Text(text)
    }

    /** "Share -> Phonon" from another app: one file, several (the queue) or text. */
    @Suppress("DEPRECATION")                 // the typed getParcelable* need API 33
    private fun shared(intent: android.content.Intent?) {
        intent ?: return
        val inc = when (intent.action) {
            android.content.Intent.ACTION_SEND -> {
                val uri = intent.getParcelableExtra<android.net.Uri>(android.content.Intent.EXTRA_STREAM)
                if (uri != null) Incoming.Files(listOf(item(uri)))
                else intent.getStringExtra(android.content.Intent.EXTRA_TEXT)?.takeIf { it.isNotBlank() }?.let { Incoming.Text(it) }
            }
            android.content.Intent.ACTION_SEND_MULTIPLE ->
                intent.getParcelableArrayListExtra<android.net.Uri>(android.content.Intent.EXTRA_STREAM)
                    ?.takeIf { it.isNotEmpty() }?.let { l -> Incoming.Files(l.map(::item)) }
            else -> null
        } ?: return
        IncomingContent.accept(inc)
    }

    override fun onNewIntent(intent: android.content.Intent) {
        super.onNewIntent(intent)
        openScreen(intent)
        shared(intent)
    }

    /** The received notification's tap opens Receive. */
    private fun openScreen(intent: android.content.Intent?) {
        // ("receive", or "talk:" and with whom)
        intent?.getStringExtra(ReceivedNotice.EXTRA_SCREEN)?.let { org.phonon.ui.Notices.open(it.removePrefix("talk:").takeIf { n -> n != it }) }
    }

    /** The camera was seen when this window left the screen. */
    private var cameraSeen = false

    /** Android 13+: without this permission the notifications stay hidden. Whatever the answer,
     *  listening and sending go on (Android asks at most twice). */
    private fun askNotifications() {
        if (front !== this) return              // (nobody looks: a window not in front cannot ask)
        if (android.os.Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED)
            askNotify.launch(Manifest.permission.POST_NOTIFICATIONS)
    }

    // in front: what comes in shows on the result card, not as a notification (Notices). A second window's
    // onStop comes after the first one's onStart, so only the one in front may say "away"
    /** Something this window opened stands before it. */
    private var opened = false
    override fun startActivityForResult(intent: android.content.Intent, requestCode: Int, options: Bundle?) {
        opened = true
        super.startActivityForResult(intent, requestCode, options)
    }

    override fun onStart() {
        super.onStart()
        opened = false
        front = this
        bindWindow()
        Notices.frontChanged(true)
        if (cameraSeen) org.phonon.ui.CameraModel.show()
    }
    override fun onStop() {
        // (Android takes the camera from an app that is not seen)
        if (front === this) { front = null; Notices.frontChanged(false); cameraSeen = org.phonon.ui.CameraModel.ready; if (cameraSeen) org.phonon.ui.CameraModel.hide() }
        // (not behind the file picker, the camera or a share, which this window waits for; not when the phone is turned)
        if (front == null && !opened && !isChangingConfigurations && !org.phonon.ui.RxModel.listening && org.phonon.ui.TxModel.speakerFree && org.phonon.ui.LinkModel.view.state == "idle")
            runCatching { AppIcon.apply(applicationContext) }.onFailure { AppLog.error("the icon", it) }
        super.onStop()
    }

    /**
     * What opens a system window belongs to the window in front, bound each time it comes there. Bound once,
     * in onCreate, it stayed with the newest one: after a share's window was closed, "choose a picture" in the
     * first one asked a window already gone, and the app closed.
     */
    private fun bindWindow() {
        val app = applicationContext
        UiHooks.requestMic = { answer ->
            if (ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED)
                answer(true)
            else { micAnswer = answer; askMic.launch(Manifest.permission.RECORD_AUDIO) }
        }
        UiHooks.listeningChanged = { on ->
            if (on) {
                ListenService.start(app)
                askNotifications()
            } else ListenService.stop(app)
        }
        UiHooks.sendingChanged = { on ->
            if (on) {
                SendingSound.begin(app)
                TransmitService.start(app)
                askNotifications()
            } else {
                TransmitService.stop(app)
                SendingSound.end(app)
            }
        }
        // a newer version (UpdateCheck): without the notification permission (Android 13+)
        // it is asked for and the check says "not shown", so the next day's check tries again
        UiHooks.updateFound = { title, text, url ->
            if (android.os.Build.VERSION.SDK_INT >= 33 &&
                ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                askNotifications()
                false
            } else runCatching { UpdateNotice.post(app, title, text, url) }
                .onFailure { android.util.Log.w("phonon", "update notification", it) }.isSuccess
        }
        UiHooks.place = { done ->
            val may = listOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION)
            val go = { ok: Boolean -> if (ok) Whereabouts.once(app, done) else done(null, org.phonon.ui.tr("The app may not know the place")) }
            if (may.any { ContextCompat.checkSelfPermission(this, it) == PackageManager.PERMISSION_GRANTED }) go(true)
            else { placeAnswer = go; askPlace.launch(may.toTypedArray()) }
        }
        UiHooks.camera = if (!packageManager.hasSystemFeature(android.content.pm.PackageManager.FEATURE_CAMERA_ANY)) null else { done ->
            val go = { ok: Boolean -> if (ok) PhoneCamera.open(this, done) else done(null, org.phonon.ui.tr("The app may not use the camera")) }
            if (ContextCompat.checkSelfPermission(this, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) go(true)
            else { cameraAnswer = go; askCamera.launch(Manifest.permission.CAMERA) }
        }
        UiHooks.liveCoder = { PhoneAv1.open(it) }
        // (an app that names the camera among its permissions may ask the camera app only once it has it)
        UiHooks.takePhoto = if (UiHooks.camera == null) null else ({
            val go = { ok: Boolean ->
                if (!ok) org.phonon.ui.TxModel.incomingNote = org.phonon.ui.tr("The app may not use the camera")
                else runCatching {
                    photo.parentFile?.mkdirs()
                    takePhoto.launch(androidx.core.content.FileProvider.getUriForFile(app, "$packageName.report", photo))
                }.onFailure { org.phonon.ui.TxModel.incomingNote = org.phonon.ui.tr("This device has no camera") }
                Unit
            }
            if (ContextCompat.checkSelfPermission(this, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) go(true)
            else { cameraAnswer = go; askCamera.launch(Manifest.permission.CAMERA) }
        })
        UiHooks.showPlace = { p ->
            // (the place twice: the first is where the map goes, the second puts a pin there)
            val uri = android.net.Uri.parse("geo:${p.degrees}?q=${p.degrees}")
            runCatching { startActivity(android.content.Intent(android.content.Intent.ACTION_VIEW, uri)) }.isSuccess
        }
        UiHooks.openFile = { mime, cb -> picked = cb; pickFile.launch(mime) }
        UiHooks.openStream = { mime, cb -> streamPicked = cb; pickStream.launch(mime) }
        UiHooks.openFiles = { mime, cb -> manyPicked = cb; pickMany.launch(mime) }
        UiHooks.saveFile = { name, _, bytes, done -> toSave = bytes to done; saveDoc.launch(name) }
        UiHooks.clipboard = { clipboard() }
        // a bug report's zip to the share sheet (Telegram, mail, Drive, ...); the receiving app
        // may read only this one file, and only through the grant below
        UiHooks.shareFile = { f, mime ->
            val uri = androidx.core.content.FileProvider.getUriForFile(app, "$packageName.report", f)
            val send = android.content.Intent(android.content.Intent.ACTION_SEND).setType(mime)
                .putExtra(android.content.Intent.EXTRA_STREAM, uri)
                .addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION)
            runOnUiThread { startActivity(android.content.Intent.createChooser(send, f.name)) }
            f.name
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        AppContext.context = applicationContext
        CrashReport.install()                 // before anything can fail (appDataDir needs the context)
        val app = applicationContext
        UiHooks.receivedChanged = { ReceivedNotice.post(app, Notices.unseen.toList()) }
        UiHooks.listenNoteChanged = { ListenService.refresh(app) }
        UiHooks.idleStopped = { why -> ListenService.sayStopped(app, why) }
        UiHooks.icon = AppIcon::want
        UiHooks.darkWindow = { dark, look ->
            // behind the system's bars: the app's ground, and their signs to be seen on it
            front?.window?.let { w ->
                w.decorView.setBackgroundColor(look.colors(dark).background.toArgb())
                androidx.core.view.WindowCompat.getInsetsController(w, w.decorView).run { isAppearanceLightStatusBars = !dark; isAppearanceLightNavigationBars = !dark }
            }
        }
        UiHooks.voiceStart = { voiceRec.start() }
        UiHooks.voiceStop = {
            val secs = voiceRec.stop()
            voiceRec.file.takeIf { it.length() > 0 }?.readBytes() to secs
        }
        UiHooks.playAudio = { path -> runCatching { VoicePlayer.play(path) } }
        UiHooks.testCard = { runCatching { assets.open("test_card.png").use { it.readBytes() } }.getOrNull() }
        UiHooks.asset = { n -> runCatching { assets.open(n).use { it.readBytes() } }.getOrNull() }
        UiHooks.saveToGallery = { f -> galleryCopy(f) }
        enableEdgeToEdge()
        val about = runCatching { CoreModems.about() }.getOrElse { "Phonon (core not loaded: ${it.message})" }
        setContent {
            // in an open talk (or the channel's page) "back" goes to the list of talks, not out of the app
            androidx.activity.compose.BackHandler(AppNav.screen == Screen.Link && (org.phonon.ui2.LinkNav.channel || org.phonon.ui.LinkModel.open != null)) {
                if (org.phonon.ui2.LinkNav.channel) org.phonon.ui2.LinkNav.channel = false else org.phonon.ui.LinkModel.open(null)
            }
            Box(Modifier.windowInsetsPadding(WindowInsets.safeDrawing)) { PhononMain(about) }
        }
        // opened by a share (not when the system recreates the Activity: the content is in already)
        openScreen(intent)
        if (savedInstanceState == null) shared(intent)
    }

    /**
     * A stored item copied where the phone's other apps see it (Storage's "Save to
     * gallery"): pictures into Pictures/Phonon, anything else into Download/Phonon, through
     * MediaStore (Android 10+, no storage permission needed). Written as "pending" and shown
     * only once complete; a failed copy is removed. Called off the UI thread.
     */
    private fun galleryCopy(f: java.io.File): String {
        if (android.os.Build.VERSION.SDK_INT < 29)
            throw IllegalStateException(org.phonon.ui.tr("Saving to the gallery needs Android 10 or newer: use Share"))
        val mime = org.phonon.ui.mimeOf(f.name)
        val image = mime.startsWith("image/")
        val folder = (if (image) android.os.Environment.DIRECTORY_PICTURES else android.os.Environment.DIRECTORY_DOWNLOADS) + "/Phonon"
        val values = android.content.ContentValues().apply {
            put(android.provider.MediaStore.MediaColumns.DISPLAY_NAME, f.name)
            put(android.provider.MediaStore.MediaColumns.MIME_TYPE, mime)
            put(android.provider.MediaStore.MediaColumns.RELATIVE_PATH, folder)
            put(android.provider.MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val vol = android.provider.MediaStore.VOLUME_EXTERNAL_PRIMARY
        val where = if (image) android.provider.MediaStore.Images.Media.getContentUri(vol)
            else android.provider.MediaStore.Downloads.getContentUri(vol)
        val uri = contentResolver.insert(where, values) ?: throw java.io.IOException("MediaStore refused $folder")
        try {
            (contentResolver.openOutputStream(uri) ?: throw java.io.IOException("cannot write $folder")).use { out ->
                f.inputStream().use { it.copyTo(out) }
            }
            contentResolver.update(uri, android.content.ContentValues().apply {
                put(android.provider.MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        } catch (e: Exception) {
            contentResolver.delete(uri, null, null)
            throw e
        }
        return org.phonon.ui.trf("Saved to %s", "$folder/${f.name}")
    }
}
