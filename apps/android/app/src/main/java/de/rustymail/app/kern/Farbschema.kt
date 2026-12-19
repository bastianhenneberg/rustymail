package de.rustymail.app.kern

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.io.File

/** In welchen Farben, unabhängig von hell und dunkel — das Wort steht so in der Datei. */
enum class Farbschema(
    val wort: String,
) {
    STANDARD("standard"),
    BIENENSTOCK("bienenstock"),
}

/** Das gewählte Farbschema, neben der [Darstellung]. Ohne Datei oder mit unbekanntem Wort: Standard. */
class Farbwahl(
    datei: File,
) {
    private val speicher = Wortdatei(datei)
    private val fluss = MutableStateFlow(lesen())
    val schema: StateFlow<Farbschema> = fluss.asStateFlow()

    fun setzen(schema: Farbschema) {
        fluss.value = schema
        speicher.schreiben(schema.wort)
    }

    private fun lesen(): Farbschema {
        val wort = speicher.lesen()
        return Farbschema.entries.firstOrNull { it.wort == wort } ?: Farbschema.STANDARD
    }
}
