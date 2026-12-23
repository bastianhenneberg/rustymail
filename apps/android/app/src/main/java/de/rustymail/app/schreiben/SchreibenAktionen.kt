package de.rustymail.app.schreiben

import de.rustymail.core.DraftContent
import de.rustymail.core.DraftFile
import de.rustymail.core.Tone

/** Was die Schreibmaske tun kann. */
interface SchreibenAktionen :
    DraftAttachmentActions,
    WritingActions {
    fun aendern(aenderung: (DraftContent) -> DraftContent)

    fun senden()

    fun verwerfen()

    fun schliessen()

    fun versandKlaeren(gesendet: Boolean)

    fun meldungGezeigt()

    /** „Formatiert“ oder „Nur Text“ für diese Mail. */
    fun schreibweiseWaehlen(formatiert: Boolean)

    /** Gefragt, ob die Formatierung gehen darf: ja oder nein. */
    fun nurTextAntworten(bestaetigt: Boolean)

    /** HTML aus der Zwischenablage: bereinigt an die Schreibmarke. */
    fun htmlEinfuegen(html: String)

    /** Ein Bild aus der Galerie oder einer Datei in den Text. */
    fun bildEinfuegen(datei: DraftFile)
}

/** The draft's attachments. */
interface DraftAttachmentActions {
    /** Files from the picker go with the mail. */
    fun attach(dateien: List<DraftFile>)

    fun removeAttachment(anhangId: String)
}

/** What the assistant can do in the compose form. None of it sends. */
interface WritingActions {
    fun proofread()

    fun rephrase(tone: Tone)

    fun adoptRevision()

    /** „Verwerfen“, „Schließen“ and swiping the sheet away. */
    fun closeWriting()

    /** „Rückgängig“ right after „Übernehmen“. */
    fun undoRevision()

    fun revisionShown()

    fun closeSuggestionLabel()

    fun assistantSettings()
}
