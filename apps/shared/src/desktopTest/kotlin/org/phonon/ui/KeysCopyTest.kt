package org.phonon.ui

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.ClipboardManager
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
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
    /** Audit a2-3: a second key for a callsign already trusted is added only by a second tap. */
    @Test
    fun aSecondKeyOfACallsignIsAskedAbout() = runDesktopComposeUiTest(412, 1400) {
        val keys = (1..2).map {
            org.phonon.app.CoreStation.setHome(Files.createTempDirectory("keys").toString())
            org.phonon.app.CoreKeys.make("TEST1").line
        }
        org.phonon.app.CoreStation.setHome(Files.createTempDirectory("keys").toString())
        org.phonon.app.CoreKeys.trust(keys[0])
        setContent { PhononTheme(true) { KeysScreen(false) } }
        val field = onNodeWithText("CALLSIGN KEY (the line they gave you)")
        field.performTextInput(keys[1])
        onNodeWithText("Trust").performClick()
        onNodeWithText("TEST1 already has another key here.", substring = true).assertExists()
        onNodeWithText("Cancel").performClick()
        kotlin.test.assertEquals(1, org.phonon.app.CoreKeys.trusted().size)
        onNodeWithText("Trust").performClick()
        onNodeWithText("Trust both keys").performClick()
        kotlin.test.assertEquals(keys.toSet(), org.phonon.app.CoreKeys.trusted().map { it.line }.toSet())
        onNodeWithText("TEST1 trusted").assertExists()
    }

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
