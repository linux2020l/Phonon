package org.phonon.app

import java.io.File
import java.io.IOException

/**
 * [bytes] as [file], never there by halves: written under a hidden name beside it (the lists
 * skip a dot in front), then renamed over it. A full disk or a power loss leaves the old
 * file, or none, not a cut one. Throws when it cannot. [sync]: wait until the disk has it
 * (without: a killed app leaves a whole file all the same, a power loss may not).
 */
fun writeWhole(file: File, bytes: ByteArray, sync: Boolean = true) {
    val part = File(file.absoluteFile.parentFile, ".${file.name}.part")
    try {
        java.io.FileOutputStream(part).use { it.write(bytes); if (sync) it.fd.sync() }
        // (Android: the rename replaces an old file. Windows: File.renameTo does not, java.nio
        // does; Android before 8 has no java.nio.file: an Error, told below like the others)
        if (!part.renameTo(file)) {
            java.nio.file.Files.move(part.toPath(), file.toPath(), java.nio.file.StandardCopyOption.REPLACE_EXISTING)
        }
    } catch (e: Throwable) {
        part.delete()
        throw e as? IOException ?: IOException("cannot write ${file.name}", e)
    }
}
