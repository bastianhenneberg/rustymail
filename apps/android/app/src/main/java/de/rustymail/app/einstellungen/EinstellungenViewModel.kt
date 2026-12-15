package de.rustymail.app.einstellungen

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.KernQuelle
import de.rustymail.kern.Fehler
import de.rustymail.kern.KontoAnsicht
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/** Die Konten für die Einstellungen; neu gelesen, wann immer der Bildschirm wieder oben ist. */
class EinstellungenViewModel(
    private val quelle: KernQuelle,
) : ViewModel() {
    private val kontenFluss = MutableStateFlow<List<KontoAnsicht>>(emptyList())
    val konten: StateFlow<List<KontoAnsicht>> = kontenFluss.asStateFlow()

    fun neuLesen() {
        viewModelScope.launch {
            try {
                kontenFluss.value = quelle.kern().konten()
            } catch (_: Fehler) {
                // Die Liste bleibt, wie sie war; das Postfach meldet Störungen.
            }
        }
    }
}
