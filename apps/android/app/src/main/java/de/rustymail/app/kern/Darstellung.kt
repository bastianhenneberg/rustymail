package de.rustymail.app.kern

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.io.File

/** Hell, dunkel oder wie das System — das Wort steht so in der Datei. */
enum class Modus(
    val wort: String,
) {
    HELL("hell"),
    DUNKEL("dunkel"),
    SYSTEM("system"),
}

/**
 * Die gewählte Darstellung, wie auf dem Desktop ein Wort in einer eigenen
 * Datei: Sie gehört dem Gerät, nicht dem Konto, und braucht weder Kern noch
 * Wanderung. Ohne Datei: wie das System.
 */
class Darstellung(
    datei: File,
) {
    private val speicher = Wortdatei(datei)
    private val fluss = MutableStateFlow(lesen())
    val modus: StateFlow<Modus> = fluss.asStateFlow()

    fun setzen(modus: Modus) {
        fluss.value = modus
        speicher.schreiben(modus.wort)
    }

    private fun lesen(): Modus {
        val wort = speicher.lesen()
        return Modus.entries.firstOrNull { it.wort == wort } ?: Modus.SYSTEM
    }
}
