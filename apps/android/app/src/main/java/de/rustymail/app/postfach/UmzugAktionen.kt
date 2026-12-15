package de.rustymail.app.postfach

import de.rustymail.app.kern.Quittung
import de.rustymail.app.kern.Ziel

/** Auswahl, Wegräumen, Verschieben, Schlummern — und das Zurücknehmen. */
interface UmzugAktionen {
    fun auswahlWechseln(threadId: String)

    fun auswahlAufheben()

    fun wegraeumen(
        threadIds: List<String>,
        ziel: Ziel,
    )

    fun verschieben(
        threadIds: List<String>,
        nachOrdnerId: String,
    )

    fun schlummern(
        threadIds: List<String>,
        bis: Long,
    )

    fun entwuerfeVerwerfen(schluessel: List<String>)

    fun rueckgaengig(quittung: Quittung)

    fun quittungGezeigt()
}
