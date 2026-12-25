package de.rustymail.app.kern

import android.net.ConnectivityManager
import android.net.Network
import android.os.Handler
import android.os.Looper

/**
 * Calls [onBack] when a network arrives while the app is on screen: after a
 * tunnel, after flight mode, from Wi-Fi to mobile. Without it the watcher
 * sits out the pause its failed attempts have earned it, up to five minutes.
 */
class NetworkReturn(
    private val connectivity: ConnectivityManager,
    onBack: () -> Unit,
) {
    private var current: Network? = null
    private var listening = false

    private val callback =
        object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                // Android reports the present network once at registration; that is no return.
                if (listening && network != current) onBack()
                current = network
            }

            override fun onLost(network: Network) {
                current = null
            }
        }

    fun start() {
        if (listening) return
        listening = true
        current = connectivity.activeNetwork
        connectivity.registerDefaultNetworkCallback(callback, Handler(Looper.getMainLooper()))
    }

    fun stop() {
        if (!listening) return
        listening = false
        connectivity.unregisterNetworkCallback(callback)
    }
}
