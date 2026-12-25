package de.rustymail.app

import android.app.Application
import android.content.res.Configuration
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import de.rustymail.app.kern.Gesendetabruf
import de.rustymail.core.Language
import de.rustymail.core.setLanguage
import kotlinx.coroutines.launch

class RustyMailApplication : Application() {
    val graph: AppGraph by lazy { AppGraph(this) }

    override fun onCreate() {
        super.onCreate()
        Tls.einrichten(this)
        passLanguageToCore()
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
                    graph.networkReturn.start()
                    graph.aktualisierung.nachsehen()
                    graph.bereich.launch { graph.pushes.opened() }
                }

                override fun onStop(owner: LifecycleOwner) {
                    graph.vorn = false
                    graph.networkReturn.stop()
                    graph.wache.hintergrund()
                }
            },
        )
        graph.postmelder.hoeren(graph.ereignisse.alle, graph.bereich)
        graph.bereich.launch { Gesendetabruf(graph.kern).hoeren(graph.ereignisse.alle) }
        graph.sucheNachtragen()
    }

    /** The system's language changed, or the app's own (Android 13+): the core follows. */
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        passLanguageToCore()
    }

    /**
     * The core speaks the language the app's resources chose, not the
     * system's: on "French, then English" both are English, on French alone
     * both German. So app and core never speak two languages at once.
     */
    private fun passLanguageToCore() {
        setLanguage(if (getString(R.string.language_code) == "en") Language.ENGLISH else Language.GERMAN)
    }
}
