package org.phonon.ui

import kotlinx.serialization.Serializable

/** How the link encodes a picture (LinkModel.draftForm): Transmit's choices without WebP. [size]: a name of CorePictures.sizePresets;
 *  [bw]: 1-bit instead of AV1, with [dark] and [clean]; AV1 has [quality] and [grey]. */
@Serializable
data class PicForm(val size: String = "480p", val bw: Boolean = false, val quality: Int = 50, val grey: Boolean = false,
                   val dark: Int = 15, val clean: Boolean = false) {
    /** for the log */
    fun words() = "$size " + if (bw) "1-bit $dark %${if (clean) " clean" else ""}" else "AV1 q$quality${if (grey) " grey" else ""}"
}
