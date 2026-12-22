package org.phonon.app

import java.io.File
import java.io.RandomAccessFile
import java.nio.channels.OverlappingFileLockException

/**
 * One running copy of the PC app per folder ("Phonon" and "Phonon dev" have folders of their
 * own). Two copies wrote one settings.json over each other, and one's start deleted the other's
 * waiting audio (audit a4-10). A lock on a file: the system gives it back when the process
 * ends, however it ends, so a crash never blocks the next start.
 */
object OnlyCopy {
    private var held: RandomAccessFile? = null           // (kept open: closing gives the lock back)

    /** false: another copy runs in this [dir]. true: this is the only one, or it cannot be known. */
    fun take(dir: File): Boolean {
        val f = try { RandomAccessFile(File(dir, "phonon.lock"), "rw") } catch (e: Exception) {
            AppLog.error("the app's lock", e)            // (no such folder, read-only: start anyway)
            return true
        }
        var lock: java.nio.channels.FileLock? = null
        try {
            // (asked again for 2 s: a copy just closed may still be ending, and Windows gives a
            // dead process's lock back a little later)
            for (i in 0..20) {
                lock = f.channel.tryLock()
                if (lock != null) break
                Thread.sleep(100)
            }
        } catch (e: OverlappingFileLockException) {      // (taken by this very process)
        } catch (e: java.io.IOException) { AppLog.error("the app's lock", e); return true }
        if (lock == null) { f.close(); return false }
        held = f
        return true
    }
}
