package de.rustymail.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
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
            RustyMailThema {
                RustyMailNav(graph, navigation)
            }
        }
    }
}
