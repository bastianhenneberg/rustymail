package de.rustymail.app.einrichten

/** Was die Einrichtung tun kann. */
interface EinrichtenAktionen {
    fun aendern(aenderung: (Kontoformular) -> Kontoformular)

    fun anlegen()

    /** `null`: Es gibt noch kein Konto, also kein Zurück. */
    val zurueck: (() -> Unit)?
}
