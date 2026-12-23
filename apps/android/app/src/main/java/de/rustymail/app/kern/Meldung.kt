package de.rustymail.app.kern

import de.rustymail.core.CoreException

/**
 * Ein Fehler des Kerns als Satz für die Person. Jeder Fall des Kerns hat hier
 * seinen Text; was sonst ankommt, ist ein Fehler der App und wird so benannt.
 */
fun Throwable.alsMeldung(): String =
    when (this) {
        is CoreException.Unreachable -> "Der Server ist nicht erreichbar: $reason"
        is CoreException.LoginRejected -> "Die Anmeldung wurde abgelehnt: $reason"
        is CoreException.Unexpected -> "Der Server antwortet unerwartet: $reason"
        is CoreException.Store -> "Der Speicher auf dem Gerät meldet: $reason"
        is CoreException.NotFound -> "Nicht gefunden: $what"
        is CoreException.NotYetBuilt -> "Das gibt es noch nicht: $what"
        is CoreException.InvalidInput -> reason
        is CoreException.HubUnresponsive -> "Keine Antwort: $reason"
        is CoreException.SendingUnclear -> "Ob die Mail beim letzten Versuch rausging, ist unklar."
        else -> "Unerwarteter Fehler in der App: ${javaClass.simpleName}"
    }
