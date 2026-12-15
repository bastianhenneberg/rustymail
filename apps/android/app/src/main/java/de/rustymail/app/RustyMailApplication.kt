package de.rustymail.app

import android.app.Application
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner

class RustyMailApplication : Application() {
    val graph: AppGraph by lazy { AppGraph(this) }

    override fun onCreate() {
        super.onCreate()
        Tls.einrichten(this)
        // Vorn: beobachten. Hinten: die Verbindungen schliessen. Der Prozess
        // meldet das mit kurzer Verzögerung, ein Drehen des Bildschirms
        // beendet also nichts.
        ProcessLifecycleOwner.get().lifecycle.addObserver(
            object : DefaultLifecycleObserver {
                override fun onStart(owner: LifecycleOwner) = graph.wache.vordergrund()

                override fun onStop(owner: LifecycleOwner) = graph.wache.hintergrund()
            },
        )
        graph.sucheNachtragen()
    }
}
