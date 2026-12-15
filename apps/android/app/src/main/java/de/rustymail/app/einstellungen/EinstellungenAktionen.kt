package de.rustymail.app.einstellungen

import de.rustymail.app.kern.Modus

/** Was die Einstellungen tun können. */
interface EinstellungenAktionen {
    fun konto(kontoId: String)

    fun kontoHinzufuegen()

    fun darstellung(modus: Modus)

    fun zurueck()
}
