package org.phonon.app

import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager
import org.phonon.ui.Look

/**
 * The launcher's icon in the look of Settings. Android has one icon for an entry of the launcher, so there is an entry
 * (an activity-alias of MainActivity, AndroidManifest.xml) for each icon, and one of them is on.
 *
 * Turning one off closes the windows opened by it, so it is done when the app is no longer seen and nothing runs
 * ([apply], from MainActivity.onStop), not at the tap.
 */
object AppIcon {
    @Volatile private var wanted: String? = null

    fun want(look: Look, simple: Boolean) { wanted = entry(look, simple) }

    /** The first one keeps the name the launcher knew before there was a choice: a shortcut on the home screen stays. */
    private fun entry(look: Look, simple: Boolean) =
        if (look == Look.Phosphor && !simple) "NewUiActivity" else "Icon_${if (simple) "simple_" else ""}${look.id}"

    fun apply(context: Context) {
        val on = wanted ?: return
        val pm = context.packageManager
        fun name(e: String) = ComponentName(context.packageName, "org.phonon.app.$e")
        fun isOn(e: String) = when (pm.getComponentEnabledSetting(name(e))) {
            PackageManager.COMPONENT_ENABLED_STATE_ENABLED -> true
            PackageManager.COMPONENT_ENABLED_STATE_DEFAULT -> e == "NewUiActivity"        // as the manifest says
            else -> false
        }
        fun turn(e: String, state: Int) = pm.setComponentEnabledSetting(name(e), state, PackageManager.DONT_KILL_APP)
        val all = Look.entries.flatMap { listOf(entry(it, false), entry(it, true)) }
        // (the new one first: with none the app would be gone from the launcher)
        if (!isOn(on)) turn(on, PackageManager.COMPONENT_ENABLED_STATE_ENABLED)
        for (e in all) if (e != on && isOn(e)) turn(e, PackageManager.COMPONENT_ENABLED_STATE_DISABLED)
    }
}
