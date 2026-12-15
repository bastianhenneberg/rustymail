package de.rustymail.app.lesen

import de.rustymail.kern.NachrichtAnsicht
import de.rustymail.kern.Schreibart

/** Was die Leseansicht tun kann. */
interface GespraechAktionen {
    fun zurueck()

    fun schreiben(
        art: Schreibart,
        nachricht: NachrichtAnsicht,
    )

    fun markieren()

    fun ungelesen()

    fun archivieren()

    fun loeschen()

    fun schlummern(bis: Long)

    fun ordnerHolen()

    fun verschieben(nachOrdnerId: String)

    /** Eine HTML-Mail im Original zeigen. */
    fun original(nachricht: NachrichtAnsicht)

    fun meldungGezeigt()
}
