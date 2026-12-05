package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runComposeUiTest
import org.phonon.app.AppLog
import org.phonon.app.CrashReport
import java.io.File
import java.nio.file.Files
import java.util.zip.ZipFile
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Settings -> Report a problem: the diagnostics carry what is needed and nothing personal;
 *  the event log stays bounded; the recording zip; the beta notice once per version. */
class BugReportTest {
    @Test
    fun scrubTakesOutHomeUserAndCallsign() {
        val t = "at C:\\Users\\Jdoe\\Phonon\\x.wav and c:/users/jdoe/a; user jdoe, jdoeque stays; UT1ABC called; ro root"
        val s = BugReport.scrub(t, home = "C:\\Users\\Jdoe", user = "jdoe", callsign = "UT1ABC")
        assertEquals("at ~\\Phonon\\x.wav and ~/a; user <user>, jdoeque stays; <callsign> called; ro root", s)
        // too short to replace safely: left alone
        assertEquals("ab cd", BugReport.scrub("ab cd", home = null, user = "ab"))
    }

    @Test
    fun diagnosticsHaveTheFactsAndNoPersonalData() {
        AppLog.clear()
        val home = System.getProperty("user.home")
        AppLog.error("decode file", RuntimeException("cannot open $home${File.separator}secret.wav"))
        val s = Settings(callsign = "UT1ABC", wavFolder = "D:\\private\\wav", receivedFolder = "D:\\private\\rx",
            inputDevice = "Microphone (Realtek)", saveAudio = true)
        val d = BugReport.diagnostics("Phonon v0.3.0 · TX-8 · RX-15 · Rust core", platform = "Windows 11 · amd64",
            s = s, crash = "java.lang.IllegalStateException: boom\n\tat x.y(${home}/a.kt:1)\nUT1ABC", inputs = 2, outputs = 3)
        for (want in listOf("Phonon v0.3.0", "Windows 11", "Microphone (Realtek)", "save audio true", "boom", "decode file", "secret.wav"))
            assertTrue(want in d, "missing $want in\n$d")
        for (never in listOf(home, "UT1ABC", "D:\\private")) assertFalse(never in d, "$never leaked into\n$d")
    }

    @Test
    fun theLogIsBoundedFoldsRepeatsAndCutsLongLines() {
        AppLog.clear()
        repeat(AppLog.MAX + 50) { AppLog.event("e$it") }
        val l = AppLog.lines()
        assertEquals(AppLog.MAX, l.size)
        assertTrue(l.first().endsWith(" e50") && l.last().endsWith(" e${AppLog.MAX + 49}"), "${l.first()} .. ${l.last()}")
        AppLog.clear()
        AppLog.event("start")
        repeat(37) { AppLog.error("receiver", "no sync") }
        assertEquals(2, AppLog.lines().size)
        assertTrue(AppLog.lines()[1].endsWith("ERROR receiver: no sync (x37)"), AppLog.lines()[1])
        AppLog.event("x".repeat(5000))
        assertTrue(AppLog.lines().last().length < AppLog.LINE_MAX + 20)
    }

    @Test
    fun aCrashFileCarriesTheEventsBeforeIt() {
        AppLog.clear()
        AppLog.event("send: ultra-16qam")
        val f = Files.createTempDirectory("crash").resolve("crash.txt").toFile()
        CrashReport.record(f, Thread.currentThread(), IllegalStateException("boom"))
        val text = CrashReport.pending(f)!!
        assertTrue("boom" in text && "send: ultra-16qam" in text, text)
    }

    @Test
    fun theFormAddressCarriesTheVersion() {
        val u = BugReport.issueUrl(BugReport.BUG, "Phonon v0.3.0 · TX-8")
        assertTrue(u.startsWith("$PROJECT_URL/issues/new?template=bug.yml&version=Phonon%20v0.3.0%20"), u)
        assertFalse(' ' in u)
    }

    @Test
    fun theLastRecordingIsZippedWhole() {
        val dir = Files.createTempDirectory("rec").toFile()
        val old = File(dir, "live_20261201_100000.wav").apply { writeBytes(ByteArray(10)); setLastModified(1_000_000L) }
        File(dir, "2026-12-05_tx.wav").writeBytes(ByteArray(10))      // a Save WAV, not a recording
        val new = File(dir, "live_20261205_100000.wav").apply { writeBytes(ByteArray(300_000) { (it * 7).toByte() }) }
        assertEquals(new, BugReport.lastRecording(dir))
        assertNull(BugReport.lastRecording(Files.createTempDirectory("empty").toFile()))
        val out = File(dir, "report")
        val first = BugReport.zipRecording(old, out)
        val zip = BugReport.zipRecording(new, out)
        assertFalse(first.exists(), "the older zip is removed")
        ZipFile(zip).use { z ->
            val e = z.getEntry(new.name)
            assertTrue(z.getInputStream(e).readBytes().contentEquals(new.readBytes()))
        }
    }

    @OptIn(ExperimentalTestApi::class)
    @Test
    fun theBetaNoticeShowsOncePerVersion() = runComposeUiTest {
        SettingsStore.load()
        SettingsStore.update { it.copy(betaNoticeSeen = "") }
        var about by mutableStateOf("Phonon v0.3.0 · TX-8 · RX-15")
        setContent { PhononTheme(true) { BetaNotice(about) } }
        onNodeWithText("Phonon is a beta").assertExists()
        onNodeWithText("OK").performClick()
        waitForIdle()
        onNodeWithText("Phonon is a beta").assertDoesNotExist()
        assertEquals("Phonon v0.3.0 · TX-8 · RX-15", SettingsStore.current.betaNoticeSeen)
        about = "Phonon v0.4.0 · TX-9 · RX-16"          // a new beta: once again
        waitForIdle()
        onNodeWithText("Phonon is a beta").assertExists()
        about = "Phonon v1.0.0 · TX-9 · RX-16"          // the release: never
        waitForIdle()
        onNodeWithText("Phonon is a beta").assertDoesNotExist()
    }
}
