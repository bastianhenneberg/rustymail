package de.rustymail.app.einstellungen

import de.rustymail.app.kern.Modus

/** Ob neue Post sich meldet, und ob Android das erlaubt. */
data class Meldestand(
    val an: Boolean,
    val erlaubt: Boolean,
)

/** Was die Einstellungen tun können. */
interface EinstellungenAktionen {
    fun konto(kontoId: String)

    fun kontoHinzufuegen()

    fun darstellung(modus: Modus)

    /** Neue Post melden, wenn die App nicht vorn ist. */
    fun benachrichtigungen(an: Boolean)

    /** Android hat abgelehnt: in die Einstellungen des Systems. */
    fun erlauben()

    fun zurueck()
}
