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
    datei: File,
) {
    private val speicher = Wortdatei(datei)
    private val fluss = MutableStateFlow(lesen())
    val an: StateFlow<Boolean> = fluss.asStateFlow()

    private val gefragtMarke = File(datei.path + "-gefragt")

    val gefragt: Boolean get() = gefragtMarke.isFile

    fun setzen(an: Boolean) {
        fluss.value = an
        speicher.schreiben(if (an) AN else AUS)
    }

    fun gefragtMerken() {
        try {
            gefragtMarke.parentFile?.mkdirs()
            gefragtMarke.createNewFile()
        } catch (_: IOException) {
            // Dann wird beim nächsten Start noch einmal gefragt; Android selbst fragt höchstens zweimal.
        }
    }

    private fun lesen(): Boolean = speicher.lesen() != AUS

    private companion object {
        const val AN = "an"
        const val AUS = "aus" // i18n: keep — stored value in the file
    }
}
