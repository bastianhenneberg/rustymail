package de.rustymail.app.kern

import de.rustymail.kern.Fehler

/**
 * Ein Fehler des Kerns als Satz für die Person. Jeder Fall des Kerns hat hier
 * seinen Text; was sonst ankommt, ist ein Fehler der App und wird so benannt.
 */
fun Throwable.alsMeldung(): String =
    when (this) {
        is Fehler.NichtErreichbar -> "Der Server ist nicht erreichbar: $grund"
        is Fehler.AnmeldungAbgelehnt -> "Die Anmeldung wurde abgelehnt: $grund"
        is Fehler.Unerwartet -> "Der Server antwortet unerwartet: $grund"
        is Fehler.Speicher -> "Der Speicher auf dem Gerät meldet: $grund"
        is Fehler.NichtGefunden -> "Nicht gefunden: $was"
        is Fehler.NochNichtGebaut -> "Das gibt es noch nicht: $was"
        is Fehler.Eingabe -> grund
        is Fehler.MitteStumm -> "Keine Antwort: $grund"
        is Fehler.VersandUnklar -> "Ob die Mail beim letzten Versuch rausging, ist unklar."
        else -> "Unerwarteter Fehler in der App: ${javaClass.simpleName}"
    }
