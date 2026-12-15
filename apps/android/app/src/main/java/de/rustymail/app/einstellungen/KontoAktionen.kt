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

    /** HTML einfügen oder aus einer Datei: bereinigt in den Signatur-Editor. */
    fun htmlImportieren(html: String)

    /** Ein Bild in die Signatur, an die Schreibmarke. */
    fun bildEinfuegen(datei: Datei)

    /** Neue Mails beginnen formatiert oder als reiner Text. */
    fun formatiertWaehlen(formatiert: Boolean)

    fun bilderUebernehmen()

    fun speichern()

    fun entfernen()

    fun zurueck()
}
