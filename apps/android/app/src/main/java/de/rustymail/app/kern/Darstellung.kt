package de.rustymail.app.kern

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.io.File
import java.io.IOException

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
    private val datei: File,
) {
    private val fluss = MutableStateFlow(lesen())
    val modus: StateFlow<Modus> = fluss.asStateFlow()

    /** Über eine Zwischendatei: Ein Abbruch mitten im Schreiben lässt die alte stehen. */
    fun setzen(modus: Modus) {
        fluss.value = modus
        try {
            datei.parentFile?.mkdirs()
            val zwischen = File(datei.path + ".neu")
            zwischen.writeText(modus.wort)
            if (!zwischen.renameTo(datei)) zwischen.delete()
        } catch (_: IOException) {
            // Gilt dann bis zum nächsten Start; die Wahl ist nicht verloren, nur nicht gemerkt.
        }
    }

    private fun lesen(): Modus {
        val wort =
            try {
                datei.takeIf { it.isFile }?.readText()?.trim()
            } catch (_: IOException) {
                null
            }
        return Modus.entries.firstOrNull { it.wort == wort } ?: Modus.SYSTEM
    }
}
