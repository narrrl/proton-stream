package io.narl.protonstream.native

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import io.narl.protonstream.settings.SettingsStore
import uniffi.pstr_android.AndroidEngine
import uniffi.pstr_android.FileReading

/**
 * Tells the engine when it may read videos for their pictures and details.
 *
 * That downloads megabytes per title, so it happens on an unmetered connection
 * only. Elsewhere the engine says "not now" rather than "there is none", and
 * the same picture is asked for again later.
 */
internal class FileReadingPolicy(context: Context, private val engine: AndroidEngine) {
    private val settings = SettingsStore(context)
    @Volatile private var unmetered = false

    init {
        apply()
        val connectivity = context.getSystemService(ConnectivityManager::class.java)
        // Refused only by a process with a hundred callbacks already, and the
        // answer is then the careful one.
        runCatching {
            connectivity?.registerDefaultNetworkCallback(
                object : ConnectivityManager.NetworkCallback() {
                    override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
                        val now = capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
                        if (now != unmetered) {
                            unmetered = now
                            apply()
                        }
                    }

                    override fun onLost(network: Network) {
                        unmetered = false
                        apply()
                    }
                },
            )
        }
    }

    /** After the setting changed. */
    fun apply() = engine.setFileReading(fileReading(settings.readFiles, unmetered))
}

internal fun fileReading(wanted: Boolean, unmetered: Boolean): FileReading = when {
    !wanted -> FileReading.OFF
    unmetered -> FileReading.ON
    else -> FileReading.PAUSED
}
