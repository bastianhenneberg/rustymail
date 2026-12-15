package de.rustymail.app.postfach

import de.rustymail.kern.ThreadZeile

/** Was das Postfach tun kann. */
interface PostfachAktionen {
    fun kontoWaehlen(kontoId: String)

    fun ordnerWaehlen(ordnerId: String)

    fun aktualisieren()

    fun mehr()

    fun oeffnen(zeile: ThreadZeile)

    fun schreiben()

    fun suchen()

    fun kontoHinzufuegen()

    fun meldungGezeigt()
}
