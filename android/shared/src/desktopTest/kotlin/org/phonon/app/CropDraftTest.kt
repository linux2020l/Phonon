package org.phonon.app

import org.phonon.ui.TxModel
import kotlin.test.Test
import kotlin.test.assertFalse

/** UI rework C3 (RULES 5): nothing is encoded or built while the crop editor is open; its
 *  frame is a draft until Done. */
class CropDraftTest {
    @Test
    fun nothingRunsWhileEditing() {
        val t = TxModel
        val before = Triple(t.image, t.editing, t.content)
        try {
            t.content = "picture"
            t.image = UiAuditPictures.small()
            t.editing = true
            t.encode()
            assertFalse(t.encoding, "an encode started while the editor was open")
            t.autoBuild()
            assertFalse(t.building, "a build started while the editor was open")
        } finally {
            t.image = before.first; t.editing = before.second; t.content = before.third
        }
    }
}

private object UiAuditPictures {
    fun small(): ByteArray = PlatformImages.png(Pixels(64, 48, IntArray(64 * 48) { 0xFF336699.toInt() }))
}
