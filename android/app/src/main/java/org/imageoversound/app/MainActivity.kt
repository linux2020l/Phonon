package org.imageoversound.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.chaquo.python.Python
import com.chaquo.python.android.AndroidPlatform
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Start Python once per process (it stays loaded).
        if (!Python.isStarted()) Python.start(AndroidPlatform(this))
        setContent {
            MaterialTheme {
                Surface(Modifier.fillMaxSize()) {
                    var status by remember { mutableStateOf("Python self-test running...") }
                    LaunchedEffect(Unit) {
                        // Python work off the main thread, or the screen freezes.
                        status = withContext(Dispatchers.Default) {
                            try {
                                Python.getInstance().getModule("android_bridge")
                                    .callAttr("self_test").toString()
                            } catch (e: Exception) {
                                "ERROR: $e"
                            }
                        }
                    }
                    Column(Modifier.padding(24.dp)) {
                        Text("Image Over Sound", style = MaterialTheme.typography.headlineSmall)
                        Text(status, Modifier.padding(top = 16.dp))
                    }
                }
            }
        }
    }
}
