package de.rustymail.app.schreiben

import de.rustymail.kern.Entwurfsinhalt

/** Was die Schreibmaske tun kann. */
interface SchreibenAktionen {
    fun aendern(aenderung: (Entwurfsinhalt) -> Entwurfsinhalt)

    fun senden()

    fun verwerfen()

    fun schliessen()

    fun versandKlaeren(gesendet: Boolean)

    fun meldungGezeigt()
}
