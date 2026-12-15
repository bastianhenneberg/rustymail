package de.rustymail.app.einstellungen

import de.rustymail.app.einrichten.Kontoformular

/** Was „Konto bearbeiten" tun kann. */
interface KontoAktionen {
    fun aendern(aenderung: (Kontoformular) -> Kontoformular)

    fun beschriftungAendern(text: String)

    fun signaturAendern(text: String)

    fun speichern()

    fun entfernen()

    fun zurueck()
}
