package de.rustymail.app

import android.graphics.Color
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import de.rustymail.app.kern.Modus
import de.rustymail.app.navigation.AppViewModel
import de.rustymail.app.navigation.RustyMailNav
import de.rustymail.app.ui.RustyMailThema

class MainActivity : ComponentActivity() {
    private val graph get() = (application as RustyMailApplication).graph

    private val navigation: AppViewModel by viewModels {
        viewModelFactory { initializer { AppViewModel(graph.kern) } }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setContent {
            val modus by graph.darstellung.modus.collectAsStateWithLifecycle()
            val dunkel =
                when (modus) {
                    Modus.HELL -> false
                    Modus.DUNKEL -> true
                    Modus.SYSTEM -> isSystemInDarkTheme()
                }
            // Die Symbole der Systemleisten folgen der Wahl in der App, nicht dem System.
            DisposableEffect(dunkel) {
                val stil =
                    if (dunkel) {
                        SystemBarStyle.dark(Color.TRANSPARENT)
                    } else {
                        SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT)
                    }
                enableEdgeToEdge(stil, stil)
                onDispose {}
            }
            RustyMailThema(dunkel) {
                RustyMailNav(graph, navigation)
            }
        }
    }
}
