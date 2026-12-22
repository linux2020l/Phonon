package org.phonon.app

import java.io.File
import java.util.concurrent.TimeUnit
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** The other copy: takes the folder's lock, says how it went, keeps it until its input ends. */
object OtherCopy {
    @JvmStatic fun main(a: Array<String>) {
        println(if (OnlyCopy.take(File(a[0]))) "mine" else "taken")
        System.`in`.read()
    }
}

/** Two copies of the PC app in one folder (audit a4-10). */
class OnlyCopyTest {
    @Test
    fun aSecondCopyIsNoticedAndAKilledOneBlocksNothing() {
        val dir = File(System.getProperty("user.home"), "copies").apply { mkdirs() }
        val java = File(System.getProperty("java.home"), "bin/java").path
        val p = ProcessBuilder(java, "-cp", System.getProperty("java.class.path"), OtherCopy::class.java.name, dir.path)
            .redirectErrorStream(true).start()
        try {
            assertEquals("mine", p.inputStream.bufferedReader().readLine())
            assertEquals(false, OnlyCopy.take(dir))
            val other = File(dir, "dev").apply { mkdirs() }
            assertTrue(OnlyCopy.take(other), "\"Phonon dev\" has a folder of its own")
        } finally { p.destroyForcibly().waitFor(10, TimeUnit.SECONDS) }
        assertTrue(OnlyCopy.take(dir), "the system gives a dead process's lock back")
        assertEquals(false, OnlyCopy.take(dir), "taken by this process now")
    }
}
