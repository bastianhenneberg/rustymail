package de.rustymail.app.postfach

import de.rustymail.kern.ThreadZeile

/** Was das Postfach tun kann; was mit gewählten Gesprächen geschieht, steht in [UmzugAktionen]. */
interface PostfachAktionen : UmzugAktionen {
    fun kontoWaehlen(kontoId: String)

    fun ordnerWaehlen(ordnerId: String)

    fun aktualisieren()

    fun mehr()

    fun oeffnen(zeile: ThreadZeile)

    fun schreiben()

    fun suchen()

    fun kontoHinzufuegen()

    fun einstellungen()

    fun meldungGezeigt()
}
