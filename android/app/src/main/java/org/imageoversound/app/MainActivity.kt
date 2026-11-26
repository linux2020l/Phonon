package org.imageoversound.app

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
import com.chaquo.python.Python
import com.chaquo.python.android.AndroidPlatform
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray

/**
 * Image Over Sound for Android: the same protocol as the desktop app (the
 * Python package imgsound, run by Chaquopy), with two screens:
 * Transmit (picture, every protocol setting, play / save) and
 * Receive (listen live or open a WAV; the picture builds up as it arrives).
 */
class MainActivity : ComponentActivity() {
    // Kept here, not in the screens: switching tabs keeps settings and results.
    private val tx = TxState()
    private val rx = RxState()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (!Python.isStarted()) Python.start(AndroidPlatform(this))
        setContent {
            MaterialTheme(colorScheme = if (isSystemInDarkTheme()) darkColorScheme() else lightColorScheme()) {
                var modems by remember { mutableStateOf<List<Pair<String, String>>?>(null) }
                var tab by remember { mutableStateOf(0) }
                LaunchedEffect(Unit) {
                    // The first Python call also loads numpy / scipy / imgsound (a few s).
                    val keys = java.io.File(filesDir, "keys").path   // private: the signing key
                    modems = withContext(Dispatchers.Default) {
                        Py.call("set_home", keys)
                        val a = JSONArray(Py.str("modem_choices"))
                        (0 until a.length()).map { a.getJSONArray(it).let { p -> p.getString(0) to p.getString(1) } }
                    }
                }
                Scaffold(topBar = {
                    TabRow(selectedTabIndex = tab, modifier = Modifier.statusBarsPadding()) {
                        Tab(selected = tab == 0, onClick = { tab = 0 }, text = { Text("Transmit") })
                        Tab(selected = tab == 1, onClick = { tab = 1 }, text = { Text("Receive") })
                    }
                }) { pad ->
                    Box(Modifier.padding(pad).fillMaxSize()) {
                        val m = modems
                        if (m == null) {
                            Column(Modifier.align(Alignment.Center),
                                horizontalAlignment = Alignment.CenterHorizontally) {
                                CircularProgressIndicator()
                                Text("Starting Python...", Modifier.padding(top = 12.dp))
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
        tx.player.stop()
        rx.stopListening()
        super.onDestroy()
    }
}
