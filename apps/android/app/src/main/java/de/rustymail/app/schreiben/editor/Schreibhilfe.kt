package de.rustymail.app.schreiben.editor

import de.rustymail.core.ComposeDocument
import de.rustymail.core.DraftFile
import de.rustymail.core.EmbeddedImage
import de.rustymail.core.Insertion

/**
 * Die freien Funktionen des Kerns, die der Editor braucht — hinter einer
 * Schnittstelle, damit die Tests ohne die native Bibliothek auskommen.
 * Keine davon erzeugt HTML auf dem Gerät: HTML kommt nur hinein (Einfügen,
 * Import) und geht als Schreibdokument zurück in den Kern.
 */
interface Schreibhilfe {
    fun neuesDokument(signatur: String?): ComposeDocument

    fun zitatDokument(
        antwort: Boolean,
        signatur: String?,
        einleitung: String,
        original: ComposeDocument,
    ): ComposeDocument

    fun alsText(dokument: ComposeDocument): String

    fun ausText(text: String): ComposeDocument

    fun ausHtml(html: String): ComposeDocument

    /** HTML aus der Zwischenablage oder einer Datei, bereinigt. */
    fun einfuegen(html: String): Insertion

    /** Prüft ein Bild für den Text; wirft `Fehler.Eingabe` mit Begründung. */
    fun bildVorbereiten(datei: DraftFile): EmbeddedImage

    /** Was jemand als Link-Ziel tippt, als Ziel — oder `null`, wenn es keines sein darf. */
    fun verweis(eingabe: String): String?

    /** Ruft den Kern. */
    object Kern : Schreibhilfe {
        override fun neuesDokument(signatur: String?) = de.rustymail.core.newDocument(signatur)

        override fun zitatDokument(
            antwort: Boolean,
            signatur: String?,
            einleitung: String,
            original: ComposeDocument,
        ) = de.rustymail.core.quoteDocument(antwort, signatur, einleitung, original)

        override fun alsText(dokument: ComposeDocument) = de.rustymail.core.composeDocumentToText(dokument)

        override fun ausText(text: String) = de.rustymail.core.composeDocumentFromText(text)

        override fun ausHtml(html: String) = de.rustymail.core.composeDocumentFromHtml(html)

        override fun einfuegen(html: String) = de.rustymail.core.composeDocumentInsert(html)

        override fun bildVorbereiten(datei: DraftFile) = de.rustymail.core.prepareImage(datei)

        override fun verweis(eingabe: String) = de.rustymail.core.completeLink(eingabe)
    }
}
