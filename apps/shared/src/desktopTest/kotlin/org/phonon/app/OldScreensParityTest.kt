package org.phonon.app

import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runComposeUiTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.double
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.phonon.ui.CrashDialog
import org.phonon.ui.PhononTheme
import org.phonon.ui.Settings
import org.phonon.ui.TxModel
import java.nio.file.Files
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** DECISIONS I5: what only the old Android screens did, now in the shared UI (both platforms). */
class OldScreensParityTest {
    @Test
    fun radioOptionsReachTheBuild() {
        // build(modem, fec, rs_parity, depth, repair_pct, fm_comp, passphrase, sign, lead_in_s)
        val off = TxModel.buildArgs(Settings())
        assertEquals(false, off[5]); assertEquals(0.0, off[8])
        val on = TxModel.buildArgs(Settings(leadInMs = 1000, fmEmphasisComp = true))
        assertEquals(true, on[5]); assertEquals(1.0, on[8])
    }

    @Test
    fun aLeadInToneLengthensTheSignalByItsLengthAndItsGap() {
        Core.strWith("encode_file", arrayOf("CQ de N0CALL".toByteArray()), "message.txt", true, "narrow-bpsk")
        fun airtime(fm: Boolean, leadIn: Double) = Json.parseToJsonElement(
            Core.str("build", "narrow-bpsk", "auto", 32, 0, -1.0, fm, "", false, leadIn))
            .jsonObject["airtime"]!!.jsonPrimitive.double
        val plain = airtime(false, 0.0)
        // PROTOCOL 3.1: the tone, then 20 ms of silence before the first preamble
        assertEquals(1.0 + 0.020, airtime(false, 1.0) - plain, 0.001)
        // the FM compensation filters the samples: the length stays
        assertEquals(plain, airtime(true, 0.0), 0.001)
    }

    @Test
    fun aCrashIsRecordedThenDismissed() {
        val f = Files.createTempDirectory("crash").resolve("crash.txt").toFile()
        assertNull(CrashReport.pending(f))
        CrashReport.record(f, Thread.currentThread(), IllegalStateException("boom", RuntimeException("the cause")))
        val text = CrashReport.pending(f)!!
        assertTrue("boom" in text && "the cause" in text && Thread.currentThread().name in text, text)
        CrashReport.dismiss(f)
        assertNull(CrashReport.pending(f))
    }

    @OptIn(ExperimentalTestApi::class)
    @Test
    fun theDialogShowsTheReportAndCloseDeletesIt() = runComposeUiTest {
        val f = Files.createTempDirectory("crash").resolve("crash.txt").toFile()
        CrashReport.record(f, Thread.currentThread(), IllegalStateException("boom"))
        setContent { PhononTheme(true) { CrashDialog(f) } }
        onNodeWithText("Error report").assertExists()
        onNodeWithText("Close").performClick()
        waitForIdle()
        onNodeWithText("Error report").assertDoesNotExist()
        assertFalse(f.exists())
    }
}
