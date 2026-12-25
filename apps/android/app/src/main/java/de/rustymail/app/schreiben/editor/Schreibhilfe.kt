package de.rustymail.app.schreiben.editor

import de.rustymail.core.ComposeDocument
import de.rustymail.core.DiffPiece
import de.rustymail.core.DocumentGap
import de.rustymail.core.DocumentRange
import de.rustymail.core.DraftFile
import de.rustymail.core.EmbeddedImage
import de.rustymail.core.Insertion
import de.rustymail.core.OwnText
import de.rustymail.core.RevisedDocument

/**
 * Die freien Funktionen des Kerns, die der Editor braucht — hinter einer
 * Schnittstelle, damit die Tests ohne die native Bibliothek auskommen.
 * Keine davon erzeugt HTML auf dem Gerät: HTML kommt nur hinein (Einfügen,
 * Import) und geht als Schreibdokument zurück in den Kern.
 *
 * Viele Funktionen, weil jede genau eine des Kerns ist.
 */
@Suppress("TooManyFunctions")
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

    /** The target [text] itself names (`www.…`, an address), or `null`: only a suggestion. */
    fun suggestLink(text: String): String?

    /** What may be proofread: the own text in [selection], or all of it. */
    fun ownText(
        document: ComposeDocument,
        selection: DocumentRange?,
    ): OwnText

    /** The document with [new] where [old] stood; `null` if it no longer stands there. */
    fun reviseDocument(
        document: ComposeDocument,
        selection: DocumentRange?,
        old: String,
        new: String,
    ): RevisedDocument?

    /** The gaps in the own text, `[Datum]`. */
    fun documentGaps(document: ComposeDocument): List<DocumentGap>

    fun textDiff(
        old: String,
        new: String,
    ): List<DiffPiece>

    /** Ruft den Kern. */
    @Suppress("TooManyFunctions")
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

        override fun suggestLink(text: String) = de.rustymail.core.suggestLink(text)

        override fun ownText(
            document: ComposeDocument,
            selection: DocumentRange?,
        ) = de.rustymail.core.ownText(document, selection)

        override fun reviseDocument(
            document: ComposeDocument,
            selection: DocumentRange?,
            old: String,
            new: String,
        ) = de.rustymail.core.reviseDocument(document, selection, old, new)

        override fun documentGaps(document: ComposeDocument) = de.rustymail.core.documentGaps(document)

        override fun textDiff(
            old: String,
            new: String,
        ) = de.rustymail.core.textDiff(old, new)
    }
}
