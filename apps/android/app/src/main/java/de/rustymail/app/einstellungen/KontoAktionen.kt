package de.rustymail.app.einstellungen

import de.rustymail.app.einrichten.Kontoformular
import de.rustymail.kern.Datei
import de.rustymail.kern.Signaturart

/** Was „Konto bearbeiten" tun kann. */
interface KontoAktionen {
    fun aendern(aenderung: (Kontoformular) -> Kontoformular)

    fun beschriftungAendern(text: String)

    fun signaturAendern(text: String)

    fun signaturartWaehlen(art: Signaturart)

    fun htmlAendern(text: String)

    fun htmlUebernehmen()

    fun bildEinfuegen(datei: Datei)

    fun bilderUebernehmen()

    fun speichern()

    fun entfernen()

    fun zurueck()
}
