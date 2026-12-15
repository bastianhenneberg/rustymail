package de.rustymail.app.schreiben.editor

import de.rustymail.kern.Datei
import de.rustymail.kern.Einfuegung
import de.rustymail.kern.Eingebettet
import de.rustymail.kern.Schreibdokument

/**
 * Die freien Funktionen des Kerns, die der Editor braucht — hinter einer
 * Schnittstelle, damit die Tests ohne die native Bibliothek auskommen.
 * Keine davon erzeugt HTML auf dem Gerät: HTML kommt nur hinein (Einfügen,
 * Import) und geht als Schreibdokument zurück in den Kern.
 */
interface Schreibhilfe {
    fun neuesDokument(signatur: String?): Schreibdokument

    fun zitatDokument(
        antwort: Boolean,
        signatur: String?,
        einleitung: String,
        original: Schreibdokument,
    ): Schreibdokument

    fun alsText(dokument: Schreibdokument): String

    fun ausText(text: String): Schreibdokument

    fun ausHtml(html: String): Schreibdokument

    /** HTML aus der Zwischenablage oder einer Datei, bereinigt. */
    fun einfuegen(html: String): Einfuegung

    /** Prüft ein Bild für den Text; wirft `Fehler.Eingabe` mit Begründung. */
    fun bildVorbereiten(datei: Datei): Eingebettet

    /** Was jemand als Link-Ziel tippt, als Ziel — oder `null`, wenn es keines sein darf. */
    fun verweis(eingabe: String): String?

    /** Ruft den Kern. */
    object Kern : Schreibhilfe {
        override fun neuesDokument(signatur: String?) = de.rustymail.kern.neuesDokument(signatur)

        override fun zitatDokument(
            antwort: Boolean,
            signatur: String?,
            einleitung: String,
            original: Schreibdokument,
        ) = de.rustymail.kern.zitatDokument(antwort, signatur, einleitung, original)

        override fun alsText(dokument: Schreibdokument) = de.rustymail.kern.schreibdokumentAlsText(dokument)

        override fun ausText(text: String) = de.rustymail.kern.schreibdokumentAusText(text)

        override fun ausHtml(html: String) = de.rustymail.kern.schreibdokumentAusHtml(html)

        override fun einfuegen(html: String) = de.rustymail.kern.schreibdokumentEinfuegen(html)

        override fun bildVorbereiten(datei: Datei) = de.rustymail.kern.bildVorbereiten(datei)

        override fun verweis(eingabe: String) = de.rustymail.kern.verweisVervollstaendigen(eingabe)
    }
}
