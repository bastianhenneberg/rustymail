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

    /** Auf- und zuklappen: Nachrichten, Bündel, Verlauf, Signatur. */
    fun umklappen(schritt: (Stapel) -> Stapel)

    fun markieren()

    fun ungelesen()

    fun archivieren()

    fun loeschen()

    fun schlummern(bis: Long)

    fun ordnerHolen()

    fun verschieben(nachOrdnerId: String)

    fun meldungGezeigt()
}
