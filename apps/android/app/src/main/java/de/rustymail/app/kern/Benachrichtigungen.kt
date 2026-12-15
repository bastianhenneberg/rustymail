package de.rustymail.app.kern

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.io.File
import java.io.IOException

/**
 * Ob neue Post sich meldet, wie auf dem Desktop ein Wort in einer eigenen
 * Datei („an“ oder „aus“). Ohne Datei: an. Daneben eine Marke, dass Android
 * schon einmal um die Erlaubnis gefragt wurde — gefragt wird nur einmal.
 */
class Benachrichtigungen(
    private val datei: File,
) {
    private val fluss = MutableStateFlow(lesen())
    val an: StateFlow<Boolean> = fluss.asStateFlow()

    private val gefragtMarke = File(datei.path + "-gefragt")

    val gefragt: Boolean get() = gefragtMarke.isFile

    /** Über eine Zwischendatei: Ein Abbruch mitten im Schreiben lässt die alte stehen. */
    fun setzen(an: Boolean) {
        fluss.value = an
        try {
            datei.parentFile?.mkdirs()
            val zwischen = File(datei.path + ".neu")
            zwischen.writeText(if (an) AN else AUS)
            if (!zwischen.renameTo(datei)) zwischen.delete()
        } catch (_: IOException) {
            // Gilt dann bis zum nächsten Start; die Wahl ist nicht verloren, nur nicht gemerkt.
        }
    }

    fun gefragtMerken() {
        try {
            gefragtMarke.parentFile?.mkdirs()
            gefragtMarke.createNewFile()
        } catch (_: IOException) {
            // Dann wird beim nächsten Start noch einmal gefragt; Android selbst fragt höchstens zweimal.
        }
    }

    private fun lesen(): Boolean {
        val wort =
            try {
                datei.takeIf { it.isFile }?.readText()?.trim()
            } catch (_: IOException) {
                null
            }
        return wort != AUS
    }

    private companion object {
        const val AN = "an"
        const val AUS = "aus"
    }
}
