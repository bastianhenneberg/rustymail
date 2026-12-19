package de.rustymail.app.einstellungen

import de.rustymail.app.kern.Farbschema
import de.rustymail.app.kern.Modus

/** Wie die App aussieht. */
data class Aussehen(
    val modus: Modus,
    val farbschema: Farbschema,
)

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

    fun farbschema(schema: Farbschema)

    /** Neue Post melden, wenn die App nicht vorn ist. */
    fun benachrichtigungen(an: Boolean)

    /** Android hat abgelehnt: in die Einstellungen des Systems. */
    fun erlauben()

    fun zurueck()
}
