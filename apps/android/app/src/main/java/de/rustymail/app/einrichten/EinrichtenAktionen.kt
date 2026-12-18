package de.rustymail.app.einrichten

import de.rustymail.kern.Anbieter

/** Was die Einrichtung tun kann. */
interface EinrichtenAktionen {
    fun aendern(aenderung: (Kontoformular) -> Kontoformular)

    fun anlegen()

    /** „Mit Google“ / „Mit Microsoft“. */
    fun mitAnbieter(anbieter: Anbieter)

    fun browserGeoeffnet(fehlt: Boolean)

    fun browserNochEinmal()

    fun browserAbbrechen()

    /** `null`: Es gibt noch kein Konto, also kein Zurück. */
    val zurueck: (() -> Unit)?
}
