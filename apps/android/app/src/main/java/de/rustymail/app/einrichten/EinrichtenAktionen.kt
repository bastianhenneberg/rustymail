package de.rustymail.app.einrichten

import de.rustymail.core.Provider

/** Was die Einrichtung tun kann. */
interface EinrichtenAktionen {
    fun aendern(aenderung: (Kontoformular) -> Kontoformular)

    fun anlegen()

    /** „Mit Google“ / „Mit Microsoft“. */
    fun mitAnbieter(anbieter: Provider)

    fun browserGeoeffnet(fehlt: Boolean)

    fun browserNochEinmal()

    fun browserAbbrechen()

    /** `null`: Es gibt noch kein Konto, also kein Zurück. */
    val zurueck: (() -> Unit)?
}
