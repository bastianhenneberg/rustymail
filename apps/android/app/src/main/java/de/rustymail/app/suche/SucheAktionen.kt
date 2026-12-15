package de.rustymail.app.suche

import de.rustymail.kern.Suchtreffer

/** Was die Suche tun kann. */
interface SucheAktionen {
    fun eingeben(abfrage: String)

    fun oeffnen(treffer: Suchtreffer)

    fun zurueck()
}
