package de.rustymail.app.einstellungen

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.KernQuelle
import de.rustymail.core.CoreException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/** Konten und Bilderfreigaben für die Einstellungen; neu gelesen, wann immer der Bildschirm wieder oben ist. */
class EinstellungenViewModel(
    private val quelle: KernQuelle,
) : ViewModel() {
    private val standFluss = MutableStateFlow(Kernstand())
    val stand: StateFlow<Kernstand> = standFluss.asStateFlow()

    fun neuLesen() {
        viewModelScope.launch {
            try {
                lesen()
            } catch (_: CoreException) {
                // Die Liste bleibt, wie sie war; das Postfach meldet Störungen.
            }
        }
    }

    /** Scheitert es, bleibt der Absender in der Liste stehen: Er ist noch freigegeben. */
    fun bilderfreigabeEntfernen(absender: String) {
        viewModelScope.launch {
            try {
                quelle.kern().removeRemoteContent(absender)
                lesen()
            } catch (_: CoreException) {
                // Siehe oben.
            }
        }
    }

    private suspend fun lesen() {
        val kern = quelle.kern()
        standFluss.value = Kernstand(kern.accounts(), kern.remoteContentPermissions())
    }
}
