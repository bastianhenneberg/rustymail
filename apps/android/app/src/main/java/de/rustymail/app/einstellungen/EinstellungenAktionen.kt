package de.rustymail.app.einstellungen

import de.rustymail.app.kern.AttachmentPlace
import de.rustymail.app.kern.Farbschema
import de.rustymail.app.kern.MailFont
import de.rustymail.app.kern.Modus
import de.rustymail.app.kern.ReadingOrder
import de.rustymail.app.push.PushState
import de.rustymail.core.AccountInfo

/** Wie die App aussieht. */
data class Aussehen(
    val modus: Modus,
    val farbschema: Farbschema,
    val readingOrder: ReadingOrder = ReadingOrder.OLDEST_FIRST,
    val mailFont: MailFont = MailFont.SANS_SERIF,
    val attachmentPlace: AttachmentPlace = AttachmentPlace.ABOVE,
)

/** Ob neue Post sich meldet, und ob Android das erlaubt. */
data class Meldestand(
    val an: Boolean,
    val erlaubt: Boolean,
    val push: PushState = PushState(),
)

/** Was der Kern über die Einstellungen weiss. */
data class Kernstand(
    val konten: List<AccountInfo> = emptyList(),
    /** Absender, deren fremde Bilder ohne Nachfrage laden. */
    val bilderfreigaben: List<String> = emptyList(),
)

/** New mail also while the app is closed, through a distributor. */
interface PushActions {
    fun switch(on: Boolean)

    /** Which of several apps forwards the pushes. */
    fun choose(packageName: String)
}

/** How mails read on this device. */
interface ReadingActions {
    fun order(order: ReadingOrder)

    /** Where an open mail lists its attachments. */
    fun attachments(place: AttachmentPlace)

    /** The family for mails that name none. */
    fun font(font: MailFont)
}

/** Was die Einstellungen tun können. */
interface EinstellungenAktionen {
    fun konto(kontoId: String)

    fun kontoHinzufuegen()

    /** The page „Assistent“. */
    fun assistant()

    fun darstellung(modus: Modus)

    fun farbschema(schema: Farbschema)

    val reading: ReadingActions

    /** Neue Post melden, wenn die App nicht vorn ist. */
    fun benachrichtigungen(an: Boolean)

    val push: PushActions

    /** Android hat abgelehnt: in die Einstellungen des Systems. */
    fun erlauben()

    /** Bei Bildern dieses Absenders wieder fragen. */
    fun bilderfreigabeEntfernen(absender: String)

    fun zurueck()
}
