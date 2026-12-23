package de.rustymail.app

import android.content.Intent
import android.graphics.Color
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import de.rustymail.app.kern.Modus
import de.rustymail.app.kern.postziel
import de.rustymail.app.navigation.AppViewModel
import de.rustymail.app.navigation.Route
import de.rustymail.app.navigation.RustyMailNav
import de.rustymail.app.navigation.rememberErlaubnis
import de.rustymail.app.ui.RustyMailThema

class MainActivity : ComponentActivity() {
    private val graph get() = (application as RustyMailApplication).graph

    private val navigation: AppViewModel by viewModels {
        viewModelFactory { initializer { AppViewModel(graph.kern, graph.texts) } }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        // Nach einer Drehung ist das Ziel schon angesteuert.
        if (savedInstanceState == null) benachrichtigung(intent)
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
            // Höflich: erst wenn das Postfach steht, einmal je Installation.
            val erlaubnis = rememberErlaubnis(graph)
            val postfachOben = navigation.stapel.lastOrNull() == Route.Postfach
            LaunchedEffect(postfachOben) { if (postfachOben) erlaubnis.einmalFragen() }
            val farbschema by graph.farbwahl.schema.collectAsStateWithLifecycle()
            RustyMailThema(dunkel, farbschema) {
                RustyMailNav(graph, navigation)
            }
        }
    }

    /** Die App lief schon und kommt über eine Benachrichtigung nach vorn. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        benachrichtigung(intent)
    }

    private fun benachrichtigung(intent: Intent) {
        intent.postziel()?.let(navigation::postOeffnen)
    }
}
