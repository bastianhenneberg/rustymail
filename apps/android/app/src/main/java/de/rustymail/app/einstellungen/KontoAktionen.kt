package de.rustymail.app.einstellungen

import de.rustymail.app.einrichten.Kontoformular
import de.rustymail.core.AccountArea
import de.rustymail.core.DraftFile
import de.rustymail.core.SignatureKind

/** Was sich an der Signatur eines Kontos tun lässt. */
interface SignaturAktionen {
    fun signaturAendern(text: String)

    fun signaturartWaehlen(art: SignatureKind)

    /** HTML einfügen oder aus einer Datei: bereinigt in den Signatur-Editor. */
    fun htmlImportieren(html: String)

    /** Ein Bild in die Signatur, an die Schreibmarke. */
    fun bildEinfuegen(datei: DraftFile)

    fun bilderUebernehmen()
}

/** Was „Konto bearbeiten" tun kann. */
interface KontoAktionen : SignaturAktionen {
    fun aendern(aenderung: (Kontoformular) -> Kontoformular)

    fun beschriftungAendern(text: String)

    fun chooseArea(area: AccountArea)

    /** Neue Mails beginnen formatiert oder als reiner Text. */
    fun formatiertWaehlen(formatiert: Boolean)

    /** Meldet sich mit dem an, was im Formular steht; gespeichert wird nichts. */
    fun pruefen()

    fun speichern()

    fun entfernen()

    fun zurueck()
}
