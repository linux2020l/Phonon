package org.phonon.ui

import org.phonon.app.appDataDir
import org.phonon.app.writeWhole
import java.io.File

/** Where the pictures and files of the two-way link are: `talks/` of the app's folder, a folder for each partner. */
object Talks {
    /** (a test has its own) */
    internal var root: () -> File = { File(appDataDir(), "talks") }

    /** The partner's folder: letters and digits of the name as they are, the rest by their code. Upper and lower case
     *  are one name, as the core has it. */
    internal fun folder(name: String): File = File(root(), name.trim().lowercase().map { c ->
        if (c in 'a'..'z' || c in '0'..'9' || c == '-') "$c" else "_%04x".format(c.code)
    }.joinToString("").ifEmpty { "_" })

    /** [bytes] as a file of [dir], never over another. Off the UI thread. */
    internal fun save(dir: File, name: String, bytes: ByteArray): File {
        dir.mkdirs()
        return StorageModel.freeFile(dir, StorageModel.safeName(name)).also { writeWhole(it, bytes) }
    }
}
