package de.rustymail.app.lesen

import de.rustymail.core.AttachmentInfo
import de.rustymail.core.ComposeKind
import de.rustymail.core.MessageInfo

/** Was die Leseansicht tun kann. */
interface GespraechAktionen :
    SummaryActions,
    SuggestionActions,
    AttachmentActions {
    fun zurueck()

    fun schreiben(
        art: ComposeKind,
        nachricht: MessageInfo,
    )

    /** Auf- und zuklappen: Nachrichten, Bündel, Verlauf, Signatur. */
    fun umklappen(schritt: (Stapel) -> Stapel)

    fun markieren()

    fun ungelesen()

    fun archivieren()

    fun loeschen()

    fun schlummern(bis: Long)

    fun ordnerHolen()

    fun verschieben(nachOrdnerId: String)

    fun meldungGezeigt()
}

/** The assistant in a conversation. */
interface SummaryActions {
    /** Asks the assistant for a summary of this conversation. */
    fun summarize()

    fun closeSummary()

    /** The page „Assistent“, from a summary that the settings can fix. */
    fun assistantSettings()
}

/** Suggested reply and folder. Asking changes nothing in the mailbox. */
interface SuggestionActions {
    fun suggestReply()

    /** „Ändern“: has the suggestion reworked as the person says. */
    fun reviseReply(instruction: String)

    /** „Als Antwort öffnen“: the compose form, not sending. */
    fun openReply()

    fun closeReply()

    fun suggestFolder()

    /** The tap on „Verschieben nach …“. */
    fun moveToSuggested(folder: Suggestion.Folder)

    fun closeFolder()
}

/** What the attachments of an open message can do. */
interface AttachmentActions {
    fun openAttachment(anhang: AttachmentInfo)

    fun shareAttachment(anhang: AttachmentInfo)
}
