package org.phonon.ui

/** A template in the current language, then filled in: trf("%d of %d rows", a, b). */
fun trf(s: String, vararg args: Any?): String = String.format(java.util.Locale.US, tr(s), *args)
