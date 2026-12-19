package de.rustymail.app

import android.app.Application
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import de.rustymail.app.kern.Gesendetabruf
import kotlinx.coroutines.launch

class RustyMailApplication : Application() {
    val graph: AppGraph by lazy { AppGraph(this) }

    override fun onCreate() {
        super.onCreate()
        Tls.einrichten(this)
        // Vorn: beobachten. Hinten: die Verbindungen schliessen. Der Prozess
        // meldet das mit kurzer Verzögerung, ein Drehen des Bildschirms
        // beendet also nichts.
        // Bleibt sie hinten wach, meldet der Postmelder neue Post.
        ProcessLifecycleOwner.get().lifecycle.addObserver(
            object : DefaultLifecycleObserver {
                override fun onStart(owner: LifecycleOwner) {
                    graph.vorn = true
                    graph.postmelder.gesehen()
                    graph.wache.vordergrund()
                    graph.aktualisierung.nachsehen()
                }

                override fun onStop(owner: LifecycleOwner) {
                    graph.vorn = false
                    graph.wache.hintergrund()
                }
            },
        )
        graph.postmelder.hoeren(graph.ereignisse.alle, graph.bereich)
        graph.bereich.launch { Gesendetabruf(graph.kern).hoeren(graph.ereignisse.alle) }
        graph.sucheNachtragen()
    }
}
