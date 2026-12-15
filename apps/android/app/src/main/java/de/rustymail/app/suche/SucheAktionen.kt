package de.rustymail.app.suche

import de.rustymail.kern.Suchtreffer

/** Was die Suche tun kann. */
interface SucheAktionen {
    fun eingeben(abfrage: String)

    /** „Auch auf dem Server suchen“ — Knopf oder Suchtaste der Tastatur. */
    fun aufDemServerSuchen()

    fun oeffnen(treffer: Suchtreffer)

    fun zurueck()
}
