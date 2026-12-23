package de.rustymail.app.lesen

import de.rustymail.kern.NachrichtAnsicht
import de.rustymail.kern.Schreibart

/** Was die Leseansicht tun kann. */
interface GespraechAktionen : SummaryActions {
    fun zurueck()

    fun schreiben(
        art: Schreibart,
        nachricht: NachrichtAnsicht,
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
