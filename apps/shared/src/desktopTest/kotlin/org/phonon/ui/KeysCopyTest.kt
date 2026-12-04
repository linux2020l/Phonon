package org.phonon.ui

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.ClipboardManager
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runDesktopComposeUiTest
import androidx.compose.ui.text.AnnotatedString
import org.phonon.app.Core
import java.nio.file.Files
import kotlin.test.Test

/**
 * Found by MonkeyTest (2026-12-04): "Copy my key" threw out of the click when the system
 * clipboard was busy (Windows: "cannot open system clipboard"), which ends the app. Now
 * the card says it could not copy.
 */
@OptIn(ExperimentalTestApi::class)
class KeysCopyTest {
    @Test
    fun aBusyClipboardIsSaidNotThrown() = runDesktopComposeUiTest(412, 860) {
        org.phonon.app.CoreStation.setHome(Files.createTempDirectory("keys").toString())
        org.phonon.app.CoreKeys.make("TEST1")
        val busy = object : ClipboardManager {
            override fun getText(): AnnotatedString? = null
            override fun setText(annotatedString: AnnotatedString) = throw IllegalStateException("cannot open system clipboard")
        }
        setContent {
            CompositionLocalProvider(LocalClipboardManager provides busy) { PhononTheme(true) { KeysScreen(false) } }
        }
        onNodeWithText("Copy my key").performClick()
        waitForIdle()
        onNodeWithText("Cannot copy: cannot open system clipboard").assertExists()
    }
}
