package org.phonon.app

import org.phonon.ui.TxModel
import kotlin.test.Test
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** Stability plan E3: which signals keep a Build step and which build by themselves. */
class AutoBuildTest {
    @Test
    fun aBuildStepStaysOnlyWhereItIsSlow() {
        val t = TxModel
        // digital modems build by themselves (their plan takes milliseconds since E2)
        for (m in listOf("air-16qam", "narrow-bpsk", "fsk4", "ultra-qpsk", "air-1024qam-lo64")) {
            assertFalse(t.needsBuildStep(m, encrypt = false, buildEncrypted = true), m)
            // encrypted: a Build step while Settings asks for one (the default), none when it does not
            assertTrue(t.needsBuildStep(m, encrypt = true, buildEncrypted = true), m)
            assertFalse(t.needsBuildStep(m, encrypt = true, buildEncrypted = false), m)
        }
        // the analog line scan builds by itself (E5: made while it is read)
        assertFalse(t.needsBuildStep("air-analog", encrypt = false, buildEncrypted = true))
        // SSTV builds by itself (E6: made while it is read)
        assertFalse(t.needsBuildStep("sstv-pd-120", encrypt = false, buildEncrypted = true))
        // the neural modems build by themselves (E4: their signal takes 5 ms)
        for (m in listOf("air-jscc-h16-ml", "air-jscc-c16-ml")) {
            assertFalse(t.needsBuildStep(m, encrypt = false, buildEncrypted = true), m)
            assertFalse(t.needsBuildStep(m, encrypt = true, buildEncrypted = true), m)   // (never encrypted)
        }
    }
}
