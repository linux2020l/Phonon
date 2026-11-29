package org.phonon.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import java.io.File

/**
 * Phonon for Android: the same protocol as the desktop app (the Rust
 * core, ../core, through Core.kt), with two screens:
 * Transmit (picture, every protocol setting, play / save) and
 * Receive (listen live or open a WAV; the picture builds up as it arrives).
 */
/**
 * The screens' state for the whole process, not one Activity: turning the phone
 * re-creates the Activity, and a receiver running on (its thread, the recorder) must
 * still report to the state the new screen shows (before: listening "broke" on a turn).
 */
object Session {
    val tx = TxState()
    val rx = RxState()
}

class MainActivity : ComponentActivity() {
    // Kept outside the screens (and the Activity): tabs and turns keep settings and results.
    private val tx get() = Session.tx
    private val rx get() = Session.rx

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        AppContext.context = applicationContext     // the shared audio code needs it (devices, memory)
        enableEdgeToEdge()
        // Crash report without a cable: any uncaught error (Kotlin, or the core's
        // message inside a RuntimeException) is saved, then shown on the next start
        // with a Copy button, so it can be sent from the phone (no adb needed).
        val crashFile = File(filesDir, "crash.txt")
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, e ->
            try {
                crashFile.writeText("${java.util.Date()}\n${android.util.Log.getStackTraceString(e)}")
            } catch (_: Throwable) {
            }
            previous?.uncaughtException(thread, e)
        }
        val lastCrash = if (crashFile.exists()) crashFile.readText() else null
        setContent {
            MaterialTheme(colorScheme = if (isSystemInDarkTheme()) darkColorScheme() else lightColorScheme()) {
                var modems by remember { mutableStateOf<List<Pair<String, String>>?>(null) }
                var tab by androidx.compose.runtime.saveable.rememberSaveable { mutableStateOf(0) }   // kept on a turn
                var error by remember { mutableStateOf(lastCrash) }
                var about by remember { mutableStateOf("") }   // versions + native core
                LaunchedEffect(Unit) {
                    // The first call loads the native core (libphonon_jni.so).
                    val keys = File(filesDir, "keys").path   // private: the signing key
                    try {
                        modems = withContext(Dispatchers.Default) {
                            Core.call("set_home", keys)
                            about = Core.str("about")
                            val a = JSONArray(Core.str("modem_choices"))
                            val sstv = JSONArray(Core.str("sstv_choices"))     // classic SSTV after ours
                            (0 until a.length()).map { a.getJSONArray(it).let { p -> p.getString(0) to p.getString(1) } } +
                                (0 until sstv.length()).map { sstv.getJSONArray(it).let { p -> p.getString(0) to p.getString(1) } }
                        }
                    } catch (e: Throwable) {            // shown, not a crash
                        error = "Start failed:\n" + android.util.Log.getStackTraceString(e)
                    }
                }
                val err = error
                if (err != null) {
                    Column(Modifier.fillMaxSize().statusBarsPadding().padding(12.dp)) {
                        Text("Error report (copy it and send it to the developer):",
                            style = MaterialTheme.typography.titleMedium)
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp),
                            modifier = Modifier.padding(vertical = 8.dp)) {
                            Button(onClick = {
                                val cm = getSystemService(android.content.ClipboardManager::class.java)
                                cm.setPrimaryClip(android.content.ClipData.newPlainText("error", err))
                            }) { Text("Copy") }
                            OutlinedButton(onClick = { crashFile.delete(); error = null }) { Text("Close") }
                        }
                        SelectionContainer(Modifier.verticalScroll(rememberScrollState())) {
                            Text(err, style = MaterialTheme.typography.bodySmall)
                        }
                    }
                    return@MaterialTheme
                }
                Scaffold(topBar = {
                    Column(Modifier.statusBarsPadding()) {
                        TabRow(selectedTabIndex = tab) {
                            Tab(selected = tab == 0, onClick = { tab = 0 }, text = { Text("Transmit") })
                            Tab(selected = tab == 1, onClick = { tab = 1 }, text = { Text("Receive") })
                        }
                        if (about.isNotEmpty())
                            Text(about, style = MaterialTheme.typography.labelSmall,
                                modifier = Modifier.padding(horizontal = 12.dp, vertical = 2.dp))
                    }
                }) { pad ->
                    Box(Modifier.padding(pad).fillMaxSize()) {
                        val m = modems
                        if (m == null) {
                            Column(Modifier.align(Alignment.Center),
                                horizontalAlignment = Alignment.CenterHorizontally) {
                                CircularProgressIndicator()
                                Text("Starting...", Modifier.padding(top = 12.dp))
                            }
                        } else if (tab == 0) {
                            TransmitScreen(tx, m)
                        } else {
                            ReceiveScreen(rx)
                        }
                    }
                }
            }
        }
    }

    override fun onDestroy() {
        // A turn of the phone (a configuration change) re-creates the Activity: playing
        // and listening go on (their state is in Session). Only a real close stops them.
        if (!isChangingConfigurations) {
            tx.player.stop()
            rx.stopListening()
        }
        super.onDestroy()
    }
}
